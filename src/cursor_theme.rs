use std::f32::consts::PI;

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

#[cfg(target_os = "windows")]
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, SetSystemCursor, SystemParametersInfoW, HCURSOR, HICON,
    ICONINFO, OCR_HAND, OCR_NORMAL, SPI_SETCURSORS,
};

use crate::anim::{evaluate_pose, AnimClip};
#[cfg(target_os = "windows")]
use crate::config::CursorStyle;
use crate::pet::PetCoat;
use crate::render::{render_pet, RenderOptions};

/// Converts a `tiny_skia::Pixmap` (premultiplied RGBA) into a Win32 HICON/HCURSOR
/// with exact 32-bit BGRA alpha channel and hotspot.
#[cfg(target_os = "windows")]
pub fn pixmap_to_hicon(pixmap: &Pixmap, is_icon: bool, hot_x: u32, hot_y: u32) -> Option<HICON> {
    let w = pixmap.width() as i32;
    let h = pixmap.height() as i32;
    unsafe {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h; // top-down DIB
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hdc = GetDC(std::ptr::null_mut());
        let hbm_color: HBITMAP = CreateDIBSection(
            hdc,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        ReleaseDC(std::ptr::null_mut(), hdc);
        if hbm_color.is_null() || bits.is_null() {
            return None;
        }

        // Convert premultiplied RGBA -> straight BGRA for crisp CreateIconIndirect alpha
        let src = pixmap.data();
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, src.len());
        for i in (0..src.len()).step_by(4) {
            let a = src[i + 3];
            if a == 0 {
                dst[i] = 0;
                dst[i + 1] = 0;
                dst[i + 2] = 0;
                dst[i + 3] = 0;
            } else if a == 255 {
                dst[i] = src[i + 2];     // B
                dst[i + 1] = src[i + 1]; // G
                dst[i + 2] = src[i];     // R
                dst[i + 3] = 255;
            } else {
                let af = a as f32 / 255.0;
                let r = ((src[i] as f32 / af).min(255.0)) as u8;
                let g = ((src[i + 1] as f32 / af).min(255.0)) as u8;
                let b = ((src[i + 2] as f32 / af).min(255.0)) as u8;
                dst[i] = b;
                dst[i + 1] = g;
                dst[i + 2] = r;
                dst[i + 3] = a;
            }
        }

        // Monochrome mask (all zeros since alpha channel in hbmColor defines transparency)
        let hbm_mask: HBITMAP = CreateBitmap(w, h, 1, 1, std::ptr::null());
        if hbm_mask.is_null() {
            DeleteObject(hbm_color as _);
            return None;
        }

        let ii = ICONINFO {
            fIcon: if is_icon { 1 } else { 0 },
            xHotspot: hot_x,
            yHotspot: hot_y,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = CreateIconIndirect(&ii);
        DeleteObject(hbm_color as _);
        DeleteObject(hbm_mask as _);

        if icon.is_null() {
            None
        } else {
            Some(icon)
        }
    }
}

/// Renders an authentic macOS sleek black-filled white-bordered arrow cursor.
pub fn render_mac_arrow_pixmap(size: u32) -> Pixmap {
    let mut pm = Pixmap::new(size, size).expect("cursor pixmap");
    let s = size as f32 / 32.0;

    // Classic Apple macOS arrow proportions (tip at 4, 3 in 32px space)
    let pts: [(f32, f32); 7] = [
        (4.2, 3.0),
        (4.2, 24.4),
        (9.3, 19.3),
        (13.0, 27.0),
        (16.0, 25.6),
        (12.3, 18.0),
        (19.6, 18.0),
    ];

    let build_path = |ox: f32, oy: f32| {
        let mut pb = PathBuilder::new();
        pb.move_to((pts[0].0 + ox) * s, (pts[0].1 + oy) * s);
        for &(x, y) in &pts[1..] {
            pb.line_to((x + ox) * s, (y + oy) * s);
        }
        pb.close();
        pb.finish()
    };

    // Subtle soft drop shadow (Apple style)
    if let Some(shadow) = build_path(0.9, 1.4) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(0, 0, 0, 56));
        p.anti_alias = true;
        let stroke = Stroke {
            width: 3.4 * s,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&shadow, &p, &stroke, Transform::identity(), None);
        pm.fill_path(&shadow, &p, FillRule::Winding, Transform::identity(), None);
    }

    // Crisp pure-white outer border + jet-black Apple interior
    if let Some(arrow) = build_path(0.0, 0.0) {
        let mut wp = Paint::default();
        wp.set_color(Color::WHITE);
        wp.anti_alias = true;
        let stroke = Stroke {
            width: 2.8 * s,
            line_join: LineJoin::Miter,
            miter_limit: 6.0,
            ..Stroke::default()
        };
        pm.stroke_path(&arrow, &wp, &stroke, Transform::identity(), None);

        let mut bp = Paint::default();
        bp.set_color(Color::from_rgba8(14, 14, 16, 255));
        bp.anti_alias = true;
        pm.fill_path(&arrow, &bp, FillRule::Winding, Transform::identity(), None);
    }

    pm
}

