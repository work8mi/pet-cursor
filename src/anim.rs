use std::f32::consts::PI;

use crate::math::{clamp01, lerp, ping_pong, smoothstep, wave, Vec3};
use crate::pet::{EyeStyle, LegPose, PetCoat, PetSpecies, Pose};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepVariant {
    /// 1. 蜷缩“甜甜圈”睡姿：身体卷成圆球，尾巴贴外侧绕过来盖住口鼻/腹部
    Donut,
    /// 2. 放松“超人式”大字趴睡：身体摊平拉长，前爪前伸、后腿后蹬，尾巴笔直向后平摊
    SupermanSploot,
    /// 3. 侧躺浅睡甩尾 + REM 深睡做梦抽搐（耳抖、爪子空蹬、尾巴拍地/摇晃）
    DreamTwitch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimClip {
    Idle,
    Walk,
    Run,
    Sit,
    Loading,
    LieDown,
    Sleep,
    WakeUp,
    LeftPaw,
    RightPaw,
    BothPaws,
    SpinAndFall,
    PurrAndTurn,
    Stretch,
    Speak,
    Roll,
    Typing,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TypingDynamics {
    pub active: f32,
    /// Smooth continuous strike arcs in [0, 1] (0 = resting hover, 1 = peak pat)
    pub left_strike: f32,
    pub right_strike: f32,
    /// Smoothly curved Enter slam [0, 1]
    pub enter_slam: f32,
    /// Smoothly enveloped Backspace head-tilt [0, 1]
    pub backspace_tilt: f32,
    /// Smoothed typing cadence intensity [0, 1]
    pub intensity: f32,
    /// Low-pass filtered torso weight shift [-1, 1]
    pub weight_shift: f32,
    /// Integrated continuous phases (never phase-jump when speed changes!)
    pub rhythm_phase: f32,
    pub tail_phase: f32,
    pub spark_side: u8, // 0=none, 1=left, 2=right, 3=enter/both
    pub spark_alpha: f32,
}

impl AnimClip {
    #[allow(dead_code)]
    pub const ALL: [AnimClip; 17] = [
        AnimClip::Idle,
        AnimClip::Walk,
        AnimClip::Run,
        AnimClip::Sit,
        AnimClip::Loading,
        AnimClip::LieDown,
        AnimClip::Sleep,
        AnimClip::WakeUp,
        AnimClip::LeftPaw,
        AnimClip::RightPaw,
        AnimClip::BothPaws,
        AnimClip::SpinAndFall,
        AnimClip::PurrAndTurn,
        AnimClip::Stretch,
        AnimClip::Speak,
        AnimClip::Roll,
        AnimClip::Typing,
    ];

    pub fn label(self, species: PetSpecies) -> &'static str {
        match self {
            AnimClip::Idle => "IDLE",
            AnimClip::Walk => "WALK",
            AnimClip::Run => "RUN",
            AnimClip::Sit => "SIT",
            AnimClip::Loading => "LOAD",
            AnimClip::LieDown => "LIE DOWN",
            AnimClip::Sleep => "SLEEP",
            AnimClip::WakeUp => "WAKE UP",
            AnimClip::LeftPaw => "LEFT PAW",
            AnimClip::RightPaw => "RIGHT PAW",
            AnimClip::BothPaws => "BOTH PAWS",
            AnimClip::SpinAndFall => "SPIN FALL",
            AnimClip::PurrAndTurn => match species {
                PetSpecies::Cat => "PURR",
                PetSpecies::Dog => "HAPPY WAG",
            },
            AnimClip::Stretch => "STRETCH",
            AnimClip::Speak => match species {
                PetSpecies::Cat => "MEOW",
                PetSpecies::Dog => "WOOF",
            },
            AnimClip::Roll => "ROLL",
            AnimClip::Typing => "TYPING",
        }
    }

    pub fn duration_sec(self) -> f32 {
        match self {
            AnimClip::Idle => 3.2,
            AnimClip::Walk => 0.68,
            AnimClip::Run => 0.42,
            AnimClip::Sit => 3.2,
            AnimClip::Loading => 2.4,
            AnimClip::LieDown => 1.4,
            AnimClip::Sleep => 5.2,
            AnimClip::WakeUp => 1.8,
            AnimClip::LeftPaw | AnimClip::RightPaw => 0.44,
            AnimClip::BothPaws => 1.15,
            AnimClip::SpinAndFall => 2.2,
            AnimClip::PurrAndTurn => 1.8,
            AnimClip::Stretch => 2.2,
            AnimClip::Speak => 1.55,
            AnimClip::Roll => 0.62,
            AnimClip::Typing => 1.0,
        }
    }
}

fn solve_leg(root: Vec3, paw: Vec3, knee_forward: f32) -> LegPose {
    let mid_base = root.lerp(paw, 0.5);
    let span = paw.sub(root).len();
    let bend = (0.12 - span * 0.14).max(0.03);
    let mid = Vec3::new(
        mid_base.x + knee_forward * bend,
        mid_base.y,
        (mid_base.z + 0.04).max(paw.z + 0.05),
    );
    LegPose { root, mid, paw }
}

fn build_tail(
    base: Vec3,
    seg_len: f32,
    species: PetSpecies,
    coat: PetCoat,
    elev_start: f32,
    curl_pitch: f32,
    wag_phase: f32,
    wag_amp: f32,
    wrap_side: f32,
) -> [Vec3; 6] {
    let mut pts = [base; 6];
    let prop = coat.proportions();
    if prop.short_nub_tail {
        // Corgi's signature adorable fluffy peach-butt nub tail (wiggles joyfully!)
        let nub_wag = wag_phase.sin() * wag_amp * 0.14;
        for i in 1..6 {
            let u = i as f32 / 5.0;
            pts[i] = Vec3::new(
                base.x - u * seg_len * 2.2,
                base.y + nub_wag * u,
                (base.z + 0.04 + u * 0.05).max(0.10),
            );
        }
        return pts;
    }

    let mut p = base;
    let mut pitch = elev_start;
    let is_husky = coat == PetCoat::HuskyDog;
    for i in 1..6 {
        let u = i as f32 / 5.0;
        let seg_curl = if is_husky {
            curl_pitch * 1.25 + 0.28
        } else if species == PetSpecies::Dog {
            curl_pitch * 0.75 + 0.12
        } else {
            curl_pitch
        };
        pitch += seg_curl * 0.28;
        let wag = if species == PetSpecies::Dog {
            (wag_phase - u * 0.55).sin() * wag_amp * (0.45 + 0.75 * u)
        } else {
            (wag_phase - u * 1.6).sin() * wag_amp * (0.25 + 0.85 * u)
        };
        let side = wrap_side * u * u + wag;
        let dx = -pitch.cos() * seg_len;
        let dz = pitch.sin() * seg_len;
        let dy = side * seg_len;
        p = Vec3::new(p.x + dx, p.y + dy, (p.z + dz).max(0.07));
        pts[i] = p;
    }
    pts
}

/// Evaluates the 3D skeletal pose for a given coat, animation clip, and normalized phase `t` in [0, 1].
pub fn evaluate_pose(coat: PetCoat, clip: AnimClip, t: f32) -> Pose {
    let p = coat.proportions();
    let species = coat.species();
    let t = t.rem_euclid(1.0);
    let half_l = p.body_len * 0.5;
    let h = p.body_height;
    let sy = p.stance_y;
    let paw_z = p.leg_r_paw * 0.88;

    // Base standing posture (plump chibi proportions matching Cat cursor)
    let mut hips = Vec3::new(-half_l, 0.0, h);
    let mut waist = Vec3::new(0.0, 0.0, h + 0.01);
    let mut chest = Vec3::new(half_l, 0.0, h + 0.03);
    let mut neck = Vec3::new(half_l + 0.09, 0.0, h + 0.15);
    let mut head = Vec3::new(half_l + 0.16, 0.0, h + 0.27);

    let mut head_yaw = 0.0_f32;
    let mut head_pitch = 0.0_f32;
    let mut head_roll = 0.0_f32;
    let mut ear_twitch = 0.0_f32;
    let mut ear_droop = 0.0_f32;

    let mut fl_paw = Vec3::new(half_l + 0.06, sy, paw_z);
    let mut fr_paw = Vec3::new(half_l + 0.06, -sy, paw_z);
    let mut bl_paw = Vec3::new(-half_l - 0.03, sy, paw_z);
    let mut br_paw = Vec3::new(-half_l - 0.03, -sy, paw_z);

    let mut tail_elev = if species == PetSpecies::Dog { 0.85 } else { 0.58 };
    let mut tail_curl = if species == PetSpecies::Dog { 0.55 } else { 0.85 };
    let mut tail_wag_phase = t * 2.0 * PI * if species == PetSpecies::Dog { 3.0 } else { 1.0 };
    let mut tail_wag_amp = if species == PetSpecies::Dog { 0.42 } else { 0.22 };
    let mut tail_wrap = 0.0_f32;

    let mut body_roll = 0.0_f32;
    let body_pitch = 0.0_f32;
    let mut body_yaw_offset = 0.0_f32;
    let mut roll_ball_amount = 0.0_f32;
    let mut roll_spin_angle = 0.0_f32;

    let mut eyes = EyeStyle::Normal;
    let mut mouth_open = 0.0_f32;
    let mut tongue_out = 0.0_f32;
    let show_zzz = 0.0_f32;
    let mut show_hearts = 0.0_f32;
    let mut show_stars = 0.0_f32;
    let mut show_speech = 0.0_f32;
    let mut show_loading = 0.0_f32;
    let mut paw_impact: Option<(Vec3, f32)> = None;
    let typing_spark: Option<(Vec3, f32, bool)> = None;
    let mut purr_lines = 0.0_f32;

    match clip {
        AnimClip::Idle => {
            let breathe = wave(t) * 0.022;
            waist.z += breathe;
            chest.z += breathe * 1.15;
            neck.z += breathe;
            head.z += breathe * 0.8;
            head_roll = (t * 2.0 * PI).sin() * 0.06;
            head_yaw = (t * 2.0 * PI).cos() * 0.08;
            if t > 0.72 && t < 0.84 {
                ear_twitch = ((t - 0.72) / 0.12 * PI).sin();
            }
            if species == PetSpecies::Dog {
                tongue_out = 0.35 + 0.15 * (t * 6.0 * PI).sin().abs();
            }
        }
        AnimClip::Walk => {
            let phase = t * 2.0 * PI;
            let is_corgi = coat == PetCoat::CorgiDog;
            let stride = if is_corgi { 0.18 } else { 0.24 };
            let lift = if is_corgi { 0.10 } else { 0.14 };

            let leg_step = |p_off: f32| -> (f32, f32) {
                let ph = phase + p_off;
                let s = ph.sin();
                let c = ph.cos();
                (s * stride, (-c).max(0.0) * lift)
            };

            let (fl_x, fl_z) = leg_step(0.0);
            let (br_x, br_z) = leg_step(0.25);
            let (fr_x, fr_z) = leg_step(PI);
            let (bl_x, bl_z) = leg_step(PI + 0.25);

            fl_paw.x += fl_x;
            fl_paw.z += fl_z;
            fr_paw.x += fr_x;
            fr_paw.z += fr_z;
            bl_paw.x += bl_x;
            bl_paw.z += bl_z;
            br_paw.x += br_x;
            br_paw.z += br_z;

            let bob = (phase * 2.0).sin() * 0.032;
            hips.z += bob;
            waist.z += bob * 1.1;
            chest.z += bob;
            neck.z += bob * 0.9;
            head.z += bob * 0.75;
            head.x += 0.04;
            head_pitch = 0.08;
            // Corgi gets extra cute peach-butt waddle!
            hips.y = phase.sin() * if is_corgi { 0.055 } else { 0.025 };
            chest.y = -phase.sin() * 0.02;
            ear_droop = (phase * 2.0).cos() * 0.12;
            tail_elev = if species == PetSpecies::Dog { 1.0 } else { 0.82 };
            tail_wag_phase = phase * if species == PetSpecies::Dog { 2.0 } else { 1.0 };
            tail_wag_amp = if species == PetSpecies::Dog { 0.55 } else { 0.28 };
            if species == PetSpecies::Dog {
                tongue_out = 0.45;
            }
        }
        AnimClip::Run => {
            let phase = t * 2.0 * PI;
            let bound = phase.sin();
            let airborne = (phase + 0.55).sin().max(0.0);
            let flex = phase.cos();

            if species == PetSpecies::Cat {
                // Cat hunting sprint: ultra-low sleek center of gravity, locked dilated pupils, low balancing tail
                hips.x -= flex * 0.11;
                chest.x += flex * 0.12;
                let jump_z = airborne * 0.15;
                hips.z = h * 0.84 + jump_z - bound * 0.05;
                waist.z = h * 0.86 + jump_z + 0.02;
                chest.z = h * 0.84 + jump_z + bound * 0.05;
                neck.x += flex * 0.10 + 0.10;
                neck.z = chest.z + 0.10;
                head.x += flex * 0.12 + 0.15;
                head.z = chest.z + 0.19;
                head_pitch = 0.08;
                ear_droop = 0.22;

                let f_reach = (phase + 0.25).sin();
                let f_lift = (phase + 0.25).cos().max(0.0);
                fl_paw.x += f_reach * 0.38 + 0.06;
                fl_paw.z += f_lift * 0.20 + jump_z * 0.55;
                fr_paw.x += (phase + 0.65).sin() * 0.38 + 0.06;
                fr_paw.z += (phase + 0.65).cos().max(0.0) * 0.20 + jump_z * 0.55;

                let b_reach = (phase + PI).sin();
                let b_lift = (phase + PI).cos().max(0.0);
                bl_paw.x += b_reach * 0.36 - 0.06;
                bl_paw.z += b_lift * 0.19 + jump_z * 0.55;
                br_paw.x += (phase + PI + 0.35).sin() * 0.36 - 0.06;
                br_paw.z += (phase + PI + 0.35).cos().max(0.0) * 0.19 + jump_z * 0.55;

                // Low trailing balance tail (integer 1.0x cycle multiple so tail NEVER snaps on loop wrap!)
                tail_elev = -0.06 + bound * 0.10;
                tail_curl = 0.08;
                tail_wag_phase = phase;
                tail_wag_amp = 0.10;
                eyes = EyeStyle::Dilated;
            } else {
                // Dog hunting sprint: head thrust forward, full 4-paw airborne suspension leap,
                // tail held taut & horizontal (NOT playful high wagging!)
                hips.x -= flex * 0.10;
                chest.x += flex * 0.12;
                let jump_z = airborne * 0.22; // dramatic full-suspension airborne sprint!
                hips.z += jump_z - bound * 0.06;
                waist.z += jump_z + 0.03;
                chest.z += jump_z + bound * 0.06;
                // Head reaches strongly forward with focused nose & gaze
                neck.x += flex * 0.10 + 0.14;
                neck.z += jump_z + bound * 0.03 - 0.05;
                head.x += flex * 0.12 + 0.20;
                head.z += jump_z + bound * 0.01 - 0.07;
                head_pitch = 0.05;
                ear_droop = 0.14;

                let f_reach = (phase + 0.2).sin();
                let f_lift = (phase + 0.2).cos().max(0.0);
                fl_paw.x += f_reach * 0.42 + 0.08;
                fl_paw.z += f_lift * 0.24 + jump_z * 0.72;
                fr_paw.x += (phase + 0.55).sin() * 0.42 + 0.08;
                fr_paw.z += (phase + 0.55).cos().max(0.0) * 0.24 + jump_z * 0.72;

                let b_reach = (phase + PI).sin();
                let b_lift = (phase + PI).cos().max(0.0);
                bl_paw.x += b_reach * 0.40 - 0.08;
                bl_paw.z += b_lift * 0.22 + jump_z * 0.72;
                br_paw.x += (phase + PI + 0.30).sin() * 0.40 - 0.08;
                br_paw.z += (phase + PI + 0.30).cos().max(0.0) * 0.22 + jump_z * 0.72;

                // Taut horizontal hunting tail moving gently with stride rhythm (NOT playful high wag!)
                tail_elev = 0.04 + bound * 0.12;
                tail_curl = 0.05;
                tail_wag_phase = phase;
                tail_wag_amp = 0.10;
                eyes = EyeStyle::Focused;
                mouth_open = 0.0;
                tongue_out = 0.0;
            }
        }
        AnimClip::Sit | AnimClip::Loading => {
            let breathe = wave(t) * 0.018;
            hips = Vec3::new(-0.24, 0.0, 0.24);
            waist = Vec3::new(-0.08, 0.0, 0.38 + breathe * 0.5);
            chest = Vec3::new(0.08, 0.0, 0.52 + breathe);
            neck = Vec3::new(0.14, 0.0, 0.68 + breathe);
            head = Vec3::new(0.18, 0.0, 0.82 + breathe * 0.8);

            fl_paw = Vec3::new(0.24, sy * 0.82, paw_z);
            fr_paw = Vec3::new(0.24, -sy * 0.82, paw_z);
            bl_paw = Vec3::new(-0.06, sy * 1.15, paw_z);
            br_paw = Vec3::new(-0.06, -sy * 1.15, paw_z);

            tail_elev = if species == PetSpecies::Dog { 0.45 } else { -0.15 };
            tail_curl = 0.2;
            tail_wrap = if species == PetSpecies::Cat { 0.65 } else { 0.0 };
            tail_wag_phase = t * 2.0 * PI * if species == PetSpecies::Dog { 4.0 } else { 1.0 };
            tail_wag_amp = if species == PetSpecies::Dog { 0.55 } else { 0.16 };

            if clip == AnimClip::Loading {
                head_roll = (t * 2.0 * PI).sin() * 0.14;
                show_loading = 1.0;
                eyes = EyeStyle::Normal;
            } else if species == PetSpecies::Dog {
                tongue_out = 0.45;
            }
        }
        AnimClip::LieDown => {
            let k = smoothstep(t);
            let sit = evaluate_pose(coat, AnimClip::Sit, 0.0);
            let sleep = evaluate_sleep_pose(coat, SleepVariant::Donut, 0.0, 0.0);
            return lerp_pose(sit, sleep, k);
        }
        AnimClip::Sleep => {
            return evaluate_sleep_pose(coat, SleepVariant::Donut, t, 0.0);
        }
        AnimClip::WakeUp => {
            if t < 0.45 {
                let k = smoothstep(t / 0.45);
                let mut pose = evaluate_sleep_pose(coat, SleepVariant::Donut, 0.0, 0.0);
                pose.show_zzz = 1.0 - k;
                pose.head.z += k * 0.18;
                pose.head_pitch = lerp(0.22, -0.05, k);
                pose.eyes = if k > 0.35 { EyeStyle::Squint } else { EyeStyle::Closed };
                return pose;
            } else {
                let k = smoothstep((t - 0.45) / 0.55);
                let low = evaluate_sleep_pose(coat, SleepVariant::Donut, 0.0, 0.0);
                let stand = evaluate_pose(coat, AnimClip::Idle, 0.0);
                let mut pose = lerp_pose(low, stand, k);
                pose.show_zzz = 0.0;
                pose.eyes = EyeStyle::Normal;
                return pose;
            }
        }
        AnimClip::LeftPaw | AnimClip::RightPaw => {
            let is_left = clip == AnimClip::LeftPaw;
            let sign = if is_left { 1.0 } else { -1.0 };
            let lift = smoothstep((t / 0.36).min(1.0));
            let swat = if t > 0.36 {
                smoothstep(((t - 0.36) / 0.30).min(1.0))
            } else {
                0.0
            };
            let recover = if t > 0.70 {
                smoothstep((t - 0.70) / 0.30)
            } else {
                0.0
            };
            let active = lift * (1.0 - recover);

            if species == PetSpecies::Cat {
                // Cat hunting swat: crouched low, taut shoulders, dilated pupils locked forward, low trembling tail!
                hips = Vec3::new(-half_l - 0.04 * active, -sign * 0.03 * active, lerp(h, 0.26, active));
                waist = Vec3::new(-0.02, -sign * 0.03 * active, lerp(h + 0.01, 0.28, active));
                chest = Vec3::new(half_l + 0.04 * active, -sign * 0.02 * active, lerp(h + 0.03, 0.32, active));
                neck = Vec3::new(chest.x + 0.10, 0.0, chest.z + 0.11);
                head = Vec3::new(chest.x + 0.18, 0.0, chest.z + 0.20);
                head_yaw = sign * 0.10 * active;
                head_pitch = lerp(0.06, 0.16, swat * (1.0 - recover));
                eyes = EyeStyle::Dilated;

                let swat_paw = Vec3::new(
                    half_l + 0.14 + 0.42 * active + 0.20 * swat * (1.0 - recover),
                    sign * (sy * 0.96),
                    paw_z + 0.34 * active - 0.22 * swat * (1.0 - recover),
                );
                if is_left {
                    fl_paw = swat_paw;
                } else {
                    fr_paw = swat_paw;
                }
                if swat > 0.25 && recover < 0.5 {
                    paw_impact = Some((swat_paw, 1.0 - recover));
                }
                tail_elev = -0.14;
                tail_curl = 0.08;
                tail_wag_phase = t * 14.0 * PI;
                tail_wag_amp = 0.14;
            } else {
                // Dog pointing-paw strike: head thrust forward with intense focus, single forepaw lifted & crisp strike,
                // horizontal taut pointer tail!
                hips = Vec3::new(-half_l, -sign * 0.02 * active, h);
                waist = Vec3::new(0.02 * active, -sign * 0.02 * active, h + 0.01);
                chest = Vec3::new(half_l + 0.06 * active, 0.0, h + 0.02);
                neck = Vec3::new(chest.x + 0.14 + 0.06 * active, 0.0, chest.z + 0.10);
                head = Vec3::new(chest.x + 0.24 + 0.08 * active, 0.0, chest.z + 0.17);
                head_yaw = sign * 0.06 * active;
                head_pitch = 0.04;
                eyes = EyeStyle::Focused;

                let swat_paw = Vec3::new(
                    half_l + 0.14 + 0.34 * active + 0.14 * swat * (1.0 - recover),
                    sign * (sy * 0.92),
                    paw_z + 0.36 * active - 0.22 * swat * (1.0 - recover),
                );
                if is_left {
                    fl_paw = swat_paw;
                } else {
                    fr_paw = swat_paw;
                }
                if swat > 0.25 && recover < 0.5 {
                    paw_impact = Some((swat_paw, 1.0 - recover));
                }
                tail_elev = 0.04;
                tail_curl = 0.04;
                tail_wag_amp = 0.03;
            }
        }
        AnimClip::BothPaws => {
            if species == PetSpecies::Cat {
                // CAT HUNTING AMBUSH & POUNCE:
                // Phase A (0.00..0.44): Belly pressed near ground, taut scapulae, huge dilated pupils,
                //                       low trembling tail + short rapid pre-jump butt-wiggle!
                // Phase B (0.44..0.78): Explosive airborne pounce with ALL 4 LIMBS SPLAYED OUT!
                // Phase C (0.78..1.00): Agile landing recovery
                if t < 0.44 {
                    let crouch = smoothstep((t / 0.18).min(1.0));
                    // Short rapid pre-jump butt-wiggle right before launching (t in 0.24..0.44)!
                    let wiggle_env = if t > 0.24 {
                        ((t - 0.24) / 0.20).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let butt_wiggle = (t * 34.0 * PI).sin() * 0.055 * wiggle_env;

                    hips = Vec3::new(-half_l - 0.06 * crouch, butt_wiggle, lerp(h, 0.23, crouch));
                    waist = Vec3::new(-0.02, butt_wiggle * 0.45, lerp(h + 0.01, 0.20, crouch)); // belly hugs ground!
                    chest = Vec3::new(half_l + 0.05 * crouch, 0.0, lerp(h + 0.03, 0.22, crouch)); // taut scapulae low!
                    neck = Vec3::new(chest.x + 0.11, 0.0, chest.z + 0.07);
                    head = Vec3::new(chest.x + 0.19, 0.0, chest.z + 0.14);
                    head_pitch = 0.04 * crouch; // locked straight forward onto target!
                    ear_droop = 0.24 * crouch;
                    eyes = EyeStyle::Dilated;

                    fl_paw = Vec3::new(half_l + 0.16 * crouch, sy * 1.08, paw_z);
                    fr_paw = Vec3::new(half_l + 0.16 * crouch, -sy * 1.08, paw_z);
                    bl_paw = Vec3::new(-half_l - 0.04 + butt_wiggle * 0.5, sy * 1.12, paw_z);
                    br_paw = Vec3::new(-half_l - 0.04 - butt_wiggle * 0.5, -sy * 1.12, paw_z);

                    // Low ground-hugging tail with subtle tense tip tremor
                    tail_elev = -0.18;
                    tail_curl = 0.06;
                    tail_wag_phase = t * 26.0 * PI;
                    tail_wag_amp = 0.12 + 0.10 * wiggle_env;
                } else if t < 0.78 {
                    let u = (t - 0.44) / 0.34;
                    let arc = (u * PI).sin();
                    let reach = smoothstep((u * 1.4).min(1.0));
                    let leap_z = arc * 0.44;
                    let leap_x = (u - 0.35) * 0.28;

                    hips = Vec3::new(-half_l - 0.12 * arc + leap_x, 0.0, 0.26 + leap_z * 0.85);
                    waist = Vec3::new(leap_x, 0.0, 0.30 + leap_z);
                    chest = Vec3::new(half_l + 0.12 * arc + leap_x, 0.0, 0.34 + leap_z * 1.05);
                    neck = Vec3::new(chest.x + 0.12, 0.0, chest.z + 0.10);
                    head = Vec3::new(chest.x + 0.20, 0.0, chest.z + 0.18);
                    head_pitch = lerp(-0.14, 0.20, u);
                    ear_droop = 0.18;
                    eyes = EyeStyle::Dilated;

                    // ALL FOUR LIMBS SPLAYED OUT in dramatic airborne pounce!
                    fl_paw = Vec3::new(chest.x + 0.42 * reach, sy * 1.55, (0.28 + leap_z * 0.75 - u * 0.18).max(paw_z));
                    fr_paw = Vec3::new(chest.x + 0.42 * reach, -sy * 1.55, (0.28 + leap_z * 0.75 - u * 0.18).max(paw_z));
                    bl_paw = Vec3::new(hips.x - 0.36 * arc, sy * 1.35, (0.16 + leap_z * 0.65).max(paw_z));
                    br_paw = Vec3::new(hips.x - 0.36 * arc, -sy * 1.35, (0.16 + leap_z * 0.65).max(paw_z));

                    if u > 0.58 {
                        paw_impact = Some((Vec3::new(chest.x + 0.44, 0.0, paw_z + 0.08), 1.0 - (u - 0.58) / 0.42));
                    }
                    tail_elev = 0.12 - u * 0.18;
                    tail_curl = 0.08;
                    tail_wag_amp = 0.06;
                } else {
                    let rec = smoothstep((t - 0.78) / 0.22);
                    let stand = evaluate_pose(coat, AnimClip::Idle, 0.0);
                    let land = Pose {
                        hips: Vec3::new(-half_l, 0.0, 0.32),
                        waist: Vec3::new(0.0, 0.0, 0.34),
                        chest: Vec3::new(half_l + 0.04, 0.0, 0.35),
                        neck: Vec3::new(half_l + 0.14, 0.0, 0.47),
                        head: Vec3::new(half_l + 0.22, 0.0, 0.56),
                        head_yaw: 0.0,
                        head_pitch: 0.12,
                        head_roll: 0.0,
                        ear_twitch: 0.0,
                        ear_droop: 0.10,
                        legs: [
                            solve_leg(Vec3::new(half_l + 0.04, sy, 0.30), Vec3::new(half_l + 0.22, sy * 1.1, paw_z), 1.0),
                            solve_leg(Vec3::new(half_l + 0.04, -sy, 0.30), Vec3::new(half_l + 0.22, -sy * 1.1, paw_z), 1.0),
                            solve_leg(Vec3::new(-half_l, sy, 0.28), Vec3::new(-half_l - 0.08, sy, paw_z), -0.8),
                            solve_leg(Vec3::new(-half_l, -sy, 0.28), Vec3::new(-half_l - 0.08, -sy, paw_z), -0.8),
                        ],
                        tail: build_tail(Vec3::new(-half_l - p.hip_r * 0.55, 0.0, 0.34), p.tail_seg_len, species, coat, 0.05, 0.15, 0.0, 0.05, 0.0),
                        body_roll: 0.0,
                        body_pitch: 0.0,
                        body_yaw_offset: 0.0,
                        roll_ball_amount: 0.0,
                        roll_spin_angle: 0.0,
                        eyes: EyeStyle::Dilated,
                        mouth_open: 0.0,
                        tongue_out: 0.0,
                        show_zzz: 0.0,
                        show_hearts: 0.0,
                        show_stars: 0.0,
                        show_speech: 0.0,
                        show_loading: 0.0,
                        paw_impact: None,
                        typing_spark: None,
                        purr_lines: 0.0,
                        show_yarn: false,
                        yarn_pos: Vec3::ZERO,
                    };
                    return lerp_pose(land, stand, rec);
                }
            } else {
                // DOG HUNTING POINTER FREEZE & AIRBORNE SPRINT LEAP:
                // Phase A (0.00..0.46): Classic Working/Pointer Dog FREEZE — head thrust forward,
                //                       nose & gaze laser-locked, ONE front paw tucked/lifted still,
                //                       tail held rigid & horizontal!
                // Phase B (0.46..0.80): Explosive 4-paw airborne sprint lunge forward!
                // Phase C (0.80..1.00): Agile landing recovery
                if t < 0.46 {
                    let lock = smoothstep((t / 0.16).min(1.0));
                    hips = Vec3::new(-half_l, 0.0, h + 0.02 * lock);
                    waist = Vec3::new(0.03 * lock, 0.0, h + 0.03 * lock);
                    chest = Vec3::new(half_l + 0.06 * lock, 0.0, h + 0.02 * lock);
                    // Head extended strongly straight forward like a pointer locking onto quarry!
                    neck = Vec3::new(chest.x + 0.16 + 0.08 * lock, 0.0, chest.z + 0.06);
                    head = Vec3::new(chest.x + 0.27 + 0.11 * lock, 0.0, chest.z + 0.11);
                    head_pitch = 0.02;
                    ear_droop = 0.0;
                    eyes = EyeStyle::Focused;
                    tongue_out = 0.0;

                    // Classic Pointer single forepaw lifted & frozen in mid-air!
                    fl_paw = Vec3::new(half_l + 0.16 * lock, sy * 0.92, paw_z + 0.26 * lock);
                    fr_paw = Vec3::new(half_l + 0.06, -sy * 0.96, paw_z);
                    bl_paw = Vec3::new(-half_l - 0.10 * lock, sy, paw_z);
                    br_paw = Vec3::new(-half_l - 0.04 * lock, -sy, paw_z);

                    // Rigid horizontal hunting tail (zero playful wag!)
                    tail_elev = 0.03;
                    tail_curl = 0.02;
                    tail_wag_amp = 0.01;
                } else if t < 0.80 {
                    let u = (t - 0.46) / 0.34;
                    let arc = (u * PI).sin();
                    let leap_z = arc * 0.34;
                    let leap_x = (u - 0.35) * 0.30;

                    hips = Vec3::new(-half_l - 0.10 * arc + leap_x, 0.0, h + leap_z * 0.9);
                    waist = Vec3::new(leap_x, 0.0, h + 0.02 + leap_z);
                    chest = Vec3::new(half_l + 0.12 * arc + leap_x, 0.0, h + 0.03 + leap_z);
                    neck = Vec3::new(chest.x + 0.18, 0.0, chest.z + 0.06);
                    head = Vec3::new(chest.x + 0.29, 0.0, chest.z + 0.11);
                    head_pitch = 0.04;
                    ear_droop = 0.14;
                    eyes = EyeStyle::Focused;
                    tongue_out = 0.0;

                    // Full 4-paw airborne hunting sprint extension!
                    fl_paw = Vec3::new(chest.x + 0.44 * arc + 0.10, sy * 1.05, (paw_z + leap_z + 0.10 * arc).max(paw_z));
                    fr_paw = Vec3::new(chest.x + 0.36 * arc + 0.06, -sy * 1.05, (paw_z + leap_z + 0.06 * arc).max(paw_z));
                    bl_paw = Vec3::new(hips.x - 0.42 * arc - 0.06, sy * 1.0, (paw_z + leap_z * 0.85).max(paw_z));
                    br_paw = Vec3::new(hips.x - 0.38 * arc - 0.04, -sy * 1.0, (paw_z + leap_z * 0.85).max(paw_z));

                    if u > 0.62 {
                        paw_impact = Some((Vec3::new(chest.x + 0.36, 0.0, paw_z + 0.06), 1.0 - (u - 0.62) / 0.38));
                    }
                    // Tail stays taut and horizontal throughout sprint!
                    tail_elev = 0.04;
                    tail_curl = 0.03;
                    tail_wag_phase = u * 2.0 * PI;
                    tail_wag_amp = 0.06;
                } else {
                    let rec = smoothstep((t - 0.80) / 0.20);
                    let stand = evaluate_pose(coat, AnimClip::Idle, 0.0);
                    let mut land = evaluate_pose(coat, AnimClip::Idle, 0.0);
                    land.head.x += 0.14;
                    land.eyes = EyeStyle::Focused;
                    land.tongue_out = 0.0;
                    return lerp_pose(land, stand, rec);
                }
            }
        }
        AnimClip::SpinAndFall => {
            if t < 0.38 {
                let u = t / 0.38;
                body_yaw_offset = u * 4.0 * PI;
                let hop = (u * PI).sin() * 0.16;
                hips.z += hop;
                waist.z += hop;
                chest.z += hop;
                neck.z += hop;
                head.z += hop;
                fl_paw.z += hop;
                fr_paw.z += hop;
                bl_paw.z += hop;
                br_paw.z += hop;
                eyes = EyeStyle::Wide;
                show_stars = u;
            } else if t < 0.78 {
                let u = (t - 0.38) / 0.40;
                let fall = smoothstep((u * 3.0).min(1.0));
                body_roll = fall * 1.48; // falls onto side/back!
                let drop = fall * 0.22;
                hips.z -= drop;
                waist.z -= drop;
                chest.z -= drop;
                neck.z -= drop;
                head.z -= drop * 0.9;
                let flail = (u * 6.0 * PI).sin() * 0.10;
                fl_paw = Vec3::new(half_l + 0.12 + flail, sy + 0.12, 0.36);
                fr_paw = Vec3::new(half_l + 0.08 - flail, -sy - 0.08, 0.40);
                bl_paw = Vec3::new(-half_l - 0.06 - flail, sy + 0.10, 0.34);
                br_paw = Vec3::new(-half_l - 0.08 + flail, -sy - 0.08, 0.38);
                eyes = EyeStyle::Wide;
                show_stars = 1.0;
                ear_droop = 0.4;
            } else {
                let rec = smoothstep((t - 0.78) / 0.22);
                body_roll = lerp(1.48, 0.0, rec);
                show_stars = 1.0 - rec;
                eyes = if rec > 0.6 { EyeStyle::Normal } else { EyeStyle::Wide };
            }
        }
        AnimClip::PurrAndTurn => {
            body_yaw_offset = (t * 2.0 * PI).sin() * 0.42;
            let wiggle = (t * 10.0 * PI).sin() * 0.025;
            waist.y += wiggle;
            chest.y -= wiggle;
            head.y += wiggle * 1.2;
            head_roll = (t * 4.0 * PI).sin() * 0.18;
            head_pitch = -0.06;
            eyes = EyeStyle::Happy;
            show_hearts = 1.0;
            purr_lines = 1.0;
            tail_elev = 1.15;
            tail_wag_phase = t * 10.0 * PI;
            tail_wag_amp = if species == PetSpecies::Dog { 0.85 } else { 0.42 };
            if species == PetSpecies::Dog {
                mouth_open = 0.35;
                tongue_out = 0.85;
            }
        }
        AnimClip::Stretch => {
            // Iconic front-down / hips-high cat stretch (and playful dog bow!)
            let k = ping_pong(t);
            hips = Vec3::new(-half_l - 0.06 * k, 0.0, h + 0.16 * k);
            waist = Vec3::new(-0.02, 0.0, h - 0.06 * k);
            chest = Vec3::new(half_l + 0.06 * k, 0.0, lerp(h + 0.03, 0.20, k));
            neck = Vec3::new(half_l + 0.16 * k + 0.12, 0.0, lerp(h + 0.17, 0.26, k));
            head = Vec3::new(half_l + 0.20 * k + 0.21, 0.0, lerp(h + 0.31, 0.36, k));
            head_pitch = -0.18 * k;

            fl_paw = Vec3::new(half_l + 0.08 + 0.44 * k, sy * 0.9, paw_z);
            fr_paw = Vec3::new(half_l + 0.08 + 0.44 * k, -sy * 0.9, paw_z);
            bl_paw = Vec3::new(-half_l - 0.08 * k, sy, paw_z);
            br_paw = Vec3::new(-half_l - 0.08 * k, -sy, paw_z);

            tail_elev = lerp(0.7, 1.38, k);
            tail_curl = lerp(0.6, 0.22, k);
            tail_wag_amp = if species == PetSpecies::Dog { 0.72 } else { 0.12 };
            eyes = if k > 0.35 { EyeStyle::Squint } else { EyeStyle::Normal };
            if species == PetSpecies::Dog && k > 0.25 {
                tongue_out = 0.65 * k;
            }
        }
        AnimClip::Speak => {
            // Crisp pop-in (0..0.10), rock-steady hold (0.10..0.82), smooth fade-out (0.82..1.0)
            let bubble = if t < 0.10 {
                smoothstep(t / 0.10)
            } else if t < 0.82 {
                1.0
            } else {
                1.0 - smoothstep((t - 0.82) / 0.18)
            };
            let pop = ping_pong((t * 1.4).min(1.0));
            let hop = (t * PI * 1.6).min(PI).sin().powi(2) * 0.09;
            hips.z += hop * 0.5;
            waist.z += hop * 0.8;
            chest.z += hop * 1.1;
            neck.z += hop * 1.2 + pop * 0.05;
            head.z += hop * 1.2 + pop * 0.07;
            head_pitch = -0.20 * pop;
            mouth_open = pop * 0.9;
            if species == PetSpecies::Dog {
                tongue_out = 0.55 * pop;
                tail_wag_phase = t * 10.0 * PI;
                tail_wag_amp = 0.78;
            } else {
                tail_elev = 1.08;
            }
            show_speech = bubble;
        }
        AnimClip::Typing => {
            let demo = TypingDynamics {
                active: 1.0,
                left_strike: (t * 2.0 * PI).sin().max(0.0),
                right_strike: (t * 2.0 * PI + PI).sin().max(0.0),
                enter_slam: 0.0,
                backspace_tilt: 0.0,
                intensity: 0.65,
                weight_shift: (t * 2.0 * PI).sin() * 0.35,
                rhythm_phase: t * 2.0 * PI,
                tail_phase: t * 4.0 * PI,
                spark_side: 1,
                spark_alpha: 0.7,
            };
            return evaluate_typing_pose(coat, &demo, t * 4.0);
        }
        AnimClip::Roll => {
            roll_ball_amount = 1.0;
            roll_spin_angle = t * 2.0 * PI;
            let bounce = (t * 4.0 * PI).sin().abs() * 0.05;
            hips = Vec3::new(-0.12, 0.0, 0.34 + bounce);
            waist = Vec3::new(0.0, 0.0, 0.36 + bounce);
            chest = Vec3::new(0.12, 0.0, 0.34 + bounce);
            neck = Vec3::new(0.14, 0.0, 0.36 + bounce);
            head = Vec3::new(0.14, 0.0, 0.38 + bounce);
            fl_paw = Vec3::new(0.10, sy * 0.5, 0.26);
            fr_paw = Vec3::new(0.10, -sy * 0.5, 0.26);
            bl_paw = Vec3::new(-0.10, sy * 0.5, 0.26);
            br_paw = Vec3::new(-0.10, -sy * 0.5, 0.26);
            eyes = EyeStyle::Closed;
        }
    }

    let fl_root = Vec3::new(chest.x + 0.02, sy, chest.z - 0.05);
    let fr_root = Vec3::new(chest.x + 0.02, -sy, chest.z - 0.05);
    let bl_root = Vec3::new(hips.x - 0.02, sy, hips.z - 0.04);
    let br_root = Vec3::new(hips.x - 0.02, -sy, hips.z - 0.04);

    let legs = [
        solve_leg(fl_root, fl_paw, 1.0),
        solve_leg(fr_root, fr_paw, 1.0),
        solve_leg(bl_root, bl_paw, -0.8),
        solve_leg(br_root, br_paw, -0.8),
    ];

    let tail_root = Vec3::new(hips.x - p.hip_r * 0.55, hips.y, hips.z + 0.05);
    let tail = build_tail(
        tail_root,
        p.tail_seg_len,
        species,
        coat,
        tail_elev,
        tail_curl,
        tail_wag_phase,
        tail_wag_amp,
        tail_wrap,
    );

    Pose {
        hips,
        waist,
        chest,
        neck,
        head,
        head_yaw,
        head_pitch,
        head_roll,
        ear_twitch,
        ear_droop,
        legs,
        tail,
        body_roll,
        body_pitch,
        body_yaw_offset,
        roll_ball_amount,
        roll_spin_angle,
        eyes,
        mouth_open,
        tongue_out,
        show_zzz,
        show_hearts,
        show_stars,
        show_speech,
        show_loading,
        paw_impact,
        typing_spark,
        purr_lines,
        show_yarn: false,
        yarn_pos: Vec3::ZERO,
    }
}

/// Evaluates one of the 3 distinct, realistic sleep postures:
/// 1. `Donut`: Curled tight into a donut ball, tail wrapped around the outside covering nose/belly.
/// 2. `SupermanSploot`: Fully relaxed elongated sploot (front paws forward, hind legs straight back, tail flat back).
/// 3. `DreamTwitch`: Cozy side-lying sleep with shallow-sleep tail flicks & REM dream paw/ear/tail twitches!
/// `shallow_flick` in [0, 1] injects a live "I heard you, don't bother me" tail-tip tap & ear twitch.
pub fn evaluate_sleep_pose(
    coat: PetCoat,
    variant: SleepVariant,
    t: f32,
    shallow_flick: f32,
) -> Pose {
    let p = coat.proportions();
    let species = coat.species();
    let t = t.rem_euclid(1.0);
    let sy = p.stance_y;
    let paw_z = p.leg_r_paw * 0.85;
    let breathe = wave(t) * 0.022;
    let flick_wave = (t * 14.0 * PI).sin() * shallow_flick;

    match variant {
        SleepVariant::Donut => {
            // Tight C-shaped donut ball on ground: spine arcs along back (+Y), head tucks in front (-Y),
            // and the fluffy tail wraps around the camera-facing front (-Y) right across the nose & belly!
            let hips = Vec3::new(-0.20, 0.06, 0.20 + breathe * 0.4);
            let waist = Vec3::new(-0.04, 0.22, 0.22 + breathe);
            let chest = Vec3::new(0.18, 0.14, 0.21 + breathe * 0.85);
            let neck = Vec3::new(0.24, -0.04, 0.21 + breathe * 0.5);
            let head = Vec3::new(0.14, -0.18, 0.23 + breathe * 0.25);

            // Paws tucked snugly inside the warm curl
            let fl_paw = Vec3::new(0.12, -0.04, paw_z * 0.9);
            let fr_paw = Vec3::new(0.18, 0.04, paw_z * 0.9);
            let bl_paw = Vec3::new(-0.10, -0.06, paw_z * 0.9);
            let br_paw = Vec3::new(-0.16, 0.04, paw_z * 0.9);

            let fl_root = Vec3::new(chest.x, chest.y + 0.08, chest.z - 0.04);
            let fr_root = Vec3::new(chest.x, chest.y - 0.08, chest.z - 0.04);
            let bl_root = Vec3::new(hips.x, hips.y + 0.08, hips.z - 0.04);
            let br_root = Vec3::new(hips.x, hips.y - 0.08, hips.z - 0.04);
            let legs = [
                solve_leg(fl_root, fl_paw, 0.4),
                solve_leg(fr_root, fr_paw, 0.4),
                solve_leg(bl_root, bl_paw, -0.4),
                solve_leg(br_root, br_paw, -0.4),
            ];

            // Tail wraps tightly around the outside (-Y front arc) all the way across the nose & cheeks!
            let mut tail = [Vec3::ZERO; 6];
            if p.short_nub_tail {
                let base = Vec3::new(hips.x - 0.14, hips.y - 0.04, 0.18);
                for i in 0..6 {
                    let u = i as f32 / 5.0;
                    tail[i] = Vec3::new(
                        base.x - u * 0.07,
                        base.y - u * 0.08 + flick_wave * 0.05 * u,
                        0.17,
                    );
                }
            } else {
                let arc_pts = [
                    Vec3::new(-0.26, -0.04, 0.16),
                    Vec3::new(-0.24, -0.24, 0.15),
                    Vec3::new(-0.08, -0.37, 0.15),
                    Vec3::new(0.11, -0.38, 0.16),
                    Vec3::new(0.25, -0.30, 0.17),
                    Vec3::new(0.28 + flick_wave * 0.04, -0.16 + flick_wave * 0.08, 0.17),
                ];
                tail = arc_pts;
            }

            Pose {
                hips,
                waist,
                chest,
                neck,
                head,
                head_yaw: -1.85, // sleepy face peeking snugly behind the warm wrapped tail!
                head_pitch: 0.24,
                head_roll: 0.16,
                ear_twitch: shallow_flick * 0.75,
                ear_droop: 0.24,
                legs,
                tail,
                body_roll: 0.0,
                body_pitch: 0.0,
                body_yaw_offset: 0.0,
                roll_ball_amount: 0.0,
                roll_spin_angle: 0.0,
                eyes: EyeStyle::Closed,
                mouth_open: 0.0,
                tongue_out: 0.0,
                show_zzz: 1.0,
                show_hearts: 0.0,
                show_stars: 0.0,
                show_speech: 0.0,
                show_loading: 0.0,
                paw_impact: None,
                typing_spark: None,
                purr_lines: 0.0,
                show_yarn: false,
                yarn_pos: Vec3::ZERO,
            }
        }
        SleepVariant::SupermanSploot => {
            // Iconic relaxed "Superman" flat sploot (front paws stretched forward, hind legs stretched straight back!)
            let stretch_x = if coat == PetCoat::CorgiDog { 0.42 } else { 0.38 };
            let hips = Vec3::new(-stretch_x, 0.0, 0.18 + breathe * 0.4);
            let waist = Vec3::new(-0.02, 0.0, 0.20 + breathe);
            let chest = Vec3::new(stretch_x * 0.82, 0.0, 0.19 + breathe * 0.75);
            let neck = Vec3::new(stretch_x * 0.82 + 0.15, 0.0, 0.18 + breathe * 0.3);
            let head = Vec3::new(stretch_x * 0.82 + 0.26, 0.0, 0.20 + breathe * 0.2);

            let fl_paw = Vec3::new(head.x + 0.28, sy * 1.02, paw_z * 0.85);
            let fr_paw = Vec3::new(head.x + 0.25, -sy * 1.02, paw_z * 0.85);
            let bl_paw = Vec3::new(hips.x - 0.38, sy * 0.88, paw_z * 0.82);
            let br_paw = Vec3::new(hips.x - 0.36, -sy * 0.88, paw_z * 0.82);

            let fl_root = Vec3::new(chest.x + 0.04, sy, chest.z - 0.03);
            let fr_root = Vec3::new(chest.x + 0.04, -sy, chest.z - 0.03);
            let bl_root = Vec3::new(hips.x - 0.04, sy, hips.z - 0.03);
            let br_root = Vec3::new(hips.x - 0.04, -sy, hips.z - 0.03);
            let legs = [
                solve_leg(fl_root, fl_paw, 0.3),
                solve_leg(fr_root, fr_paw, 0.3),
                solve_leg(bl_root, bl_paw, -0.3),
                solve_leg(br_root, br_paw, -0.3),
            ];

            // Tail lies flat and completely relaxed straight back along the spine centerline!
            let mut tail = [Vec3::ZERO; 6];
            let base = Vec3::new(hips.x - p.hip_r * 0.65, 0.0, 0.14);
            let seg = if p.short_nub_tail { 0.042 } else { p.tail_seg_len * 0.92 };
            for i in 0..6 {
                let u = i as f32 / 5.0;
                let tip_flick = (wave(t) * 0.03 + flick_wave * 0.16) * u * u;
                tail[i] = Vec3::new(base.x - i as f32 * seg, tip_flick, (0.14 - u * 0.05).max(0.07));
            }

            Pose {
                hips,
                waist,
                chest,
                neck,
                head,
                head_yaw: 0.12,
                head_pitch: 0.18,
                head_roll: 0.16, // cozy cheek resting slightly sideways on the floor
                ear_twitch: shallow_flick * 0.85,
                ear_droop: 0.28,
                legs,
                tail,
                body_roll: 0.0,
                body_pitch: 0.0,
                body_yaw_offset: 0.0,
                roll_ball_amount: 0.0,
                roll_spin_angle: 0.0,
                eyes: EyeStyle::Closed,
                mouth_open: 0.0,
                tongue_out: if species == PetSpecies::Dog { 0.25 } else { 0.0 },
                show_zzz: 1.0,
                show_hearts: 0.0,
                show_stars: 0.0,
                show_speech: 0.0,
                show_loading: 0.0,
                paw_impact: None,
                typing_spark: None,
                purr_lines: 0.0,
                show_yarn: false,
                yarn_pos: Vec3::ZERO,
            }
        }
        SleepVariant::DreamTwitch => {
            // Side-lying cozy sleep with TWO authentic real-pet tail/dream phenomena:
            // (a) Shallow-sleep tail tap/flick (t in 0.32..0.50 or live shallow_flick): "I heard you, let me sleep!"
            // (b) Deep REM dream twitch (t in 0.64..0.88): paws paddle/twitch in sleep, ears twitch, tail wags happily!
            let shallow_env = if t > 0.32 && t < 0.50 {
                ((t - 0.32) / 0.18 * PI).sin()
            } else {
                0.0
            }
            .max(shallow_flick);

            let rem_env = if t > 0.64 && t < 0.88 {
                ((t - 0.64) / 0.24 * PI).sin()
            } else {
                0.0
            };

            let hips = Vec3::new(-0.28, 0.0, 0.22 + breathe * 0.4);
            let waist = Vec3::new(0.0, 0.02, 0.24 + breathe);
            let chest = Vec3::new(0.24, 0.0, 0.23 + breathe * 0.8);
            let neck = Vec3::new(0.36, -0.02, 0.23 + breathe * 0.4);
            let head = Vec3::new(0.45, -0.04, 0.24 + breathe * 0.2);

            // REM dream paw paddling (dreaming of chasing a ball / running!)
            let p_run1 = (t * 28.0 * PI).sin() * 0.13 * rem_env;
            let p_run2 = (t * 28.0 * PI + PI * 0.8).sin() * 0.12 * rem_env;
            let p_lift1 = (t * 28.0 * PI).cos().abs() * 0.08 * rem_env;
            let p_lift2 = (t * 28.0 * PI + 1.1).cos().abs() * 0.08 * rem_env;

            let fl_paw = Vec3::new(0.36 + p_run1, sy + 0.18, 0.22 + p_lift1);
            let fr_paw = Vec3::new(0.30 - p_run2, sy + 0.08, 0.14 + p_lift2);
            let bl_paw = Vec3::new(-0.34 - p_run2, sy + 0.16, 0.20 + p_lift2);
            let br_paw = Vec3::new(-0.30 + p_run1, sy + 0.06, 0.13 + p_lift1);

            let fl_root = Vec3::new(chest.x + 0.02, sy * 0.7, chest.z - 0.02);
            let fr_root = Vec3::new(chest.x + 0.02, -sy * 0.3, chest.z - 0.06);
            let bl_root = Vec3::new(hips.x - 0.02, sy * 0.7, hips.z - 0.02);
            let br_root = Vec3::new(hips.x - 0.02, -sy * 0.3, hips.z - 0.06);
            let legs = [
                solve_leg(fl_root, fl_paw, 0.6),
                solve_leg(fr_root, fr_paw, 0.6),
                solve_leg(bl_root, bl_paw, -0.5),
                solve_leg(br_root, br_paw, -0.5),
            ];

            // Tail rests relaxed behind spine, flicking tip during shallow sleep & wagging during REM dreams!
            let mut tail = [Vec3::ZERO; 6];
            let base = Vec3::new(hips.x - p.hip_r * 0.6, 0.0, 0.18);
            let seg = if p.short_nub_tail { 0.044 } else { p.tail_seg_len * 0.92 };
            let tap_z = (t * 16.0 * PI).sin().abs() * 0.18 * shallow_env;
            let wag_y = (t * 18.0 * PI).sin() * (0.28 * rem_env + 0.18 * shallow_env);
            for i in 0..6 {
                let u = i as f32 / 5.0;
                tail[i] = Vec3::new(
                    base.x - i as f32 * seg,
                    -0.08 * u + wag_y * u * u,
                    (0.16 - u * 0.06 + tap_z * u * u).max(0.08),
                );
            }

            let ear_tw = (shallow_env * 0.9 + rem_env * (t * 22.0 * PI).sin().abs() * 0.95).clamp(0.0, 1.0);

            Pose {
                hips,
                waist,
                chest,
                neck,
                head,
                head_yaw: -0.18,
                head_pitch: 0.12 + rem_env * 0.06,
                head_roll: 0.18,
                ear_twitch: ear_tw,
                ear_droop: 0.24,
                legs,
                tail,
                body_roll: 1.05, // cozy relaxed side-lying posture!
                body_pitch: 0.0,
                body_yaw_offset: 0.0,
                roll_ball_amount: 0.0,
                roll_spin_angle: 0.0,
                eyes: if rem_env > 0.35 { EyeStyle::Happy } else { EyeStyle::Closed },
                mouth_open: 0.0,
                tongue_out: if species == PetSpecies::Dog && rem_env > 0.3 { 0.35 } else { 0.0 },
                show_zzz: 1.0,
                show_hearts: 0.0,
                show_stars: rem_env * 0.65, // cute tiny dreamy stars during REM dream burst!
                show_speech: 0.0,
                show_loading: 0.0,
                paw_impact: None,
                typing_spark: None,
                purr_lines: 0.0,
                show_yarn: false,
                yarn_pos: Vec3::ZERO,
            }
        }
    }
}

/// Evaluates a smooth, organic, biomechanically-paced typing pose.
/// Uses integrated phases and smooth strike arcs so even ultra-fast typing stays graceful and never jitters.
pub fn evaluate_typing_pose(coat: PetCoat, td: &TypingDynamics, time_sec: f32) -> Pose {
    let p = coat.proportions();
    let species = coat.species();
    let sy = p.stance_y;
    let paw_z = p.leg_r_paw * 0.88;

    // Smooth continuous organic groove (integrated phase — ZERO phase jumps when typing speed changes!)
    let groove_a = td.rhythm_phase.sin();
    let groove_b = (td.rhythm_phase * 0.5 + 0.7).cos();
    let gentle_bob = groove_a * (0.012 + td.intensity * 0.014);
    let slam_dip = td.enter_slam * 0.095;
    let focus_lean = 0.05 + td.intensity * 0.085 + td.enter_slam * 0.06;

    // Perched upright typing sit with soft low-passed weight shift
    let shift_y = td.weight_shift * 0.042;
    let hips = Vec3::new(-0.24, -shift_y * 0.3, 0.24);
    let waist = Vec3::new(-0.04 + focus_lean * 0.3, shift_y * 0.35, 0.40 + gentle_bob - slam_dip * 0.3);
    let chest = Vec3::new(0.14 + focus_lean * 0.65, shift_y * 0.6, 0.56 + gentle_bob * 1.15 - slam_dip * 0.7);
    let neck = Vec3::new(0.21 + focus_lean * 0.85, shift_y * 0.7, 0.70 + gentle_bob - slam_dip * 0.9);
    let head = Vec3::new(0.27 + focus_lean, shift_y * 0.75, 0.82 + gentle_bob * 0.8 - slam_dip);

    // Calm expressive head rhythm: gentle nod with tempo, smooth tilt on Backspace
    let tap_nod = (td.left_strike + td.right_strike) * 0.032 + td.enter_slam * 0.20;
    let head_pitch = 0.11 + tap_nod + groove_b * 0.03;
    let head_roll = td.weight_shift * 0.11 + groove_b * 0.065 + td.backspace_tilt * 0.28;
    let head_yaw = td.weight_shift * 0.11 + groove_a * 0.045 - td.backspace_tilt * 0.14;

    let ear_twitch = if td.backspace_tilt > 0.25 {
        td.backspace_tilt * 0.8
    } else if (time_sec * 1.5).sin() > 0.95 {
        0.55
    } else {
        0.0
    };
    let ear_droop = td.intensity * 0.14 + td.enter_slam * 0.18;

    // Smooth continuous paw-pat trajectory: raises cleanly on first half, pats gently on second half
    let hover_z = paw_z + 0.21 + td.intensity * 0.04;
    let paw_curve = |s: f32| -> (f32, f32) {
        // s in [0, 1] is already a smooth bell/sine strike envelope!
        let reach = s * 0.20;
        let lift = s * 0.22 - (s * s) * 0.14;
        (reach, lift)
    };
    let (l_reach, l_lift) = paw_curve(td.left_strike);
    let (r_reach, r_lift) = paw_curve(td.right_strike);

    let slam_lift = td.enter_slam * 0.24 - td.enter_slam * td.enter_slam * 0.30;
    let slam_reach = td.enter_slam * 0.22;

    let fl_paw = Vec3::new(
        0.40 + focus_lean * 0.55 + l_reach + slam_reach,
        sy * 1.12,
        (hover_z + l_lift + slam_lift).max(paw_z),
    );
    let fr_paw = Vec3::new(
        0.40 + focus_lean * 0.55 + r_reach + slam_reach,
        -sy * 1.12,
        (hover_z + r_lift + slam_lift).max(paw_z),
    );
    let bl_paw = Vec3::new(-0.08, sy * 1.15, paw_z);
    let br_paw = Vec3::new(-0.08, -sy * 1.15, paw_z);

    let fl_root = Vec3::new(chest.x + 0.02, sy, chest.z - 0.05);
    let fr_root = Vec3::new(chest.x + 0.02, -sy, chest.z - 0.05);
    let bl_root = Vec3::new(hips.x - 0.02, sy, hips.z - 0.04);
    let br_root = Vec3::new(hips.x - 0.02, -sy, hips.z - 0.04);

    let legs = [
        solve_leg(fl_root, fl_paw, 1.0),
        solve_leg(fr_root, fr_paw, 1.0),
        solve_leg(bl_root, bl_paw, -0.8),
        solve_leg(br_root, br_paw, -0.8),
    ];

    // Tail uses integrated `td.tail_phase` so speed changes NEVER whip the tail backwards!
    let tail_root = Vec3::new(hips.x - p.hip_r * 0.55, hips.y, hips.z + 0.05);
    let tail = build_tail(
        tail_root,
        p.tail_seg_len,
        species,
        coat,
        if species == PetSpecies::Dog {
            0.70 + td.intensity * 0.28
        } else {
            0.38 + td.intensity * 0.34
        },
        0.35,
        td.tail_phase,
        if species == PetSpecies::Dog {
            0.48 + td.intensity * 0.36
        } else {
            0.22 + td.intensity * 0.26
        },
        if species == PetSpecies::Cat && td.intensity < 0.35 {
            0.32
        } else {
            0.0
        },
    );

    let eyes = if td.enter_slam > 0.35 || (td.intensity > 0.80 && groove_b > 0.35) {
        EyeStyle::Happy
    } else if td.backspace_tilt > 0.35 {
        EyeStyle::Squint
    } else {
        EyeStyle::Normal
    };

    let tongue_out = if species == PetSpecies::Dog {
        (0.28 + td.intensity * 0.58 + td.enter_slam * 0.25).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let typing_spark = if td.spark_alpha > 0.08 && td.spark_side != 0 {
        let pos = match td.spark_side {
            1 => fl_paw.add(Vec3::new(0.18, 0.12, 0.04)),
            2 => fr_paw.add(Vec3::new(0.18, -0.12, 0.04)),
            _ => head.add(Vec3::new(0.05, 0.36, 0.48)),
        };
        Some((pos, td.spark_alpha, td.spark_side == 3))
    } else {
        None
    };

    let typing_pose = Pose {
        hips,
        waist,
        chest,
        neck,
        head,
        head_yaw,
        head_pitch,
        head_roll,
        ear_twitch,
        ear_droop,
        legs,
        tail,
        body_roll: 0.0,
        body_pitch: 0.0,
        body_yaw_offset: td.weight_shift * 0.10,
        roll_ball_amount: 0.0,
        roll_spin_angle: 0.0,
        eyes,
        mouth_open: if td.enter_slam > 0.45 { 0.40 } else { 0.0 },
        tongue_out,
        show_zzz: 0.0,
        show_hearts: 0.0,
        show_stars: 0.0,
        show_speech: 0.0,
        show_loading: 0.0,
        paw_impact: None,
        typing_spark,
        purr_lines: if td.intensity > 0.85 {
            (td.intensity - 0.85) * 3.5
        } else {
            0.0
        },
        show_yarn: false,
        yarn_pos: Vec3::ZERO,
    };

    if td.active >= 0.99 {
        typing_pose
    } else {
        let sit = evaluate_pose(coat, AnimClip::Sit, (time_sec * 0.3).fract());
        lerp_pose(sit, typing_pose, smoothstep(td.active))
    }
}

pub fn lerp_pose(a: Pose, b: Pose, t: f32) -> Pose {
    let t = clamp01(t);
    let mut legs = a.legs;
    for i in 0..4 {
        legs[i] = LegPose {
            root: a.legs[i].root.lerp(b.legs[i].root, t),
            mid: a.legs[i].mid.lerp(b.legs[i].mid, t),
            paw: a.legs[i].paw.lerp(b.legs[i].paw, t),
        };
    }
    let mut tail = a.tail;
    for i in 0..6 {
        tail[i] = a.tail[i].lerp(b.tail[i], t);
    }
    Pose {
        hips: a.hips.lerp(b.hips, t),
        waist: a.waist.lerp(b.waist, t),
        chest: a.chest.lerp(b.chest, t),
        neck: a.neck.lerp(b.neck, t),
        head: a.head.lerp(b.head, t),
        head_yaw: lerp(a.head_yaw, b.head_yaw, t),
        head_pitch: lerp(a.head_pitch, b.head_pitch, t),
        head_roll: lerp(a.head_roll, b.head_roll, t),
        ear_twitch: lerp(a.ear_twitch, b.ear_twitch, t),
        ear_droop: lerp(a.ear_droop, b.ear_droop, t),
        legs,
        tail,
        body_roll: lerp(a.body_roll, b.body_roll, t),
        body_pitch: lerp(a.body_pitch, b.body_pitch, t),
        body_yaw_offset: lerp(a.body_yaw_offset, b.body_yaw_offset, t),
        roll_ball_amount: lerp(a.roll_ball_amount, b.roll_ball_amount, t),
        roll_spin_angle: lerp(a.roll_spin_angle, b.roll_spin_angle, t),
        eyes: if t < 0.5 { a.eyes } else { b.eyes },
        mouth_open: lerp(a.mouth_open, b.mouth_open, t),
        tongue_out: lerp(a.tongue_out, b.tongue_out, t),
        show_zzz: lerp(a.show_zzz, b.show_zzz, t),
        show_hearts: lerp(a.show_hearts, b.show_hearts, t),
        show_stars: lerp(a.show_stars, b.show_stars, t),
        show_speech: lerp(a.show_speech, b.show_speech, t),
        show_loading: lerp(a.show_loading, b.show_loading, t),
        paw_impact: if t < 0.5 { a.paw_impact } else { b.paw_impact },
        typing_spark: if t < 0.5 { a.typing_spark } else { b.typing_spark },
        purr_lines: lerp(a.purr_lines, b.purr_lines, t),
        show_yarn: a.show_yarn || b.show_yarn,
        yarn_pos: a.yarn_pos.lerp(b.yarn_pos, t),
    }
}
