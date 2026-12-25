use std::ffi::CString;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use tiny_skia::{Color, Pixmap};

use crate::anim::{AnimClip, SleepVariant};
use crate::brain::{KeyEvent, MouseEvent, PetBrain, SoundCue};
use crate::config::{autostart, AppConfig, SizePreset, SleepMode};
use crate::cursor_theme::render_tray_icon_pixmap;
use crate::pet::PetCoat;
use crate::render::{render_pet, RenderOptions};
use crate::sound;

// Command IDs mirrored with macos/mac_bridge.m
const CMD_TOGGLE_SPECIES: i32 = 1001;
const CMD_COAT_ORANGE_CAT: i32 = 1010;
const CMD_COAT_TABBY_CAT: i32 = 1011;
const CMD_COAT_HUSKY_DOG: i32 = 1012;
const CMD_COAT_CORGI_DOG: i32 = 1013;
const CMD_COAT_LAOWU_CAT: i32 = 1014;

const CMD_SIZE_SMALL: i32 = 1030;
const CMD_SIZE_MEDIUM: i32 = 1031;
const CMD_SIZE_LARGE: i32 = 1032;
const CMD_SIZE_XLARGE: i32 = 1033;

const CMD_SLEEP_AUTO: i32 = 1050;
const CMD_SLEEP_DONUT: i32 = 1051;
const CMD_SLEEP_SUPERMAN: i32 = 1052;
const CMD_SLEEP_DREAM: i32 = 1053;

const CMD_SPEAK_NOW: i32 = 1040;
const CMD_HUNT_NOW: i32 = 1047;
const CMD_TOGGLE_SOUND: i32 = 1041;
const CMD_TOGGLE_TYPING: i32 = 1046;
const CMD_TOGGLE_BONES: i32 = 1043;
const CMD_TOGGLE_PAUSE: i32 = 1044;
const CMD_TOGGLE_AUTOSTART: i32 = 1045;
const CMD_OPEN_ACCESSIBILITY: i32 = 1060;
const CMD_EXIT: i32 = 1099;

#[repr(C)]
struct MacMenuState {
    coat_idx: i32,
    size_idx: i32,
    sleep_idx: i32,
    sound_enabled: i32,
    typing_react: i32,
    show_bones: i32,
    paused: i32,
    autostart: i32,
    unlocked_laowu: i32,
}

#[repr(C)]
#[derive(Default)]
struct MacGlyphMetrics {
    w: i32,
    h: i32,
    origin_x: i32,
    origin_y: i32,
    advance_x: i32,
}

extern "C" {
    fn mac_get_backing_scale() -> f32;
    fn mac_get_cursor_pos(out_x: *mut f32, out_y: *mut f32);
    fn mac_init_app(logical_size: i32);
    fn mac_run_loop();
    fn mac_quit_app();
    fn mac_set_overlay_visible(visible: i32);
    fn mac_open_accessibility_settings();
    fn mac_update_overlay(
        rgba: *const u8,
        px_w: i32,
        px_h: i32,
        win_x: f32,
        win_y: f32,
        logical_w: f32,
        logical_h: f32,
        backing_scale: f32,
    );
    fn mac_update_tray_icon(rgba: *const u8, px_w: i32, px_h: i32, tooltip_utf8: *const i8);
    fn mac_rebuild_menu(st: *const MacMenuState);
    fn mac_play_wav_bytes(bytes: *const u8, len: usize);
    fn mac_rasterize_glyph(
        codepoint: u32,
        px_height: i32,
        out_metrics: *mut MacGlyphMetrics,
        out_buf: *mut u8,
        buf_cap: i32,
    ) -> i32;
}

pub fn play_wav_bytes(wav: &[u8]) {
    unsafe {
        mac_play_wav_bytes(wav.as_ptr(), wav.len());
    }
}

pub fn rasterize_unicode_glyph(
    ch: char,
    px_height: i32,
) -> Option<(usize, usize, i32, i32, i32, Vec<u8>)> {
    let cap = ((px_height + 16) * (px_height + 16)).max(256) as usize;
    let mut buf = vec![0u8; cap];
    let mut gm = MacGlyphMetrics::default();
    let ok = unsafe {
        mac_rasterize_glyph(
            ch as u32,
            px_height,
            &mut gm,
            buf.as_mut_ptr(),
            cap as i32,
        )
    };
    if ok == 0 {
        return None;
    }
    let w = gm.w.max(0) as usize;
    let h = gm.h.max(0) as usize;
    buf.truncate(w * h);
    Some((w, h, gm.origin_x, gm.origin_y, gm.advance_x, buf))
}