/// Renders a clean macOS-inspired white glove pointing hand cursor (for links/buttons).
pub fn render_mac_hand_pixmap(size: u32) -> Pixmap {
    let mut pm = Pixmap::new(size, size).expect("hand pixmap");
    let s = size as f32 / 32.0;

    // Stylized compact Apple glove pointer (index finger tip at ~12, 3)
    let mut pb = PathBuilder::new();
    pb.move_to(11.5 * s, 3.0 * s);
    pb.line_to(14.0 * s, 3.0 * s);
    pb.line_to(14.5 * s, 12.2 * s);
    pb.line_to(17.5 * s, 11.4 * s);
    pb.line_to(20.5 * s, 12.0 * s);
    pb.line_to(23.5 * s, 13.6 * s);
    pb.line_to(23.8 * s, 21.0 * s);
    pb.line_to(21.2 * s, 26.2 * s);
    pb.line_to(11.2 * s, 26.2 * s);
    pb.line_to(7.0 * s, 18.8 * s);
    pb.line_to(5.4 * s, 15.6 * s);
    pb.line_to(7.5 * s, 14.0 * s);
    pb.line_to(10.8 * s, 16.5 * s);
    pb.line_to(10.8 * s, 3.8 * s);
    pb.close();

    if let Some(hand) = pb.finish() {
        let mut sh = Paint::default();
        sh.set_color(Color::from_rgba8(0, 0, 0, 48));
        sh.anti_alias = true;
        pm.fill_path(&hand, &sh, FillRule::Winding, Transform::from_translate(1.0 * s, 1.4 * s), None);

        let mut wp = Paint::default();
        wp.set_color(Color::WHITE);
        wp.anti_alias = true;
        pm.fill_path(&hand, &wp, FillRule::Winding, Transform::identity(), None);

        let mut bp = Paint::default();
        bp.set_color(Color::from_rgba8(18, 18, 22, 255));
        bp.anti_alias = true;
        let stroke = Stroke {
            width: 1.7 * s,
            line_join: LineJoin::Round,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&hand, &bp, &stroke, Transform::identity(), None);
    }
    pm
}

/// Renders an Apple iPadOS / Cat-Cursor style frosted grey pointer dot (hotspot centered).
pub fn render_ipad_dot_pixmap(size: u32) -> Pixmap {
    let mut pm = Pixmap::new(size, size).expect("dot pixmap");
    let c = size as f32 * 0.5;
    let r = size as f32 * 0.28;

    // Subtle crisp white outer halo (ensures visibility on dark backgrounds!)
    if let Some(outer) = PathBuilder::from_circle(c, c, r + 1.4) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(255, 255, 255, 195));
        p.anti_alias = true;
        pm.fill_path(&outer, &p, FillRule::Winding, Transform::identity(), None);
    }
    // Frosted Apple grey translucent fill
    if let Some(core) = PathBuilder::from_circle(c, c, r) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(116, 120, 130, 190));
        p.anti_alias = true;
        pm.fill_path(&core, &p, FillRule::Winding, Transform::identity(), None);
    }
    // Tiny center accuracy dot
    if let Some(pin) = PathBuilder::from_circle(c, c, (r * 0.24).max(1.5)) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(32, 34, 40, 215));
        p.anti_alias = true;
        pm.fill_path(&pin, &p, FillRule::Winding, Transform::identity(), None);
    }
    pm
}

