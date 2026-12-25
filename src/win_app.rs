use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
    MonitorFromWindow, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallNextHookEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetClassNameW, GetCursorInfo, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetWindowRect, IsWindowVisible, KillTimer, LoadCursorW,
    PostQuitMessage, RegisterClassExW, SetForegroundWindow, SetTimer, SetWindowPos,
    SetWindowsHookExW, ShowWindow, TrackPopupMenuEx, TranslateMessage, UnhookWindowsHookEx,
    UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, CURSORINFO, CURSOR_SHOWING, HCURSOR, HHOOK,
    HICON, HMENU, HWND_TOPMOST, IDC_APPSTARTING, IDC_WAIT, MF_CHECKED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, ULW_ALPHA, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_COMMAND,
    WM_DESTROY, WM_ENDSESSION, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_MBUTTONDOWN, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_TIMER,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::anim::{AnimClip, SleepVariant};
use crate::brain::{KeyEvent, MouseEvent, PetBrain, SoundCue};
use crate::config::{autostart, AppConfig, CursorStyle, SizePreset, SleepMode};
use crate::cursor_theme::{apply_cursor_style, create_tray_icon, restore_windows_cursors, CursorGuard};
use crate::pet::PetCoat;
use crate::render::{render_pet, RenderOptions};
use crate::sound;

const WM_TRAYICON: u32 = WM_APP + 1;
const TIMER_TICK_ID: usize = 1;
const HOTKEY_TOGGLE_SPECIES: i32 = 1;

// Tray menu command IDs
const CMD_TOGGLE_SPECIES: u32 = 1001;
const CMD_COAT_ORANGE_CAT: u32 = 1010;
const CMD_COAT_TABBY_CAT: u32 = 1011;
const CMD_COAT_HUSKY_DOG: u32 = 1012;
const CMD_COAT_CORGI_DOG: u32 = 1013;
const CMD_COAT_LAOWU_CAT: u32 = 1014;

const CMD_CURSOR_MAC: u32 = 1020;
const CMD_CURSOR_IPAD: u32 = 1021;
const CMD_CURSOR_WIN: u32 = 1022;

const CMD_SIZE_SMALL: u32 = 1030;
const CMD_SIZE_MEDIUM: u32 = 1031;
const CMD_SIZE_LARGE: u32 = 1032;
const CMD_SIZE_XLARGE: u32 = 1033;

const CMD_SLEEP_AUTO: u32 = 1050;
const CMD_SLEEP_DONUT: u32 = 1051;
const CMD_SLEEP_SUPERMAN: u32 = 1052;
const CMD_SLEEP_DREAM: u32 = 1053;

const CMD_SPEAK_NOW: u32 = 1040;
const CMD_HUNT_NOW: u32 = 1047;
const CMD_TOGGLE_SOUND: u32 = 1041;
const CMD_TOGGLE_TYPING: u32 = 1046;
const CMD_TOGGLE_FULLSCREEN: u32 = 1042;
const CMD_TOGGLE_BONES: u32 = 1043;
const CMD_TOGGLE_PAUSE: u32 = 1044;
const CMD_TOGGLE_AUTOSTART: u32 = 1045;
const CMD_EXIT: u32 = 1099;

static EVENT_QUEUE: OnceLock<Mutex<Vec<MouseEvent>>> = OnceLock::new();
static KEY_QUEUE: OnceLock<Mutex<Vec<KeyEvent>>> = OnceLock::new();
static APP_STATE: OnceLock<Mutex<AppState>> = OnceLock::new();

fn event_queue() -> &'static Mutex<Vec<MouseEvent>> {
    EVENT_QUEUE.get_or_init(|| Mutex::new(Vec::with_capacity(32)))
}