struct MacState {
    config: AppConfig,
    brain: PetBrain,
    pixmap: Pixmap,
    logical_size: f32,
    backing_scale: f32,
    last_tick: Instant,
    frame_counter: u32,
}

static MAC_STATE: OnceLock<Mutex<MacState>> = OnceLock::new();
static MOUSE_QUEUE: OnceLock<Mutex<Vec<MouseEvent>>> = OnceLock::new();
static KEY_QUEUE: OnceLock<Mutex<Vec<KeyEvent>>> = OnceLock::new();

fn mouse_queue() -> &'static Mutex<Vec<MouseEvent>> {
    MOUSE_QUEUE.get_or_init(|| Mutex::new(Vec::with_capacity(32)))
}

fn key_queue() -> &'static Mutex<Vec<KeyEvent>> {
    KEY_QUEUE.get_or_init(|| Mutex::new(Vec::with_capacity(32)))
}

impl MacState {
    fn sync_tray_and_menu(&self) {
        if let Some(pm) = render_tray_icon_pixmap(self.config.coat, 44) {
            let tip = format!("Pet Cursor v2 - {} (⌃⌥P 切换猫狗)", self.config.coat.cn_name());
            let c_tip = CString::new(tip).unwrap_or_else(|_| CString::new("Pet Cursor").unwrap());
            unsafe {
                mac_update_tray_icon(
                    pm.data().as_ptr(),
                    pm.width() as i32,
                    pm.height() as i32,
                    c_tip.as_ptr(),
                );
            }
        }
        let st = MacMenuState {
            coat_idx: match self.config.coat {
                PetCoat::OrangeCat => 0,
                PetCoat::TabbyCat => 1,
                PetCoat::HuskyDog => 2,
                PetCoat::CorgiDog => 3,
                PetCoat::LaoWuCat => 4,
            },
            size_idx: match self.config.size {
                SizePreset::Small => 0,
                SizePreset::Medium => 1,
                SizePreset::Large => 2,
                SizePreset::ExtraLarge => 3,
            },
            sleep_idx: match self.config.sleep_mode {
                SleepMode::Auto => 0,
                SleepMode::Donut => 1,
                SleepMode::SupermanSploot => 2,
                SleepMode::DreamTwitch => 3,
            },
            sound_enabled: if self.config.sound_enabled { 1 } else { 0 },
            typing_react: if self.config.typing_react { 1 } else { 0 },
            show_bones: if self.config.show_bones { 1 } else { 0 },
            paused: if self.config.paused { 1 } else { 0 },
            autostart: if autostart::is_enabled() { 1 } else { 0 },
            unlocked_laowu: if self.config.unlocked_laowu { 1 } else { 0 },
        };
        unsafe {
            mac_rebuild_menu(&st);
        }
    }

    fn play_cue(&self, cue: SoundCue) {
        match cue {
            SoundCue::Speak => sound::play_speak(self.config.coat, self.config.sound_enabled),
            SoundCue::Happy => sound::play_happy(self.config.sound_enabled),
        }
    }

    fn switch_coat(&mut self, coat: PetCoat) {
        self.config.set_coat(coat);
        self.config.save();
        self.sync_tray_and_menu();
        self.brain.trigger_oneshot(AnimClip::Speak);
        self.play_cue(SoundCue::Speak);
    }

