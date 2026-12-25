use std::f32::consts::PI;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use gif::{Encoder, Frame, Repeat};
use tiny_skia::{
    Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Transform,
};

use crate::anim::{evaluate_pose, AnimClip, SleepVariant};
use crate::brain::{KeyEvent, MouseEvent, PetBrain};
use crate::cursor_theme::render_mac_arrow_pixmap;
use crate::font::{draw_unicode_text_centered, draw_unicode_text_left};
use crate::pet::PetCoat;
use crate::render::{render_pet, RenderOptions};

fn fill_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, col: Color) {
    if let Some(rect) = Rect::from_xywh(x, y, w, h) {
        let mut pb = PathBuilder::new();
        pb.push_rect(rect);
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(col);
            paint.anti_alias = true;
            pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
}

fn fill_pill(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) {
    let rr = r.min(w * 0.5).min(h * 0.5);
    let x1 = x + w;
    let y1 = y + h;
    let mut pb = PathBuilder::new();
    pb.move_to(x + rr, y);
    pb.line_to(x1 - rr, y);
    pb.quad_to(x1, y, x1, y + rr);
    pb.line_to(x1, y1 - rr);
    pb.quad_to(x1, y1, x1 - rr, y1);
    pb.line_to(x + rr, y1);
    pb.quad_to(x, y1, x, y1 - rr);
    pb.line_to(x, y + rr);
    pb.quad_to(x, y, x + rr, y);
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(col);
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

/// Exports a multi-resolution PNG-in-ICO Windows application icon (16, 32, 48, 64, 256 px).
pub fn export_app_icon(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {e}"))?;
    }
    let sizes: [u32; 5] = [16, 32, 48, 64, 256];
    let mut png_blobs: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());

    for &sz in &sizes {
        let mut pm = Pixmap::new(sz, sz).ok_or("icon pixmap alloc")?;
        let s = sz as f32;
        fill_pill(
            &mut pm,
            s * 0.05,
            s * 0.05,
            s * 0.90,
            s * 0.90,
            s * 0.24,
            Color::from_rgba8(246, 238, 224, 255),
        );
        let pose = evaluate_pose(PetCoat::OrangeCat, AnimClip::Sit, 0.0);
        render_pet(
            &mut pm,
            PetCoat::OrangeCat,
            &pose,
            -PI * 0.42,
            s * 0.50,
            s * 0.80,
            RenderOptions {
                scale: s * 0.48,
                outline_px: (s * 0.048).clamp(1.2, 10.0),
                show_bones: false,
                time_sec: 0.0,
            },
        );
        let png_bytes = pm.encode_png().map_err(|e| format!("encode_png: {e}"))?;
        png_blobs.push((sz, png_bytes));
    }

    let count = png_blobs.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + (count as u32) * 16;
    for (sz, blob) in &png_blobs {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        out.push(dim);
        out.push(dim);
        out.push(0);
        out.push(0);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += blob.len() as u32;
    }
    for (_, blob) in &png_blobs {
        out.extend_from_slice(blob);
    }

    std::fs::write(path, out).map_err(|e| format!("write ico: {e}"))
}

/// Exports a full macOS `.iconset` folder (16x16..1024x1024 PNGs) ready for `iconutil -c icns`.
pub fn export_macos_iconset(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("create_dir_all: {e}"))?;
    let specs: [(&str, u32); 10] = [
        ("icon_16x16.png", 16),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
        ("icon_512x512@2x.png", 1024),
    ];
    for &(name, sz) in &specs {
        let mut pm = Pixmap::new(sz, sz).ok_or("iconset pixmap alloc")?;
        let s = sz as f32;
        fill_pill(
            &mut pm,
            s * 0.06,
            s * 0.06,
            s * 0.88,
            s * 0.88,
            s * 0.22,
            Color::from_rgba8(246, 238, 224, 255),
        );
        let pose = evaluate_pose(PetCoat::OrangeCat, AnimClip::Sit, 0.0);
        render_pet(
            &mut pm,
            PetCoat::OrangeCat,
            &pose,
            -PI * 0.42,
            s * 0.50,
            s * 0.80,
            RenderOptions {
                scale: s * 0.46,
                outline_px: (s * 0.044).clamp(1.2, 22.0),
                show_bones: false,
                time_sec: 0.0,
            },
        );
        pm.save_png(dir.join(name))
            .map_err(|e| format!("save_png {name}: {e}"))?;
    }
    Ok(())
}