fn key_queue() -> &'static Mutex<Vec<KeyEvent>> {
    KEY_QUEUE.get_or_init(|| Mutex::new(Vec::with_capacity(32)))
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// Lightweight WH_MOUSE_LL callback — never blocks, never renders, only enqueues tiny Copy events.
unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let ev = match wparam as u32 {
            WM_LBUTTONDOWN => Some(MouseEvent::LeftDown),
            WM_RBUTTONDOWN => Some(MouseEvent::RightDown),
            WM_MBUTTONDOWN => Some(MouseEvent::MiddleDown),
            WM_MOUSEWHEEL => {
                // MSLLHOOKSTRUCT.mouseData is at offset 8 bytes (after POINT pt {i32, i32})
                let mouse_data = *((lparam as *const u8).add(8) as *const u32);
                let delta = ((mouse_data >> 16) as i16) as i32;
                Some(MouseEvent::Wheel(delta))
            }
            _ => None,
        };
        if let Some(ev) = ev {
            if let Ok(mut q) = event_queue().try_lock() {
                if q.len() < 64 {
                    q.push(ev);
                }
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

/// Privacy-safe WH_KEYBOARD_LL hook: NEVER logs or inspects typed text, only classifies
/// coarse hand side / Space / Enter / Backspace for reactive non-stiff paw animations.
unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && (wparam as u32 == WM_KEYDOWN || wparam as u32 == WM_SYSKEYDOWN) {
        // KBDLLHOOKSTRUCT.vkCode is the first u32 field
        let vk = *(lparam as *const u32);
        // Ignore pure modifier keys (Shift/Ctrl/Alt/Win) so shortcuts don't trigger false typing
        let is_modifier = matches!(vk, 0x10..=0x12 | 0x5B..=0x5C | 0xA0..=0xA5);
        if !is_modifier {
            let ev = match vk {
                0x0D => KeyEvent::Enter,
                0x20 => KeyEvent::Space,
                0x08 | 0x2E => KeyEvent::Backspace,
                // Left-hand side of standard QWERTY keyboard
                0x31..=0x35
                | 0x51 | 0x57 | 0x45 | 0x52 | 0x54
                | 0x41 | 0x53 | 0x44 | 0x46 | 0x47
                | 0x5A | 0x58 | 0x43 | 0x56 | 0x42
                | 0x09 | 0x14 => KeyEvent::LeftHand,
                _ => KeyEvent::RightHand,
            };
            if let Ok(mut q) = key_queue().try_lock() {
                if q.len() < 32 {
                    q.push(ev);
                }
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

struct LayeredSurface {
    width: i32,
    height: i32,
    mem_dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    pixmap: Pixmap,
}

unsafe impl Send for LayeredSurface {}

impl LayeredSurface {
    fn new(width: i32, height: i32) -> Option<Self> {
        unsafe {
            let screen_dc = GetDC(std::ptr::null_mut());
            let mem_dc = CreateCompatibleDC(screen_dc);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = width;
            bmi.bmiHeader.biHeight = -height; // top-down premultiplied BGRA
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;

            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                screen_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            ReleaseDC(std::ptr::null_mut(), screen_dc);

            if mem_dc.is_null() || bitmap.is_null() || bits.is_null() {
                if !bitmap.is_null() {
                    DeleteObject(bitmap as _);
                }
                if !mem_dc.is_null() {
                    DeleteDC(mem_dc);
                }
                return None;
            }
            SelectObject(mem_dc, bitmap as _);
            let pixmap = Pixmap::new(width as u32, height as u32)?;
            Some(Self {
                width,
                height,
                mem_dc,
                bitmap,
                bits: bits as *mut u8,
                pixmap,
            })
        }
    }

    fn present(&mut self, hwnd: HWND, win_x: i32, win_y: i32) {
        let src = self.pixmap.data();
        unsafe {
            let dst = std::slice::from_raw_parts_mut(self.bits, src.len());
            // Premultiplied RGBA -> premultiplied BGRA for UpdateLayeredWindow(AC_SRC_ALPHA)
            for i in (0..src.len()).step_by(4) {
                dst[i] = src[i + 2];
                dst[i + 1] = src[i + 1];
                dst[i + 2] = src[i];
                dst[i + 3] = src[i + 3];
            }

            let dst_pt = POINT { x: win_x, y: win_y };
            let src_pt = POINT { x: 0, y: 0 };
            let size = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let screen_dc = GetDC(std::ptr::null_mut());
            UpdateLayeredWindow(
                hwnd,
                screen_dc,
                &dst_pt,
                &size,
                self.mem_dc,
                &src_pt,
                0,
                &blend,
                ULW_ALPHA,
            );
            ReleaseDC(std::ptr::null_mut(), screen_dc);
        }
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap as _);
            }
            if !self.mem_dc.is_null() {
                DeleteDC(self.mem_dc);
            }
        }
    }
}

struct AppState {
    config: AppConfig,
    brain: PetBrain,
    surface: LayeredSurface,
    dpi_scale: f32,
    tray_icon: Option<HICON>,
    last_tick: Instant,
    frame_counter: u32,
    hidden_by_fullscreen: bool,
    hcur_wait: HCURSOR,
    hcur_appstart: HCURSOR,
}

unsafe impl Send for AppState {}

impl AppState {
    fn is_system_busy(&self) -> bool {
        unsafe {
            let mut ci: CURSORINFO = std::mem::zeroed();
            ci.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
            if GetCursorInfo(&mut ci) != 0 && (ci.flags & CURSOR_SHOWING) != 0 {
                return ci.hCursor == self.hcur_wait || ci.hCursor == self.hcur_appstart;
            }
        }
        false
    }

    fn is_foreground_fullscreen(own_hwnd: HWND) -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() || fg == own_hwnd || IsWindowVisible(fg) == 0 {
                return false;
            }
            // Ignore Windows desktop Shell windows (Progman / WorkerW / Shell_TrayWnd)
            let mut cls = [0u16; 64];
            let len = GetClassNameW(fg, cls.as_mut_ptr(), cls.len() as i32);
            if len > 0 {
                let name = String::from_utf16_lossy(&cls[..len as usize]);
                if matches!(
                    name.as_str(),
                    "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
                ) {
                    return false;
                }
            }
            let mut wr: RECT = std::mem::zeroed();
            if GetWindowRect(fg, &mut wr) == 0 {
                return false;
            }
            let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            if mon.is_null() {
                return false;
            }
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut mi) == 0 {
                return false;
            }
            let mr = mi.rcMonitor;
            wr.left <= mr.left && wr.top <= mr.top && wr.right >= mr.right && wr.bottom >= mr.bottom
        }
    }

    fn refresh_tray_icon(&mut self, hwnd: HWND, add: bool) {
        if let Some(old) = self.tray_icon.take() {
            unsafe {
                DestroyIcon(old);
            }
        }
        let icon = create_tray_icon(self.config.coat);
        self.tray_icon = icon;

        unsafe {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = 1;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAYICON;
            nid.hIcon = icon.unwrap_or(std::ptr::null_mut());

            let tip = format!(
                "Pet Cursor v2 - {} (Ctrl+Alt+P 切换猫狗)",
                self.config.coat.cn_name()
            );
            let tip_w = wide(&tip);
            let copy_len = tip_w.len().min(nid.szTip.len());
            nid.szTip[..copy_len].copy_from_slice(&tip_w[..copy_len]);
            if copy_len == nid.szTip.len() {
                nid.szTip[nid.szTip.len() - 1] = 0;
            }
            Shell_NotifyIconW(if add { NIM_ADD } else { NIM_MODIFY }, &nid);
        }
    }

    fn tick(&mut self, hwnd: HWND) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32().clamp(0.004, 0.08);
        self.last_tick = now;
        self.frame_counter = self.frame_counter.wrapping_add(1);

        // Drain queued mouse & keyboard hook events
        let mut events = Vec::new();
        if let Ok(mut q) = event_queue().lock() {
            std::mem::swap(&mut *q, &mut events);
        }
        let mut keys = Vec::new();
        if let Ok(mut kq) = key_queue().lock() {
            std::mem::swap(&mut *kq, &mut keys);
        }

        // Check fullscreen hide every ~20 frames (~330ms)
        if self.frame_counter % 20 == 0 {
            let should_hide =
                self.config.hide_fullscreen && Self::is_foreground_fullscreen(hwnd);
            if should_hide != self.hidden_by_fullscreen {
                self.hidden_by_fullscreen = should_hide;
                unsafe {
                    ShowWindow(
                        hwnd,
                        if should_hide || self.config.paused {
                            SW_HIDE
                        } else {
                            SW_SHOWNOACTIVATE
                        },
                    );
                }
            }
        }

        if self.config.paused || self.hidden_by_fullscreen {
            return;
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

        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut pt);
        }
        let (ox, oy) = self.config.size.offset();
        let busy = self.is_system_busy();
        if let Some(cue) = self.brain.update(
            dt,
            pt.x as f32,
            pt.y as f32,
            ox * self.dpi_scale,
            oy * self.dpi_scale,
            busy,
        ) {
            self.play_cue(cue);
        }

        // Save CPU when sleeping/idle quietly: render every 3rd tick (~20fps instead of 60fps)
        if self.brain.is_low_activity() && self.frame_counter % 3 != 0 {
            return;
        }

        // Render pet onto compact layered surface
        self.surface.pixmap.fill(tiny_skia::Color::TRANSPARENT);
        let pose = self.brain.current_pose(self.config.coat);
        let origin_x = self.surface.width as f32 * 0.5;
        let origin_y = self.surface.height as f32 * 0.77;
        let pet_scale = self.config.size.scale() * self.dpi_scale;

        render_pet(
            &mut self.surface.pixmap,
            self.config.coat,
            &pose,
            self.brain.yaw,
            origin_x,
            origin_y,
            RenderOptions {
                scale: pet_scale,
                outline_px: (pet_scale * 0.072).clamp(2.6, 6.0),
                show_bones: self.config.show_bones,
                time_sec: self.brain.total_time,
            },
        );

        let win_x = (self.brain.pos_x - origin_x).round() as i32;
        let win_y = (self.brain.pos_y - origin_y).round() as i32;
        self.surface.present(hwnd, win_x, win_y);

        // Gently keep topmost z-order every ~60 frames without stealing focus
        if self.frame_counter % 60 == 0 {
            unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    fn play_cue(&self, cue: SoundCue) {
        match cue {
            SoundCue::Speak => sound::play_speak(self.config.coat, self.config.sound_enabled),
            SoundCue::Happy => sound::play_happy(self.config.sound_enabled),
        }
    }

    fn switch_coat(&mut self, hwnd: HWND, coat: PetCoat) {
        self.config.set_coat(coat);
        self.config.save();
        self.refresh_tray_icon(hwnd, false);
        self.brain.trigger_oneshot(AnimClip::Speak);
        self.play_cue(SoundCue::Speak);
    }

    fn handle_command(&mut self, hwnd: HWND, cmd: u32) {
        match cmd {
            CMD_TOGGLE_SPECIES => {
                let next = self.config.toggle_species();
                self.switch_coat(hwnd, next);
            }
            CMD_COAT_ORANGE_CAT => self.switch_coat(hwnd, PetCoat::OrangeCat),
            CMD_COAT_TABBY_CAT => self.switch_coat(hwnd, PetCoat::TabbyCat),
            CMD_COAT_HUSKY_DOG => self.switch_coat(hwnd, PetCoat::HuskyDog),
            CMD_COAT_CORGI_DOG => self.switch_coat(hwnd, PetCoat::CorgiDog),
            CMD_COAT_LAOWU_CAT => self.switch_coat(hwnd, PetCoat::LaoWuCat),
            CMD_CURSOR_MAC => {
                self.config.cursor_style = CursorStyle::MacArrow;
                self.config.save();
                apply_cursor_style(self.config.cursor_style, self.dpi_scale);
            }
            CMD_CURSOR_IPAD => {
                self.config.cursor_style = CursorStyle::IPadDot;
                self.config.save();
                apply_cursor_style(self.config.cursor_style, self.dpi_scale);
            }
            CMD_CURSOR_WIN => {
                self.config.cursor_style = CursorStyle::WindowsDefault;
                self.config.save();
                apply_cursor_style(self.config.cursor_style, self.dpi_scale);
            }
            CMD_SIZE_SMALL => {
                self.config.size = SizePreset::Small;
                self.config.save();
            }
            CMD_SIZE_MEDIUM => {
                self.config.size = SizePreset::Medium;
                self.config.save();
            }
            CMD_SIZE_LARGE => {
                self.config.size = SizePreset::Large;
                self.config.save();
            }
            CMD_SIZE_XLARGE => {
                self.config.size = SizePreset::ExtraLarge;
                self.config.save();
            }
            CMD_SLEEP_AUTO => {
                self.config.sleep_mode = SleepMode::Auto;
                self.brain.forced_sleep_variant = None;
                self.config.save();
            }
            CMD_SLEEP_DONUT => {
                self.config.sleep_mode = SleepMode::Donut;
                self.brain.forced_sleep_variant = Some(SleepVariant::Donut);
                self.config.save();
                self.brain.enter_nap_now(SleepVariant::Donut);
            }
            CMD_SLEEP_SUPERMAN => {
                self.config.sleep_mode = SleepMode::SupermanSploot;
                self.brain.forced_sleep_variant = Some(SleepVariant::SupermanSploot);
                self.config.save();
                self.brain.enter_nap_now(SleepVariant::SupermanSploot);
            }
            CMD_SLEEP_DREAM => {
                self.config.sleep_mode = SleepMode::DreamTwitch;
                self.brain.forced_sleep_variant = Some(SleepVariant::DreamTwitch);
                self.config.save();
                self.brain.enter_nap_now(SleepVariant::DreamTwitch);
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
                if self.config.sound_enabled {
                    self.brain.trigger_oneshot(AnimClip::Speak);
                    self.play_cue(SoundCue::Speak);
                }
            }
            CMD_TOGGLE_TYPING => {
                self.config.typing_react = !self.config.typing_react;
                self.config.save();
            }
            CMD_TOGGLE_FULLSCREEN => {
                self.config.hide_fullscreen = !self.config.hide_fullscreen;
                self.config.save();
                if !self.config.hide_fullscreen && !self.config.paused {
                    self.hidden_by_fullscreen = false;
                    unsafe {
                        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    }
                }
            }
            CMD_TOGGLE_BONES => {
                self.config.show_bones = !self.config.show_bones;
                self.config.save();
            }
            CMD_TOGGLE_PAUSE => {
                self.config.paused = !self.config.paused;
                unsafe {
                    ShowWindow(
                        hwnd,
                        if self.config.paused {
                            SW_HIDE
                        } else {
                            SW_SHOWNOACTIVATE
                        },
                    );
                }
            }
            CMD_TOGGLE_AUTOSTART => {
                let next = !autostart::is_enabled();
                autostart::set_enabled(next);
            }
            CMD_EXIT => unsafe {
                DestroyWindow(hwnd);
            },
            _ => {}
        }
    }
}