    fn handle_command(&mut self, cmd: i32) {
        match cmd {
            CMD_TOGGLE_SPECIES => {
                let next = self.config.toggle_species();
                self.switch_coat(next);
            }
            CMD_COAT_ORANGE_CAT => self.switch_coat(PetCoat::OrangeCat),
            CMD_COAT_TABBY_CAT => self.switch_coat(PetCoat::TabbyCat),
            CMD_COAT_HUSKY_DOG => self.switch_coat(PetCoat::HuskyDog),
            CMD_COAT_CORGI_DOG => self.switch_coat(PetCoat::CorgiDog),
            CMD_COAT_LAOWU_CAT => self.switch_coat(PetCoat::LaoWuCat),
            CMD_SIZE_SMALL => {
                self.config.size = SizePreset::Small;
                self.config.save();
                self.sync_tray_and_menu();
            }
            CMD_SIZE_MEDIUM => {
                self.config.size = SizePreset::Medium;
                self.config.save();
                self.sync_tray_and_menu();
            }
            CMD_SIZE_LARGE => {
                self.config.size = SizePreset::Large;
                self.config.save();
                self.sync_tray_and_menu();
            }
            CMD_SIZE_XLARGE => {
                self.config.size = SizePreset::ExtraLarge;
                self.config.save();
                self.sync_tray_and_menu();
            }
            CMD_SLEEP_AUTO => {
                self.config.sleep_mode = SleepMode::Auto;
                self.brain.forced_sleep_variant = None;
                self.config.save();
                self.sync_tray_and_menu();
            }
            CMD_SLEEP_DONUT => {
                self.config.sleep_mode = SleepMode::Donut;
                self.brain.forced_sleep_variant = Some(SleepVariant::Donut);
                self.config.save();
                self.brain.enter_nap_now(SleepVariant::Donut);
                self.sync_tray_and_menu();
            }
            CMD_SLEEP_SUPERMAN => {
                self.config.sleep_mode = SleepMode::SupermanSploot;
                self.brain.forced_sleep_variant = Some(SleepVariant::SupermanSploot);
                self.config.save();
                self.brain.enter_nap_now(SleepVariant::SupermanSploot);
                self.sync_tray_and_menu();
            }
            CMD_SLEEP_DREAM => {
                self.config.sleep_mode = SleepMode::DreamTwitch;
                self.brain.forced_sleep_variant = Some(SleepVariant::DreamTwitch);
                self.config.save();
                self.brain.enter_nap_now(SleepVariant::DreamTwitch);
                self.sync_tray_and_menu();
            }
            CMD_SPEAK_NOW => {
                self.brain.trigger_oneshot(AnimClip::Speak);
                self.play_cue(SoundCue::Speak);
            }
            CMD_HUNT_NOW => {
                self.brain.target_yaw = -std::f32::consts::PI * 0.22;
                self.brain.trigger_oneshot(AnimClip::BothPaws);
            }
            CMD_TOGGLE_SOUND => {
                self.config.sound_enabled = !self.config.sound_enabled;
                self.config.save();
                self.sync_tray_and_menu();
                if self.config.sound_enabled {
                    self.brain.trigger_oneshot(AnimClip::Speak);
                    self.play_cue(SoundCue::Speak);
                }
            }
            CMD_TOGGLE_TYPING => {
                self.config.typing_react = !self.config.typing_react;
                self.config.save();
                self.sync_tray_and_menu();
            }
            CMD_TOGGLE_BONES => {
                self.config.show_bones = !self.config.show_bones;
                self.config.save();
                self.sync_tray_and_menu();
            }
            CMD_TOGGLE_PAUSE => {
                self.config.paused = !self.config.paused;
                unsafe {
                    mac_set_overlay_visible(if self.config.paused { 0 } else { 1 });
                }
                self.sync_tray_and_menu();
            }
            CMD_TOGGLE_AUTOSTART => {
                let next = !autostart::is_enabled();
                autostart::set_enabled(next);
                self.sync_tray_and_menu();
            }
            CMD_OPEN_ACCESSIBILITY => unsafe {
                mac_open_accessibility_settings();
            },
            CMD_EXIT => unsafe {
                mac_quit_app();
            },
            _ => {}
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32().clamp(0.004, 0.08);
        self.last_tick = now;
        self.frame_counter = self.frame_counter.wrapping_add(1);

        if self.config.paused {
            return;
        }

        let mut events = Vec::new();
        if let Ok(mut q) = mouse_queue().lock() {
            std::mem::swap(&mut *q, &mut events);
        }
        let mut keys = Vec::new();
        if let Ok(mut kq) = key_queue().lock() {
            std::mem::swap(&mut *kq, &mut keys);
        }

        for ev in events {
            if let Some(cue) = self.brain.handle_event(ev) {
                self.play_cue(cue);
            }
        }
        if self.config.typing_react {
            for kev in keys {
                self.brain.handle_key(kev);
            }
        }

        let mut cx = 0.0f32;
        let mut cy = 0.0f32;
        unsafe {
            mac_get_cursor_pos(&mut cx, &mut cy);
        }
        let (ox, oy) = self.config.size.offset();
        if let Some(cue) = self.brain.update(dt, cx, cy, ox, oy, false) {
            self.play_cue(cue);
        }

        if self.brain.is_low_activity() && self.frame_counter % 3 != 0 {
            return;
        }

        self.pixmap.fill(Color::TRANSPARENT);
        let pose = self.brain.current_pose(self.config.coat);
        let pw = self.pixmap.width() as f32;
        let ph = self.pixmap.height() as f32;
        let origin_x_px = pw * 0.5;
        let origin_y_px = ph * 0.77;
        let pet_scale = self.config.size.scale() * self.backing_scale;

        render_pet(
            &mut self.pixmap,
            self.config.coat,
            &pose,
            self.brain.yaw,
            origin_x_px,
            origin_y_px,
            RenderOptions {
                scale: pet_scale,
                outline_px: (pet_scale * 0.072).clamp(2.6, 8.0),
                show_bones: self.config.show_bones,
                time_sec: self.brain.total_time,
            },
        );

        let win_x = self.brain.pos_x - (self.logical_size * 0.5);
        let win_y = self.brain.pos_y - (self.logical_size * 0.77);
        unsafe {
            mac_update_overlay(
                self.pixmap.data().as_ptr(),
                self.pixmap.width() as i32,
                self.pixmap.height() as i32,
                win_x,
                win_y,
                self.logical_size,
                self.logical_size,
                self.backing_scale,
            );
        }
    }
}

#[no_mangle]
pub extern "C" fn pet_cursor_on_tick() {
    if let Some(lock) = MAC_STATE.get() {
        if let Ok(mut st) = lock.try_lock() {
            st.tick();
        }
    }
}

#[no_mangle]
pub extern "C" fn pet_cursor_on_command(cmd_id: i32) {
    if let Some(lock) = MAC_STATE.get() {
        if let Ok(mut st) = lock.lock() {
            st.handle_command(cmd_id);
        }
    }
}

#[no_mangle]
pub extern "C" fn pet_cursor_on_mouse(kind: i32, delta: i32) {
    let ev = match kind {
        1 => MouseEvent::LeftDown,
        2 => MouseEvent::RightDown,
        3 => MouseEvent::MiddleDown,
        4 => MouseEvent::Wheel(delta),
        _ => return,
    };
    if let Ok(mut q) = mouse_queue().try_lock() {
        if q.len() < 64 {
            q.push(ev);
        }
    }
}

#[no_mangle]
pub extern "C" fn pet_cursor_on_key(kind: i32) {
    let ev = match kind {
        0 => KeyEvent::LeftHand,
        1 => KeyEvent::RightHand,
        2 => KeyEvent::Space,
        3 => KeyEvent::Enter,
        4 => KeyEvent::Backspace,
        _ => return,
    };
    if let Ok(mut q) = key_queue().try_lock() {
        if q.len() < 32 {
            q.push(ev);
        }
    }
}

pub fn run_desktop_app() -> Result<(), String> {
    let logical_size = 360.0_f32;
    unsafe {
        mac_init_app(logical_size as i32);
    }

    let backing_scale = unsafe { mac_get_backing_scale() }.clamp(1.0, 3.0);
    let px_size = (logical_size * backing_scale).round() as u32;
    let pixmap = Pixmap::new(px_size, px_size).ok_or("Failed to allocate macOS Retina pixmap")?;

    let mut cx = 400.0_f32;
    let mut cy = 400.0_f32;
    unsafe {
        mac_get_cursor_pos(&mut cx, &mut cy);
    }

    let config = AppConfig::load();
    let (ox, oy) = config.size.offset();
    let mut brain = PetBrain::new(cx + ox, cy + oy);
    brain.forced_sleep_variant = config.sleep_mode.forced_variant();

    let state = MacState {
        config,
        brain,
        pixmap,
        logical_size,
        backing_scale,
        last_tick: Instant::now(),
        frame_counter: 0,
    };
    state.sync_tray_and_menu();
    let _ = MAC_STATE.set(Mutex::new(state));

    unsafe {
        mac_run_loop();
    }
    Ok(())
}
