use std::f32::consts::PI;

use crate::anim::{
    evaluate_pose, evaluate_sleep_pose, evaluate_typing_pose, lerp_pose, AnimClip, SleepVariant,
    TypingDynamics,
};
use crate::math::smoothstep;
use crate::pet::{PetCoat, Pose};

#[derive(Debug, Clone, Copy)]
pub enum MouseEvent {
    LeftDown,
    RightDown,
    MiddleDown,
    Wheel(i32),
}

#[derive(Debug, Clone, Copy)]
pub enum KeyEvent {
    LeftHand,
    RightHand,
    Space,
    Enter,
    Backspace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundCue {
    Speak,
    Happy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OneShot {
    None,
    Clip { clip: AnimClip, elapsed: u32, duration_ms: u32 },
}

pub struct PetBrain {
    pub pos_x: f32,
    pub pos_y: f32,
    pub vel_x: f32,
    pub vel_y: f32,
    smooth_speed: f32,
    pub yaw: f32,
    pub target_yaw: f32,
    pub clip: AnimClip,
    pub clip_time: f32,
    pub total_time: f32,
    pub idle_sec: f32,
    pub is_sleeping: bool,
    pub sleep_variant: SleepVariant,
    pub forced_sleep_variant: Option<SleepVariant>,
    nap_counter: u32,
    shallow_flick: f32,
    oneshot: OneShot,
    // Smooth cross-fade between clips so tail & limbs NEVER snap or twitch on state transitions!
    prev_clip: AnimClip,
    prev_clip_time: f32,
    blend_alpha: f32,
    // Shake detection state
    last_cursor_x: f32,
    last_cursor_y: f32,
    last_dx_sign: i8,
    shake_reversals: u32,
    shake_window_sec: f32,
    shake_distance: f32,
    shake_cooldown: f32,
    // Scroll rolling keep-alive
    roll_timer: f32,
    // Organic typing dynamics (smooth rate-limited springs — never jitters at high WPM!)
    typing: TypingDynamics,
    typing_keepalive: f32,
    left_arc_t: f32,      // 0 = idle, (0..=1) = active smooth sin(pi*t) paw strike
    right_arc_t: f32,
    enter_arc_t: f32,
    backspace_hold: f32,
    target_weight_shift: f32,
    last_tap_side: u8,
    recent_keys_rate: f32,
    typing_step: u32,
}

impl PetBrain {
    pub fn new(start_x: f32, start_y: f32) -> Self {
        Self {
            pos_x: start_x,
            pos_y: start_y,
            vel_x: 0.0,
            vel_y: 0.0,
            smooth_speed: 0.0,
            yaw: -PI * 0.72,
            target_yaw: -PI * 0.72,
            clip: AnimClip::Idle,
            clip_time: 0.0,
            total_time: 0.0,
            idle_sec: 0.0,
            is_sleeping: false,
            sleep_variant: SleepVariant::Donut,
            forced_sleep_variant: None,
            nap_counter: 0,
            shallow_flick: 0.0,
            oneshot: OneShot::None,
            prev_clip: AnimClip::Idle,
            prev_clip_time: 0.0,
            blend_alpha: 1.0,
            last_cursor_x: start_x,
            last_cursor_y: start_y,
            last_dx_sign: 0,
            shake_reversals: 0,
            shake_window_sec: 0.0,
            shake_distance: 0.0,
            shake_cooldown: 0.0,
            roll_timer: 0.0,
            typing: TypingDynamics::default(),
            typing_keepalive: 0.0,
            left_arc_t: 0.0,
            right_arc_t: 0.0,
            enter_arc_t: 0.0,
            backspace_hold: 0.0,
            target_weight_shift: 0.0,
            last_tap_side: 0,
            recent_keys_rate: 0.0,
            typing_step: 0,
        }
    }

    pub fn trigger_oneshot(&mut self, clip: AnimClip) {
        let duration_ms = (clip.duration_sec() * 1000.0) as u32;
        if self.clip != clip {
            self.prev_clip = self.clip;
            self.prev_clip_time = self.clip_time;
            self.blend_alpha = 0.0;
        }
        self.oneshot = OneShot::Clip {
            clip,
            elapsed: 0,
            duration_ms: duration_ms.max(200),
        };
        self.clip = clip;
        self.clip_time = 0.0;
        self.idle_sec = 0.0;
        self.is_sleeping = false;
    }

    /// Immediately puts the pet into the chosen sleep posture (for tray preview or instant nap).
    pub fn enter_nap_now(&mut self, variant: SleepVariant) {
        self.oneshot = OneShot::None;
        self.roll_timer = 0.0;
        self.typing_keepalive = 0.0;
        self.sleep_variant = variant;
        self.is_sleeping = true;
        self.idle_sec = 13.0;
        self.clip = AnimClip::Sleep;
        self.clip_time = 0.0;
        self.shallow_flick = 0.0;
        self.target_yaw = -PI * 0.25;
    }

    fn pick_next_sleep_variant(&mut self) -> SleepVariant {
        if let Some(v) = self.forced_sleep_variant {
            return v;
        }
        let v = match self.nap_counter % 3 {
            0 => SleepVariant::Donut,
            1 => SleepVariant::SupermanSploot,
            _ => SleepVariant::DreamTwitch,
        };
        self.nap_counter = self.nap_counter.wrapping_add(1);
        v
    }

    pub fn handle_event(&mut self, ev: MouseEvent) -> Option<SoundCue> {
        match ev {
            MouseEvent::LeftDown => {
                // Aim slightly up-left toward the native cursor arrow tip when swatting!
                self.target_yaw = -PI * 0.75;
                self.trigger_oneshot(AnimClip::LeftPaw);
                None
            }
            MouseEvent::RightDown => {
                self.target_yaw = -PI * 0.75;
                self.trigger_oneshot(AnimClip::RightPaw);
                None
            }
            MouseEvent::MiddleDown => {
                self.target_yaw = -PI * 0.65;
                self.trigger_oneshot(AnimClip::BothPaws);
                None
            }
            MouseEvent::Wheel(_delta) => {
                self.roll_timer = 0.55;
                self.idle_sec = 0.0;
                self.is_sleeping = false;
                None
            }
        }
    }

    fn start_left_strike(&mut self) {
        // Never restart mid-strike! Only launch if idle or nearly finished -> zero teleporting
        if self.left_arc_t == 0.0 || self.left_arc_t > 0.78 {
            self.left_arc_t = 0.01;
            self.target_weight_shift = 0.42;
            self.typing.spark_side = 1;
            self.typing.spark_alpha = 0.65;
            self.last_tap_side = 1;
        }
    }

    fn start_right_strike(&mut self) {
        if self.right_arc_t == 0.0 || self.right_arc_t > 0.78 {
            self.right_arc_t = 0.01;
            self.target_weight_shift = -0.42;
            self.typing.spark_side = 2;
            self.typing.spark_alpha = 0.65;
            self.last_tap_side = 2;
        }
    }

    pub fn handle_key(&mut self, ev: KeyEvent) {
        self.idle_sec = 0.0;
        self.is_sleeping = false;
        self.typing_keepalive = 0.95;
        self.typing_step = self.typing_step.wrapping_add(1);
        self.recent_keys_rate = (self.recent_keys_rate + 0.85).min(10.0);

        // Keep a steady, calm front-3/4 facing angle during typing (no jerky yaw snapping!)
        self.target_yaw = -PI * 0.44;

        match ev {
            KeyEvent::LeftHand => {
                // If left paw is mid-motion, smoothly hand off to right paw for graceful alternating patter
                if self.left_arc_t > 0.0 && self.left_arc_t <= 0.78 {
                    self.start_right_strike();
                } else {
                    self.start_left_strike();
                }
            }
            KeyEvent::RightHand => {
                if self.right_arc_t > 0.0 && self.right_arc_t <= 0.78 {
                    self.start_left_strike();
                } else {
                    self.start_right_strike();
                }
            }
            KeyEvent::Space => {
                self.start_left_strike();
                self.start_right_strike();
                self.target_weight_shift = 0.0;
                self.typing.spark_side = 3;
                self.typing.spark_alpha = 0.48;
                self.last_tap_side = 0;
            }
            KeyEvent::Enter => {
                if self.enter_arc_t == 0.0 || self.enter_arc_t > 0.75 {
                    self.enter_arc_t = 0.01;
                    self.start_left_strike();
                    self.start_right_strike();
                    self.target_weight_shift = 0.0;
                    self.typing.spark_side = 3;
                    self.typing.spark_alpha = 0.95;
                }
            }
            KeyEvent::Backspace => {
                // Smoothly hold a cute tilted-head expression (even if Backspace is held down!)
                self.backspace_hold = 0.32;
                self.start_right_strike();
                self.target_weight_shift = -0.48;
            }
        }
    }

    /// Advances simulation by `dt` seconds given current native cursor `(cx, cy)`,
    /// desired companion offset `(ox, oy)`, and whether Windows cursor is busy/loading.
    pub fn update(
        &mut self,
        dt: f32,
        cx: f32,
        cy: f32,
        ox: f32,
        oy: f32,
        system_busy: bool,
    ) -> Option<SoundCue> {
        let dt = dt.clamp(0.001, 0.1);
        self.total_time += dt;
        self.shake_cooldown = (self.shake_cooldown - dt).max(0.0);
        self.roll_timer = (self.roll_timer - dt).max(0.0);
        self.typing_keepalive = (self.typing_keepalive - dt).max(0.0);
        self.shallow_flick = (self.shallow_flick - dt * 1.4).max(0.0);

        // Smooth, rate-limited biomechanics for typing (capped max tempo -> zero jitter at high WPM!)
        self.recent_keys_rate = (self.recent_keys_rate - dt * 3.2).max(0.0);
        let target_intensity = ((self.recent_keys_rate - 1.2) / 5.5).clamp(0.0, 1.0);
        self.typing.intensity += (target_intensity - self.typing.intensity) * (1.0 - (-3.5 * dt).exp());

        // Continuous integrated phases (wrap at 4*PI so half-frequency harmonics never jump!)
        let rhythm_freq = 3.2 + self.typing.intensity * 3.0;
        let tail_freq = 5.0 + self.typing.intensity * 7.5;
        self.typing.rhythm_phase = (self.typing.rhythm_phase + dt * rhythm_freq) % (4.0 * PI);
        self.typing.tail_phase = (self.typing.tail_phase + dt * tail_freq) % (2.0 * PI);

        // Advance smooth paw strike bells (~0.19s per strike -> max ~5.2 graceful alternating pats/sec)
        let advance_arc = |arc: &mut f32, dur: f32| -> f32 {
            if *arc > 0.0 {
                *arc += dt / dur;
                if *arc >= 1.0 {
                    *arc = 0.0;
                    0.0
                } else {
                    (*arc * PI).sin()
                }
            } else {
                0.0
            }
        };
        let strike_dur = 0.21 - self.typing.intensity * 0.04; // 0.21s slow -> 0.17s fast
        self.typing.left_strike = advance_arc(&mut self.left_arc_t, strike_dur);
        self.typing.right_strike = advance_arc(&mut self.right_arc_t, strike_dur);
        self.typing.enter_slam = advance_arc(&mut self.enter_arc_t, 0.34);

        // Smooth attack/release envelope for Backspace head tilt
        self.backspace_hold = (self.backspace_hold - dt).max(0.0);
        let tilt_target = if self.backspace_hold > 0.0 { 1.0 } else { 0.0 };
        self.typing.backspace_tilt += (tilt_target - self.typing.backspace_tilt) * (1.0 - (-8.0 * dt).exp());

        // Gentle low-pass filtering on body weight shift (never snaps side-to-side!)
        self.target_weight_shift *= (-2.6 * dt).exp();
        self.typing.weight_shift +=
            (self.target_weight_shift - self.typing.weight_shift) * (1.0 - (-6.5 * dt).exp());
        self.typing.spark_alpha = (self.typing.spark_alpha - dt * 3.8).max(0.0);

        let target_active = if self.typing_keepalive > 0.0 { 1.0 } else { 0.0 };
        let blend_speed = if target_active > 0.5 { 8.5 } else { 3.8 };
        self.typing.active += (target_active - self.typing.active) * (1.0 - (-blend_speed * dt).exp());

        let mut sound_cue = None;

        // 1. Shake gesture detection from raw pointer velocity
        let cdx = cx - self.last_cursor_x;
        let cdy = cy - self.last_cursor_y;
        let c_move = (cdx * cdx + cdy * cdy).sqrt();
        self.last_cursor_x = cx;
        self.last_cursor_y = cy;

        if c_move > 3.5 {
            // Shallow-sleep tail/ear response: a tiny mouse nudge while sleeping flicks the tail
            // ("I heard you, let me sleep!") without jolting the pet awake!
            if self.is_sleeping && c_move < 16.0 && dist_sq(cx + ox - self.pos_x, cy + oy - self.pos_y) < 360.0 {
                self.shallow_flick = 1.0;
            } else {
                self.idle_sec = 0.0;
            }
            let sign = if cdx.abs() >= cdy.abs() {
                if cdx > 0.0 { 1 } else { -1 }
            } else if cdy > 0.0 {
                2
            } else {
                -2
            };
            if self.last_dx_sign != 0 && sign == -self.last_dx_sign {
                self.shake_reversals += 1;
            }
            self.last_dx_sign = sign;
            self.shake_window_sec = 0.42;
            self.shake_distance += c_move;
        } else {
            self.shake_window_sec = (self.shake_window_sec - dt).max(0.0);
            if self.shake_window_sec == 0.0 {
                self.shake_reversals = 0;
                self.shake_distance = 0.0;
                self.last_dx_sign = 0;
            }
        }

        if self.shake_cooldown == 0.0 && self.shake_reversals >= 3 {
            if self.shake_reversals >= 6 || self.shake_distance > 780.0 {
                self.trigger_oneshot(AnimClip::SpinAndFall);
                self.shake_cooldown = 2.4;
                self.shake_reversals = 0;
                self.shake_distance = 0.0;
            } else if self.shake_window_sec < 0.25 && self.shake_distance > 140.0 {
                self.trigger_oneshot(AnimClip::PurrAndTurn);
                self.shake_cooldown = 1.9;
                self.shake_reversals = 0;
                self.shake_distance = 0.0;
                sound_cue = Some(SoundCue::Happy);
            }
        }

        // 2. Smooth companion following toward (cx + ox, cy + oy)
        let tx = cx + ox;
        let ty = cy + oy;
        let dx = tx - self.pos_x;
        let dy = ty - self.pos_y;
        let dist = (dx * dx + dy * dy).sqrt();

        // Teleport if huge jump (e.g., monitor switch or wake from sleep)
        if dist > 900.0 {
            self.pos_x = tx;
            self.pos_y = ty;
            self.vel_x = 0.0;
            self.vel_y = 0.0;
        } else if self.is_sleeping && dist < 18.0 {
            // While sleeping, ignore tiny micro-nudges (<18px) so the pet stays asleep
            // and responds with a cute shallow-sleep tail-tip flick & ear twitch instead of jolting awake!
            self.vel_x *= 0.5;
            self.vel_y *= 0.5;
        } else if dist > 1.5 {
            let follow_k = if dist > 140.0 { 11.0 } else { 8.5 };
            let factor = (1.0 - (-follow_k * dt).exp()).clamp(0.0, 1.0);
            let step_x = dx * factor;
            let step_y = dy * factor;
            self.vel_x = step_x / dt;
            self.vel_y = step_y / dt;
            self.pos_x += step_x;
            self.pos_y += step_y;
        } else {
            self.vel_x *= 0.6;
            self.vel_y *= 0.6;
        }

        let raw_speed = (self.vel_x * self.vel_x + self.vel_y * self.vel_y).sqrt();
        // Low-pass filter speed so uneven mouse polling intervals never flicker between Idle/Walk/Run!
        self.smooth_speed += (raw_speed - self.smooth_speed) * (1.0 - (-10.0 * dt).exp());
        let speed = self.smooth_speed;

        // Advance cross-fade blend smoothly (~0.15s transition between clips)
        self.blend_alpha = (self.blend_alpha + dt / 0.15).min(1.0);

        if raw_speed > 38.0 {
            // Map screen-space movement (dx right, dy down) to camera yaw:
            // yaw=0 -> +X (right), yaw=-PI/2 -> +screen_y (down/toward viewer),
            // yaw=+PI/2 -> -screen_y (up/away from viewer), yaw=PI -> -X (left)
            self.target_yaw = (-self.vel_y).atan2(self.vel_x);
        }

        // Smooth shortest-arc yaw interpolation
        let mut diff = self.target_yaw - self.yaw;
        while diff > PI {
            diff -= 2.0 * PI;
        }
        while diff < -PI {
            diff += 2.0 * PI;
        }
        self.yaw += diff * (1.0 - (-14.0 * dt).exp());

        // 3. State machine priority: OneShot > Roll > Moving > SystemBusy > Idle/Sit/Sleep
        if let OneShot::Clip {
            clip,
            mut elapsed,
            duration_ms,
        } = self.oneshot
        {
            elapsed += (dt * 1000.0) as u32;
            if elapsed >= duration_ms {
                self.oneshot = OneShot::None;
            } else {
                self.oneshot = OneShot::Clip {
                    clip,
                    elapsed,
                    duration_ms,
                };
                self.clip = clip;
                self.clip_time = elapsed as f32 / 1000.0;
                return sound_cue;
            }
        }

        if self.roll_timer > 0.0 {
            self.set_clip(AnimClip::Roll, dt);
            return sound_cue;
        }

        // Hysteresis thresholds prevent rapid Run<->Walk and Walk<->Idle flipping while dragging!
        let run_thresh = if self.clip == AnimClip::Run { 250.0 } else { 380.0 };
        let walk_thresh = if matches!(self.clip, AnimClip::Walk | AnimClip::Run) {
            22.0
        } else {
            48.0
        };

        if speed > run_thresh {
            if self.is_sleeping {
                self.is_sleeping = false;
            }
            self.idle_sec = 0.0;
            self.set_clip(AnimClip::Run, dt * (speed / 440.0).clamp(0.85, 1.5));
            return sound_cue;
        }

        if speed > walk_thresh || (self.is_sleeping && raw_speed > 95.0) {
            self.typing_keepalive = 0.0;
            if self.is_sleeping {
                self.is_sleeping = false;
                self.trigger_oneshot(AnimClip::WakeUp);
                return sound_cue;
            }
            self.idle_sec = 0.0;
            self.set_clip(AnimClip::Walk, dt * (speed / 160.0).clamp(0.75, 1.35));
            return sound_cue;
        }

        if self.typing.active > 0.04 {
            self.idle_sec = 0.0;
            self.is_sleeping = false;
            self.set_clip(AnimClip::Typing, dt);
            return sound_cue;
        }

        if system_busy {
            self.is_sleeping = false;
            self.target_yaw = -PI * 0.45;
            self.set_clip(AnimClip::Loading, dt);
            return sound_cue;
        }

        // Idle progression: Idle (0-4s) -> Sit (4-9s) -> Stretch (9-11.2s) -> LieDown (11.2-12.6s) -> Sleep
        self.idle_sec += dt;
        if self.idle_sec < 4.0 {
            self.set_clip(AnimClip::Idle, dt);
        } else if self.idle_sec < 9.0 {
            self.set_clip(AnimClip::Sit, dt);
        } else if self.idle_sec < 11.2 {
            self.set_clip(AnimClip::Stretch, dt);
        } else if self.idle_sec < 12.6 {
            if self.clip != AnimClip::LieDown {
                self.sleep_variant = self.pick_next_sleep_variant();
            }
            self.set_clip(AnimClip::LieDown, dt);
        } else {
            if !self.is_sleeping {
                self.is_sleeping = true;
            }
            // In Auto mode, after a long relaxed nap (>28s), gently enter deep REM DreamTwitch!
            if self.forced_sleep_variant.is_none()
                && self.idle_sec > 28.0
                && self.sleep_variant != SleepVariant::DreamTwitch
            {
                self.sleep_variant = SleepVariant::DreamTwitch;
            }
            self.set_clip(AnimClip::Sleep, dt);
        }

        sound_cue
    }

    fn set_clip(&mut self, next: AnimClip, dt: f32) {
        if self.clip != next {
            self.prev_clip = self.clip;
            self.prev_clip_time = self.clip_time;
            self.blend_alpha = 0.0;
            self.clip = next;
            self.clip_time = 0.0;
        } else {
            self.clip_time += dt;
        }
    }

    fn eval_clip(&self, coat: PetCoat, clip: AnimClip, clip_time: f32) -> Pose {
        if clip == AnimClip::Typing {
            return evaluate_typing_pose(coat, &self.typing, self.total_time);
        }
        let dur = clip.duration_sec().max(0.1);
        let phase = match clip {
            AnimClip::LieDown | AnimClip::WakeUp => (clip_time / dur).clamp(0.0, 1.0),
            _ => (clip_time / dur).rem_euclid(1.0),
        };
        match clip {
            AnimClip::Sleep => evaluate_sleep_pose(coat, self.sleep_variant, phase, self.shallow_flick),
            AnimClip::LieDown => {
                let sit = evaluate_pose(coat, AnimClip::Sit, 0.0);
                let slp = evaluate_sleep_pose(coat, self.sleep_variant, 0.0, 0.0);
                lerp_pose(sit, slp, smoothstep(phase))
            }
            AnimClip::WakeUp => {
                let slp = evaluate_sleep_pose(coat, self.sleep_variant, 0.0, 0.0);
                let stand = evaluate_pose(coat, AnimClip::Idle, 0.0);
                let mut pose = lerp_pose(slp, stand, smoothstep(phase));
                pose.show_zzz = (1.0 - phase * 2.0).max(0.0);
                pose.eyes = if phase < 0.35 {
                    crate::pet::EyeStyle::Squint
                } else {
                    crate::pet::EyeStyle::Normal
                };
                pose
            }
            _ => evaluate_pose(coat, clip, phase),
        }
    }

    pub fn current_pose(&self, coat: PetCoat) -> Pose {
        let cur = self.eval_clip(coat, self.clip, self.clip_time);
        if self.blend_alpha >= 0.99 || self.prev_clip == self.clip {
            cur
        } else {
            let prev = self.eval_clip(coat, self.prev_clip, self.prev_clip_time);
            lerp_pose(prev, cur, smoothstep(self.blend_alpha))
        }
    }

    /// True when pet is sleeping/sitting quietly so we can throttle redraw cadence to save CPU.
    pub fn is_low_activity(&self) -> bool {
        let dream_active = self.clip == AnimClip::Sleep
            && (self.sleep_variant == SleepVariant::DreamTwitch || self.shallow_flick > 0.05);
        matches!(self.clip, AnimClip::Sleep | AnimClip::Idle | AnimClip::Sit)
            && !dream_active
            && matches!(self.oneshot, OneShot::None)
            && self.roll_timer == 0.0
    }
}

#[inline]
fn dist_sq(dx: f32, dy: f32) -> f32 {
    dx * dx + dy * dy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_trigger_paw_swats() {
        let mut b = PetBrain::new(100.0, 100.0);
        b.handle_event(MouseEvent::LeftDown);
        assert_eq!(b.clip, AnimClip::LeftPaw);
        b.handle_event(MouseEvent::RightDown);
        assert_eq!(b.clip, AnimClip::RightPaw);
        b.handle_event(MouseEvent::MiddleDown);
        assert_eq!(b.clip, AnimClip::BothPaws);
    }

    #[test]
    fn idle_progresses_to_sleep_and_wakes_on_move() {
        let mut b = PetBrain::new(100.0, 100.0);
        for _ in 0..300 {
            b.update(0.05, 58.0, 38.0, 42.0, 62.0, false);
        }
        assert_eq!(b.clip, AnimClip::Sleep);
        assert!(b.is_sleeping);
        // Deliberate cursor move (>18px deadzone) wakes the sleeping pet cleanly
        b.update(0.05, 84.0, 38.0, 42.0, 62.0, false);
        assert_eq!(b.clip, AnimClip::WakeUp);
        assert!(!b.is_sleeping);
    }

    #[test]
    fn wheel_triggers_roll_and_busy_triggers_loading() {
        let mut b = PetBrain::new(100.0, 100.0);
        b.handle_event(MouseEvent::Wheel(120));
        b.update(0.05, 58.0, 38.0, 42.0, 62.0, false);
        assert_eq!(b.clip, AnimClip::Roll);
        for _ in 0..20 {
            b.update(0.05, 58.0, 38.0, 42.0, 62.0, true);
        }
        assert_eq!(b.clip, AnimClip::Loading);
    }

    #[test]
    fn hard_shake_triggers_spin_and_fall() {
        let mut b = PetBrain::new(200.0, 200.0);
        for i in 0..10 {
            let cx = if i % 2 == 0 { 100.0 } else { 320.0 };
            b.update(0.03, cx, 200.0, 42.0, 62.0, false);
        }
        assert_eq!(b.clip, AnimClip::SpinAndFall);
    }

    #[test]
    fn typing_keys_drive_organic_typing_and_enter_slam() {
        let mut b = PetBrain::new(100.0, 100.0);
        b.handle_key(KeyEvent::LeftHand);
        b.update(0.05, 58.0, 38.0, 42.0, 62.0, false);
        assert_eq!(b.clip, AnimClip::Typing);
        assert!(b.typing.left_strike > 0.3);

        b.handle_key(KeyEvent::Enter);
        b.update(0.08, 58.0, 38.0, 42.0, 62.0, false);
        assert!(b.typing.enter_slam > 0.3);
        assert_eq!(b.typing.spark_side, 3);
    }

    #[test]
    fn rapid_typing_has_no_jitter_jumps() {
        let mut b = PetBrain::new(100.0, 100.0);
        // Warm up into typing posture first
        for _ in 0..25 {
            b.handle_key(KeyEvent::LeftHand);
            b.update(0.016, 58.0, 38.0, 42.0, 62.0, false);
        }
        let mut prev = b.current_pose(PetCoat::OrangeCat);
        // Simulate ultra-fast 20 keys/sec typing (alternating, repeated, backspace, enter)
        for i in 0..120 {
            if i % 3 == 0 {
                let ev = match (i / 3) % 5 {
                    0 => KeyEvent::LeftHand,
                    1 => KeyEvent::LeftHand,
                    2 => KeyEvent::RightHand,
                    3 => KeyEvent::Backspace,
                    _ => KeyEvent::RightHand,
                };
                b.handle_key(ev);
            }
            b.update(0.016, 58.0, 38.0, 42.0, 62.0, false);
            let cur = b.current_pose(PetCoat::OrangeCat);
            let head_jump = cur.head.sub(prev.head).len();
            let roll_jump = (cur.head_roll - prev.head_roll).abs();
            let fl_jump = cur.legs[0].paw.sub(prev.legs[0].paw).len();
            assert!(head_jump < 0.06, "head jumped too fast: {head_jump}");
            assert!(roll_jump < 0.08, "head_roll jittered: {roll_jump}");
            assert!(fl_jump < 0.14, "left paw teleported: {fl_jump}");
            prev = cur;
        }
    }

    #[test]
    fn sleep_variants_and_shallow_nudge_tail_flick_work() {
        let mut b = PetBrain::new(100.0, 100.0);
        b.enter_nap_now(SleepVariant::SupermanSploot);
        assert_eq!(b.clip, AnimClip::Sleep);
        assert_eq!(b.sleep_variant, SleepVariant::SupermanSploot);
        // Tiny mouse nudge (6px) while sleeping triggers shallow-sleep tail flick without waking!
        b.update(0.03, 58.0, 38.0, 42.0, 62.0, false);
        b.update(0.03, 64.0, 38.0, 42.0, 62.0, false);
        assert!(b.is_sleeping);
        assert!(b.shallow_flick > 0.5);

        // Verify all 3 sleep variants produce distinct poses cleanly
        let p_donut = evaluate_sleep_pose(PetCoat::OrangeCat, SleepVariant::Donut, 0.2, 0.0);
        let p_sploot = evaluate_sleep_pose(PetCoat::CorgiDog, SleepVariant::SupermanSploot, 0.2, 0.0);
        let p_dream = evaluate_sleep_pose(PetCoat::HuskyDog, SleepVariant::DreamTwitch, 0.76, 0.0);
        assert!(p_sploot.legs[0].paw.x > p_donut.legs[0].paw.x + 0.4);
        assert!(p_dream.body_roll > 0.8);
        assert!(p_dream.show_stars > 0.3);
    }

    #[test]
    fn hunting_poses_differentiate_cat_ambush_and_dog_pointer() {
        // Cat ambush: belly close to ground, dilated pupils, splayed airborne pounce
        let cat_crouch = evaluate_pose(PetCoat::TabbyCat, AnimClip::BothPaws, 0.28);
        let cat_pounce = evaluate_pose(PetCoat::TabbyCat, AnimClip::BothPaws, 0.60);
        assert_eq!(cat_crouch.eyes, crate::pet::EyeStyle::Dilated);
        assert!(cat_crouch.waist.z < 0.25);
        assert!(cat_pounce.waist.z > cat_crouch.waist.z + 0.30);

        // Dog pointer: single front paw raised while other stays planted, focused gaze, no panting tongue
        let dog_point = evaluate_pose(PetCoat::HuskyDog, AnimClip::BothPaws, 0.30);
        let dog_sprint = evaluate_pose(PetCoat::HuskyDog, AnimClip::BothPaws, 0.62);
        assert_eq!(dog_point.eyes, crate::pet::EyeStyle::Focused);
        assert!(dog_point.legs[0].paw.z > dog_point.legs[1].paw.z + 0.18);
        assert_eq!(dog_point.tongue_out, 0.0);
        assert!(dog_sprint.waist.z > dog_point.waist.z + 0.20);
    }

    #[test]
    fn dragging_mouse_at_varying_speeds_never_twitches_tail() {
        let mut b = PetBrain::new(100.0, 100.0);
        let mut cx = 58.0_f32;
        let mut prev_tail_tip = b.current_pose(PetCoat::OrangeCat).tail[5];
        // Simulate dragging across Idle -> Walk -> Run -> Walk -> Run boundary + multiple Run loop wraps!
        for i in 0..180 {
            let speed_px = 180.0 + ((i as f32 * 0.14).sin() * 240.0).max(-150.0);
            cx += speed_px * 0.016;
            b.update(0.016, cx, 38.0, 42.0, 62.0, false);
            let cur_tail_tip = b.current_pose(PetCoat::OrangeCat).tail[5];
            let tip_jump = cur_tail_tip.sub(prev_tail_tip).len();
            assert!(
                tip_jump < 0.18,
                "tail tip twitched discontinuously at frame {i} (clip {:?}): jump={tip_jump}",
                b.clip
            );
            prev_tail_tip = cur_tail_tip;
        }
    }
}