/// Renders a crisp, full-frame tray/menubar icon pixmap for the active Cat or Dog sticker.
pub fn render_tray_icon_pixmap(coat: PetCoat, size: u32) -> Option<Pixmap> {
    let mut pm = Pixmap::new(size, size)?;
    let s = size as f32;
    let pose = evaluate_pose(coat, AnimClip::Sit, 0.0);
    render_pet(
        &mut pm,
        coat,
        &pose,
        -PI * 0.44,
        s * 0.485,
        s * 0.92,
        RenderOptions {
            scale: s * 0.68,
            outline_px: (s * 0.062).max(1.8),
            show_bones: false,
            time_sec: 0.0,
        },
    );
    Some(pm)
}

/// Restores Windows' native system cursors from the user's current scheme (instant & safe).
#[cfg(target_os = "windows")]
pub fn restore_windows_cursors() {
    unsafe {
        SystemParametersInfoW(SPI_SETCURSORS, 0, std::ptr::null_mut(), 0);
    }
}

/// Applies the requested cursor theme system-wide for the current desktop session.
/// Note: `SetSystemCursor` takes ownership of the passed HCURSOR handles.
#[cfg(target_os = "windows")]
pub fn apply_cursor_style(style: CursorStyle, dpi_scale: f32) {
    // Always restore baseline first so switching from MacArrow -> IPadDot resets OCR_HAND cleanly!
    restore_windows_cursors();

    let sz = ((32.0 * dpi_scale).round() as u32).clamp(32, 64);
    let s = sz as f32 / 32.0;

    match style {
        CursorStyle::WindowsDefault => {}
        CursorStyle::MacArrow => {
            let arrow_pm = render_mac_arrow_pixmap(sz);
            let hot_x = (4.2 * s).round() as u32;
            let hot_y = (3.0 * s).round() as u32;
            if let Some(hcur) = pixmap_to_hicon(&arrow_pm, false, hot_x, hot_y) {
                unsafe {
                    if SetSystemCursor(hcur as HCURSOR, OCR_NORMAL) == 0 {
                        DestroyIcon(hcur);
                    }
                }
            }
            let hand_pm = render_mac_hand_pixmap(sz);
            let h_x = (12.5 * s).round() as u32;
            let h_y = (3.0 * s).round() as u32;
            if let Some(hcur) = pixmap_to_hicon(&hand_pm, false, h_x, h_y) {
                unsafe {
                    if SetSystemCursor(hcur as HCURSOR, OCR_HAND) == 0 {
                        DestroyIcon(hcur);
                    }
                }
            }
        }
        CursorStyle::IPadDot => {
            let dot_pm = render_ipad_dot_pixmap(sz);
            let mid = sz / 2;
            if let Some(hcur) = pixmap_to_hicon(&dot_pm, false, mid, mid) {
                unsafe {
                    if SetSystemCursor(hcur as HCURSOR, OCR_NORMAL) == 0 {
                        DestroyIcon(hcur);
                    }
                }
            }
        }
    }
}

/// Generates a crisp, full-frame 32x32 tray HICON showing the active Cat or Dog sticker!
#[cfg(target_os = "windows")]
pub fn create_tray_icon(coat: PetCoat) -> Option<HICON> {
    let pm = render_tray_icon_pixmap(coat, 32)?;
    pixmap_to_hicon(&pm, true, 0, 0)
}

/// RAII guard guaranteeing native Windows cursors are restored whenever the app exits or panics.
#[cfg(target_os = "windows")]
pub struct CursorGuard;

#[cfg(target_os = "windows")]
impl CursorGuard {
    pub fn install_panic_restore() {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_windows_cursors();
            prev(info);
        }));
    }
}

#[cfg(target_os = "windows")]
impl Drop for CursorGuard {
    fn drop(&mut self) {
        restore_windows_cursors();
    }
}
