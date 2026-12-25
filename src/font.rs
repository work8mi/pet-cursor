use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};

#[cfg(target_os = "windows")]
use std::ffi::OsStr;
#[cfg(target_os = "windows")]
use std::os::windows::ffi::OsStrExt;
#[cfg(target_os = "windows")]
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateFontW, DeleteDC, DeleteObject, GetGlyphOutlineW, SelectObject,
    ANTIALIASED_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FIXED, FW_BOLD,
    GGO_GRAY8_BITMAP, GLYPHMETRICS, MAT2, OUT_TT_PRECIS,
};

/// Minimal crisp 5x7 pixel font for ASCII labels ("Zzz", preview board titles, demo captions).
fn glyph_rows(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '>' => [0b10000, 0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0b10000],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        _ => [0; 7],
    }
}

pub fn measure_text(text: &str, pixel_size: f32) -> (f32, f32) {
    let n = text.chars().count();
    if n == 0 {
        return (0.0, 0.0);
    }
    let w = (n as f32 * 6.0 - 1.0) * pixel_size;
    let h = 7.0 * pixel_size;
    (w, h)
}

pub fn draw_text_centered(
    pixmap: &mut Pixmap,
    text: &str,
    cx: f32,
    cy: f32,
    pixel_size: f32,
    color: Color,
) {
    let (w, h) = measure_text(text, pixel_size);
    draw_text(pixmap, text, cx - w * 0.5, cy - h * 0.5, pixel_size, color);
}

pub fn draw_text(
    pixmap: &mut Pixmap,
    text: &str,
    x: f32,
    y: f32,
    pixel_size: f32,
    color: Color,
) {
    let mut pb = PathBuilder::new();
    for (idx, ch) in text.chars().enumerate() {
        let rows = glyph_rows(ch);
        let gx = x + idx as f32 * 6.0 * pixel_size;
        for (ry, row) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (row >> (4 - rx)) & 1 != 0 {
                    let px = gx + rx as f32 * pixel_size;
                    let py = y + ry as f32 * pixel_size;
                    if let Some(rect) = Rect::from_xywh(px, py, pixel_size * 0.96, pixel_size * 0.96)
                    {
                        pb.push_rect(rect);
                    }
                }
            }
        }
    }
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

// -------------------------------------------------------------------------
// Native Windows TrueType Chinese Glyph Rasterizer ("Microsoft YaHei UI" Bold)
// Uses GGO_GRAY8_BITMAP for razor-sharp, zero-fringe alpha text ("喵!", "汪!")
// -------------------------------------------------------------------------
#[derive(Clone)]
struct CachedGlyph {
    w: usize,
    h: usize,
    origin_x: i32,
    origin_y: i32,
    advance_x: i32,
    alpha: Vec<u8>, // 0..=255
}

static GLYPH_CACHE: OnceLock<Mutex<HashMap<(char, i32), CachedGlyph>>> = OnceLock::new();

fn glyph_cache() -> &'static Mutex<HashMap<(char, i32), CachedGlyph>> {
    GLYPH_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(target_os = "windows")]
fn rasterize_system_glyph(ch: char, px_height: i32) -> CachedGlyph {
    if let Ok(map) = glyph_cache().lock() {
        if let Some(g) = map.get(&(ch, px_height)) {
            return g.clone();
        }
    }

    let glyph = unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let face: Vec<u16> = OsStr::new("Microsoft YaHei UI")
            .encode_wide()
            .chain(Some(0))
            .collect();
        let hfont = CreateFontW(
            -px_height,
            0,
            0,
            0,
            FW_BOLD as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_TT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            ANTIALIASED_QUALITY as u32,
            DEFAULT_PITCH as u32,
            face.as_ptr(),
        );
        let old = SelectObject(dc, hfont as _);

        let mat = MAT2 {
            eM11: FIXED { fract: 0, value: 1 },
            eM12: FIXED { fract: 0, value: 0 },
            eM21: FIXED { fract: 0, value: 0 },
            eM22: FIXED { fract: 0, value: 1 },
        };
        let mut gm: GLYPHMETRICS = std::mem::zeroed();
        let bytes = GetGlyphOutlineW(
            dc,
            ch as u32,
            GGO_GRAY8_BITMAP,
            &mut gm,
            0,
            std::ptr::null_mut(),
            &mat,
        );

        let res = if bytes != u32::MAX && bytes > 0 {
            let mut buf = vec![0u8; bytes as usize];
            let ok = GetGlyphOutlineW(
                dc,
                ch as u32,
                GGO_GRAY8_BITMAP,
                &mut gm,
                bytes,
                buf.as_mut_ptr() as *mut _,
                &mat,
            );
            if ok != u32::MAX {
                let w = gm.gmBlackBoxX as usize;
                let h = gm.gmBlackBoxY as usize;
                let stride = (w + 3) & !3;
                let mut alpha = vec![0u8; w * h];
                for y in 0..h {
                    for x in 0..w {
                        let v = buf[y * stride + x];
                        alpha[y * w + x] = ((v as u32 * 255) / 64).min(255) as u8;
                    }
                }
                CachedGlyph {
                    w,
                    h,
                    origin_x: gm.gmptGlyphOrigin.x,
                    origin_y: gm.gmptGlyphOrigin.y,
                    advance_x: gm.gmCellIncX as i32,
                    alpha,
                }
            } else {
                CachedGlyph {
                    w: 0,
                    h: 0,
                    origin_x: 0,
                    origin_y: 0,
                    advance_x: (px_height / 2).max(6),
                    alpha: Vec::new(),
                }
            }
        } else {
            CachedGlyph {
                w: 0,
                h: 0,
                origin_x: 0,
                origin_y: 0,
                advance_x: (px_height / 2).max(6),
                alpha: Vec::new(),
            }
        };

        SelectObject(dc, old);
        DeleteObject(hfont as _);
        DeleteDC(dc);
        res
    };

    if let Ok(mut map) = glyph_cache().lock() {
        map.insert((ch, px_height), glyph.clone());
    }
    glyph
}