/// Renders a crisp 960x560 HD Simplified Chinese animated demo GIF showcasing:
/// 1. Apple pointer + smooth follow, 2. Cat ambush & pounce, 3. Cat->Dog switch ("汪!"),
/// 4. Organic typing + Enter celebration, 5. Lao Wu Cat easter egg ("老吴!"), 6. Superman Sploot sleep.
pub fn export_demo_gif(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {e}"))?;
    }

    let width: u16 = 960;
    let height: u16 = 560;
    let fps: u32 = 15;
    let dt = 1.0 / fps as f32;
    let total_frames: u32 = 186; // ~12.4 seconds rich HD Chinese showcase

    let file = File::create(path).map_err(|e| format!("create gif: {e}"))?;
    let mut encoder = Encoder::new(BufWriter::new(file), width, height, &[])
        .map_err(|e| format!("gif encoder: {e}"))?;
    encoder
        .set_repeat(Repeat::Infinite)
        .map_err(|e| format!("gif repeat: {e}"))?;

    let arrow_pm = render_mac_arrow_pixmap(48);
    let mut brain = PetBrain::new(220.0, 290.0);
    let mut coat = PetCoat::OrangeCat;
    let sample_chars: Vec<char> = "你好，我的桌面小宠物！".chars().collect();
    let mut typed_len: usize = 0;
    let mut btn_flash = 0.0_f32;

    let mut canvas = Pixmap::new(width as u32, height as u32).ok_or("gif canvas alloc")?;

    for frame_idx in 0..total_frames {
        let t = frame_idx as f32 * dt;
        btn_flash = (btn_flash - dt * 2.5).max(0.0);

        let badge_text: &str;
        let (cx, cy): (f32, f32);

        if t < 2.0 {
            badge_text = "1. 苹果风格黑箭头指针 + 8方向丝滑跟手";
            let u = t / 2.0;
            cx = 160.0 + u * 440.0;
            cy = 230.0 + (u * PI * 2.0).sin() * 60.0;
        } else if t < 3.6 {
            badge_text = "2. 猫咪捕猎：低重心瞳孔放大蓄力 → 四肢展开扑击！";
            cx = 610.0;
            cy = 195.0;
            if frame_idx == (2.1 * fps as f32) as u32 {
                coat = PetCoat::TabbyCat;
                brain.handle_event(MouseEvent::MiddleDown);
                btn_flash = 1.0;
            }
        } else if t < 5.4 {
            badge_text = "3. 按 Ctrl+Alt+P 秒切柯基：清晰中文「汪!」气泡";
            cx = 415.0;
            cy = 245.0;
            if frame_idx == (3.7 * fps as f32) as u32 {
                coat = PetCoat::CorgiDog;
                brain.trigger_oneshot(AnimClip::Speak);
            }
        } else if t < 8.1 {
            badge_text = "4. 灵动打字互动：交替轻拍不鬼畜 + 回车金星庆祝";
            cx = 395.0;
            cy = 248.0;
            let tf = frame_idx.saturating_sub((5.5 * fps as f32) as u32);
            if tf < 32 && tf % 3 == 0 {
                let k = tf / 3;
                if k == 7 {
                    brain.handle_key(KeyEvent::Backspace);
                } else if k == 10 {
                    brain.handle_key(KeyEvent::Enter);
                } else if k % 2 == 0 {
                    brain.handle_key(KeyEvent::LeftHand);
                } else {
                    brain.handle_key(KeyEvent::RightHand);
                }
                typed_len = ((k as usize) + 1).min(sample_chars.len());
            }
        } else if t < 10.2 {
            badge_text = "5. 隐藏彩蛋偶遇：中分飞机耳「老吴猫」喊老吴！";
            cx = 420.0;
            cy = 250.0;
            if frame_idx == (8.2 * fps as f32) as u32 {
                coat = PetCoat::LaoWuCat;
                brain.trigger_oneshot(AnimClip::Speak);
            }
        } else {
            badge_text = "6. 3版真实睡姿：甜甜圈 / 超人式大字趴睡 / 做梦抽搐";
            cx = 420.0;
            cy = 250.0;
            if frame_idx == (10.3 * fps as f32) as u32 {
                coat = PetCoat::HuskyDog;
                brain.enter_nap_now(SleepVariant::SupermanSploot);
            }
        }

        brain.update(dt, cx, cy, 78.0, 108.0, false);

        // Crisp light desktop backdrop
        canvas.fill(Color::from_rgba8(236, 239, 244, 255));

        // Top modern macOS/Windows title bar (56px tall)
        fill_rect(&mut canvas, 0.0, 0.0, width as f32, 56.0, Color::from_rgba8(250, 251, 253, 255));
        fill_rect(&mut canvas, 0.0, 56.0, width as f32, 2.0, Color::from_rgba8(216, 221, 230, 255));

        // 3 macOS traffic light dots
        for (i, col) in [
            Color::from_rgba8(255, 95, 86, 255),
            Color::from_rgba8(255, 189, 46, 255),
            Color::from_rgba8(39, 201, 63, 255),
        ]
        .iter()
        .enumerate()
        {
            if let Some(c) = PathBuilder::from_circle(30.0 + i as f32 * 24.0, 28.0, 7.5) {
                let mut p = Paint::default();
                p.set_color(*col);
                p.anti_alias = true;
                canvas.fill_path(&c, &p, FillRule::Winding, Transform::identity(), None);
            }
        }

        draw_unicode_text_left(
            &mut canvas,
            "Pet Cursor 桌面宠物光标  v0.2.0 (Rust 原生版)",
            106.0,
            28.0,
            21,
            40,
            44,
            54,
            1.0,
        );

        // Top-right active pet badge pill
        fill_pill(&mut canvas, 756.0, 11.0, 180.0, 34.0, 17.0, Color::from_rgba8(32, 36, 46, 255));
        draw_unicode_text_centered(&mut canvas, coat.cn_name(), 846.0, 28.0, 18, 255, 255, 255, 1.0);

        // Main clean workspace card
        fill_pill(&mut canvas, 56.0, 86.0, 848.0, 384.0, 20.0, Color::from_rgba8(252, 252, 254, 255));

        // Mock Chinese typing input box
        fill_pill(&mut canvas, 102.0, 154.0, 412.0, 56.0, 12.0, Color::from_rgba8(239, 243, 249, 255));
        let shown: String = if typed_len > 0 {
            sample_chars[..typed_len].iter().collect()
        } else {
            "在此打字试试宠物互动...".to_string()
        };
        let (tr, tg, tb) = if typed_len > 0 {
            (28, 32, 42)
        } else {
            (142, 150, 166)
        };
        draw_unicode_text_left(&mut canvas, &shown, 122.0, 182.0, 21, tr, tg, tb, 1.0);

        // Mock interactive blue button ("点我捕猎" / "已扑中!")
        let btn_col = if btn_flash > 0.1 {
            Color::from_rgba8(34, 178, 114, 255)
        } else {
            Color::from_rgba8(52, 126, 242, 255)
        };
        fill_pill(&mut canvas, 548.0, 154.0, 196.0, 56.0, 12.0, btn_col);
        draw_unicode_text_centered(
            &mut canvas,
            if btn_flash > 0.1 { "扑击命中!" } else { "点我互动" },
            646.0,
            182.0,
            21,
            255,
            255,
            255,
            1.0,
        );

        // Render live high-res companion Pet (scale = 68.0 -> ultra crisp!)
        let pose = brain.current_pose(coat);
        render_pet(
            &mut canvas,
            coat,
            &pose,
            brain.yaw,
            brain.pos_x,
            brain.pos_y,
            RenderOptions {
                scale: 68.0,
                outline_px: 4.4,
                show_bones: false,
                time_sec: brain.total_time,
            },
        );

        // Draw crisp 48px macOS Black Arrow pointer at exact hotspot
        canvas.draw_pixmap(
            (cx - 6.3).round() as i32,
            (cy - 4.5).round() as i32,
            arrow_pm.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );

        // Bottom bold Chinese caption pill (high contrast, ultra readable!)
        fill_pill(&mut canvas, 110.0, 492.0, 740.0, 48.0, 24.0, Color::from_rgba8(28, 32, 42, 255));
        draw_unicode_text_centered(&mut canvas, badge_text, 480.0, 516.0, 22, 255, 255, 255, 1.0);

        // High-quality GIF quantization (speed=5 gives clean anti-aliased Chinese text!)
        let mut rgba = canvas.data().to_vec();
        for px in rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
        let mut gframe = Frame::from_rgba_speed(width, height, &mut rgba, 5);
        gframe.delay = (100 / fps) as u16;
        encoder
            .write_frame(&gframe)
            .map_err(|e| format!("write_frame: {e}"))?;
    }

    Ok(())
}