fn append_item(menu: HMENU, id: u32, text: &str, checked: bool) {
    let w = wide(text);
    let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
    unsafe {
        AppendMenuW(menu, flags, id as usize, w.as_ptr());
    }
}

fn show_tray_menu(hwnd: HWND, cfg: &AppConfig) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        append_item(menu, CMD_TOGGLE_SPECIES, "切换 猫 / 狗  (Ctrl+Alt+P)", false);
        append_item(menu, CMD_SPEAK_NOW, "打个招呼 (喵 / 汪)", false);
        append_item(menu, CMD_HUNT_NOW, "演示捕猎动作 (中键亦可触发)", false);
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());

        // Coat submenu (v2 Themes + Hidden Lao Wu Cat Easter Egg)
        let sub_coat = CreatePopupMenu();
        append_item(sub_coat, CMD_COAT_ORANGE_CAT, "橘猫 (Orange Cat)", cfg.coat == PetCoat::OrangeCat);
        append_item(sub_coat, CMD_COAT_TABBY_CAT, "狸花猫 (Li Hua Cat)", cfg.coat == PetCoat::TabbyCat);
        AppendMenuW(sub_coat, MF_SEPARATOR, 0, std::ptr::null());
        append_item(sub_coat, CMD_COAT_HUSKY_DOG, "哈士奇 (Husky)", cfg.coat == PetCoat::HuskyDog);
        append_item(sub_coat, CMD_COAT_CORGI_DOG, "柯基 (Corgi)", cfg.coat == PetCoat::CorgiDog);
        AppendMenuW(sub_coat, MF_SEPARATOR, 0, std::ptr::null());
        if cfg.unlocked_laowu || cfg.coat == PetCoat::LaoWuCat {
            append_item(sub_coat, CMD_COAT_LAOWU_CAT, "★ 彩蛋：老吴猫 (已解锁)", cfg.coat == PetCoat::LaoWuCat);
        } else {
            let locked = wide("? 隐藏彩蛋 (切换猫狗概率触发)");
            AppendMenuW(sub_coat, MF_STRING | 0x00000001 /* MF_GRAYED */, 0, locked.as_ptr());
        }
        let t_coat = wide("宠物外观 (v2 主题)");
        AppendMenuW(menu, MF_POPUP, sub_coat as usize, t_coat.as_ptr());

        // Cursor style submenu
        let sub_cur = CreatePopupMenu();
        append_item(
            sub_cur,
            CMD_CURSOR_MAC,
            "macOS 黑底白边箭头 (推荐)",
            cfg.cursor_style == CursorStyle::MacArrow,
        );
        append_item(
            sub_cur,
            CMD_CURSOR_IPAD,
            "iPadOS 极简半透明圆点",
            cfg.cursor_style == CursorStyle::IPadDot,
        );
        append_item(
            sub_cur,
            CMD_CURSOR_WIN,
            "Windows 原生指针",
            cfg.cursor_style == CursorStyle::WindowsDefault,
        );
        let t_cur = wide("指针风格");
        AppendMenuW(menu, MF_POPUP, sub_cur as usize, t_cur.as_ptr());

        // Size submenu
        let sub_sz = CreatePopupMenu();
        append_item(sub_sz, CMD_SIZE_SMALL, "小号", cfg.size == SizePreset::Small);
        append_item(sub_sz, CMD_SIZE_MEDIUM, "中号 (默认)", cfg.size == SizePreset::Medium);
        append_item(sub_sz, CMD_SIZE_LARGE, "大号", cfg.size == SizePreset::Large);
        append_item(sub_sz, CMD_SIZE_XLARGE, "超大号", cfg.size == SizePreset::ExtraLarge);
        let t_sz = wide("宠物大小");
        AppendMenuW(menu, MF_POPUP, sub_sz as usize, t_sz.as_ptr());

        // Sleep posture submenu (3 variants + auto rotation)
        let sub_sleep = CreatePopupMenu();
        append_item(sub_sleep, CMD_SLEEP_AUTO, "随机轮换 3 种睡姿 (默认)", cfg.sleep_mode == SleepMode::Auto);
        AppendMenuW(sub_sleep, MF_SEPARATOR, 0, std::ptr::null());
        append_item(sub_sleep, CMD_SLEEP_DONUT, "1. 甜甜圈蜷缩睡 (立刻预览)", cfg.sleep_mode == SleepMode::Donut);
        append_item(sub_sleep, CMD_SLEEP_SUPERMAN, "2. 超人式大字趴睡 (立刻预览)", cfg.sleep_mode == SleepMode::SupermanSploot);
        append_item(sub_sleep, CMD_SLEEP_DREAM, "3. 侧躺浅睡甩尾 / 做梦抽搐 (立刻预览)", cfg.sleep_mode == SleepMode::DreamTwitch);
        let t_sleep = wide("睡觉姿势 (3版)");
        AppendMenuW(menu, MF_POPUP, sub_sleep as usize, t_sleep.as_ptr());

        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        append_item(menu, CMD_TOGGLE_SOUND, "开启叫声音效", cfg.sound_enabled);
        append_item(menu, CMD_TOGGLE_TYPING, "打字互动动作 (灵动敲键)", cfg.typing_react);
        append_item(menu, CMD_TOGGLE_FULLSCREEN, "全屏游戏/视频自动隐藏", cfg.hide_fullscreen);
        append_item(menu, CMD_TOGGLE_BONES, "显示骨骼连线 (Show bones)", cfg.show_bones);
        append_item(menu, CMD_TOGGLE_PAUSE, "暂时隐藏宠物", cfg.paused);
        append_item(menu, CMD_TOGGLE_AUTOSTART, "开机自动启动", autostart::is_enabled());

        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        append_item(menu, CMD_EXIT, "退出 (自动恢复默认指针)", false);

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenuEx(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            hwnd,
            std::ptr::null(),
        );
        DestroyMenu(menu);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam == TIMER_TICK_ID {
                if let Some(lock) = APP_STATE.get() {
                    if let Ok(mut st) = lock.try_lock() {
                        st.tick(hwnd);
                    }
                }
            }
            0
        }
        WM_HOTKEY => {
            if wparam as i32 == HOTKEY_TOGGLE_SPECIES {
                if let Some(lock) = APP_STATE.get() {
                    if let Ok(mut st) = lock.lock() {
                        st.handle_command(hwnd, CMD_TOGGLE_SPECIES);
                    }
                }
            }
            0
        }
        WM_TRAYICON => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP {
                let cfg_snap = APP_STATE
                    .get()
                    .and_then(|l| l.lock().ok())
                    .map(|s| s.config.clone());
                if let Some(cfg) = cfg_snap {
                    show_tray_menu(hwnd, &cfg);
                }
            } else if ev == WM_LBUTTONDBLCLK {
                if let Some(lock) = APP_STATE.get() {
                    if let Ok(mut st) = lock.lock() {
                        st.handle_command(hwnd, CMD_TOGGLE_SPECIES);
                    }
                }
            }
            0
        }
        WM_COMMAND => {
            let cmd = (wparam & 0xFFFF) as u32;
            if let Some(lock) = APP_STATE.get() {
                if let Ok(mut st) = lock.lock() {
                    st.handle_command(hwnd, cmd);
                }
            }
            0
        }
        WM_ENDSESSION => {
            restore_windows_cursors();
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, TIMER_TICK_ID);
            UnregisterHotKey(hwnd, HOTKEY_TOGGLE_SPECIES);
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = 1;
            Shell_NotifyIconW(NIM_DELETE, &nid);
            restore_windows_cursors();
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_desktop_app() -> Result<(), String> {
    CursorGuard::install_panic_restore();
    let _cursor_guard = CursorGuard;

    unsafe {
        // Per-monitor DPI aware for crisp rendering on 100%-200% Windows scaling
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        // Single-instance guard so double-clicking twice doesn't create duplicate pets
        let mtx_name = wide("Local\\PetCursorSingleInstanceMutex");
        let _mutex = CreateMutexW(std::ptr::null(), 0, mtx_name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }

        let dpi = GetDpiForSystem().max(96) as f32;
        let dpi_scale = dpi / 96.0;
        let win_sz = (360.0 * dpi_scale).round() as i32;

        let hinstance = GetModuleHandleW(std::ptr::null());
        let cls_name = wide("PetCursorOverlayWindowClass");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_name.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        RegisterClassExW(&wc);

        let title = wide("Pet Cursor");
        let ex_style = WS_EX_LAYERED
            | WS_EX_TRANSPARENT
            | WS_EX_TOPMOST
            | WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE;
        let hwnd = CreateWindowExW(
            ex_style,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            win_sz,
            win_sz,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err("Failed to create Win32 layered overlay window".into());
        }

        let mut pt = POINT { x: 400, y: 400 };
        GetCursorPos(&mut pt);

        let config = AppConfig::load();
        apply_cursor_style(config.cursor_style, dpi_scale);

        let surface = LayeredSurface::new(win_sz, win_sz)
            .ok_or_else(|| "Failed to allocate GDI layered surface".to_string())?;
        let (ox, oy) = config.size.offset();
        let mut brain = PetBrain::new(
            pt.x as f32 + ox * dpi_scale,
            pt.y as f32 + oy * dpi_scale,
        );
        brain.forced_sleep_variant = config.sleep_mode.forced_variant();

        let mut state = AppState {
            config,
            brain,
            surface,
            dpi_scale,
            tray_icon: None,
            last_tick: Instant::now(),
            frame_counter: 0,
            hidden_by_fullscreen: false,
            hcur_wait: LoadCursorW(std::ptr::null_mut(), IDC_WAIT),
            hcur_appstart: LoadCursorW(std::ptr::null_mut(), IDC_APPSTARTING),
        };
        state.refresh_tray_icon(hwnd, true);
        let _ = APP_STATE.set(Mutex::new(state));

        // Register global Ctrl+Alt+P hotkey to switch Cat <-> Dog
        RegisterHotKey(
            hwnd,
            HOTKEY_TOGGLE_SPECIES,
            MOD_CONTROL | MOD_ALT,
            'P' as u32,
        );

        // Install global low-level mouse & keyboard hooks
        let hook: HHOOK = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), hinstance, 0);
        let kb_hook: HHOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), hinstance, 0);

        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, TIMER_TICK_ID, 16, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !hook.is_null() {
            UnhookWindowsHookEx(hook);
        }
        if !kb_hook.is_null() {
            UnhookWindowsHookEx(kb_hook);
        }
    }
    Ok(())
}