#[cfg(target_os = "macos")]
fn rasterize_system_glyph(ch: char, px_height: i32) -> CachedGlyph {
    if let Ok(map) = glyph_cache().lock() {
        if let Some(g) = map.get(&(ch, px_height)) {
            return g.clone();
        }
    }
    let glyph = crate::mac_app::rasterize_unicode_glyph(ch, px_height)
        .map(|(w, h, origin_x, origin_y, advance_x, alpha)| CachedGlyph {
            w,
            h,
            origin_x,
            origin_y,
            advance_x,
            alpha,
        })
        .unwrap_or(CachedGlyph {
            w: 0,
            h: 0,
            origin_x: 0,
            origin_y: 0,
            advance_x: (px_height / 2).max(6),
            alpha: Vec::new(),
        });
    if let Ok(mut map) = glyph_cache().lock() {
        map.insert((ch, px_height), glyph.clone());
    }
    glyph
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn rasterize_system_glyph(_ch: char, px_height: i32) -> CachedGlyph {
    CachedGlyph {
        w: 0,
        h: 0,
        origin_x: 0,
        origin_y: 0,
        advance_x: (px_height / 2).max(6),
        alpha: Vec::new(),
    }
}

/// Measures a Unicode/Chinese string rasterized via Microsoft YaHei UI Bold.
pub fn measure_unicode_text(text: &str, px_height: i32) -> (f32, f32) {
    let px_h = px_height.clamp(12, 64);
    let mut total_w = 0i32;
    let mut min_top = i32::MAX;
    let mut max_bot = i32::MIN;
    for ch in text.chars() {
        let g = rasterize_system_glyph(ch, px_h);
        total_w += g.advance_x;
        if g.h > 0 {
            let top = -g.origin_y;
            let bot = top + g.h as i32;
            min_top = min_top.min(top);
            max_bot = max_bot.max(bot);
        }
    }
    let h = if max_bot > min_top {
        (max_bot - min_top) as f32
    } else {
        px_h as f32
    };
    (total_w as f32, h)
}

/// Draws crisp anti-aliased Chinese/Unicode text left-aligned at `(x, cy)` (vertically centered).
pub fn draw_unicode_text_left(
    pixmap: &mut Pixmap,
    text: &str,
    x: f32,
    cy: f32,
    px_height: i32,
    r: u8,
    g_col: u8,
    b: u8,
    alpha_mul: f32,
) {
    let (w, _) = measure_unicode_text(text, px_height);
    draw_unicode_text_centered(pixmap, text, x + w * 0.5, cy, px_height, r, g_col, b, alpha_mul);
}

/// Draws crisp anti-aliased Chinese/Unicode text centered at `(cx, cy)`.
pub fn draw_unicode_text_centered(
    pixmap: &mut Pixmap,
    text: &str,
    cx: f32,
    cy: f32,
    px_height: i32,
    r: u8,
    g_col: u8,
    b: u8,
    alpha_mul: f32,
) {
    let px_h = px_height.clamp(12, 64);
    let glyphs: Vec<CachedGlyph> = text.chars().map(|c| rasterize_system_glyph(c, px_h)).collect();
    let total_w: i32 = glyphs.iter().map(|g| g.advance_x).sum();

    let mut min_top = i32::MAX;
    let mut max_bot = i32::MIN;
    for gl in &glyphs {
        if gl.h > 0 {
            let top = -gl.origin_y;
            let bot = top + gl.h as i32;
            min_top = min_top.min(top);
            max_bot = max_bot.max(bot);
        }
    }
    let baseline_y = if max_bot > min_top {
        cy - (min_top + max_bot) as f32 * 0.5
    } else {
        cy + px_h as f32 * 0.35
    };

    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let data = pixmap.data_mut();
    let mut pen_x = (cx - total_w as f32 * 0.5).round() as i32;

    for gl in &glyphs {
        let gx0 = pen_x + gl.origin_x;
        let gy0 = baseline_y.round() as i32 - gl.origin_y;
        for row in 0..gl.h {
            let dy = gy0 + row as i32;
            if dy < 0 || dy >= ph {
                continue;
            }
            for col in 0..gl.w {
                let dx = gx0 + col as i32;
                if dx < 0 || dx >= pw {
                    continue;
                }
                let ga = gl.alpha[row * gl.w + col];
                if ga == 0 {
                    continue;
                }
                let sa = (ga as f32 / 255.0) * alpha_mul.clamp(0.0, 1.0);
                let inv = 1.0 - sa;
                let idx = (dy as usize * pw as usize + dx as usize) * 4;
                // Premultiplied RGBA src-over blend
                data[idx] = (r as f32 * sa + data[idx] as f32 * inv).min(255.0) as u8;
                data[idx + 1] = (g_col as f32 * sa + data[idx + 1] as f32 * inv).min(255.0) as u8;
                data[idx + 2] = (b as f32 * sa + data[idx + 2] as f32 * inv).min(255.0) as u8;
                data[idx + 3] = (255.0 * sa + data[idx + 3] as f32 * inv).min(255.0) as u8;
            }
        }
        pen_x += gl.advance_x;
    }
}
