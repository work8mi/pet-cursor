use std::f32::consts::PI;
use std::path::Path;

use tiny_skia::{Color, FillRule, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

use crate::anim::{
    evaluate_pose, evaluate_sleep_pose, evaluate_typing_pose, AnimClip, SleepVariant,
    TypingDynamics,
};
use crate::cursor_theme::{render_ipad_dot_pixmap, render_mac_arrow_pixmap, render_mac_hand_pixmap};
use crate::font::{draw_text, draw_text_centered};
use crate::pet::PetCoat;
use crate::render::{render_pet, RenderOptions};

fn fill_bg(pixmap: &mut Pixmap, col: Color) {
    pixmap.fill(col);
}

fn fill_rounded_card(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, col: Color) {
    if let Some(rect) = Rect::from_xywh(x, y, w, h) {
        let mut pb = PathBuilder::new();
        pb.push_rect(rect);
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(col);
            paint.anti_alias = true;
            pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
}

fn draw_windows_arrow(pixmap: &mut Pixmap, tip_x: f32, tip_y: f32, size: f32) {
    let pts = [
        (0.0_f32, 0.0_f32),
        (0.0, 1.0),
        (0.26, 0.77),
        (0.42, 1.12),
        (0.57, 1.05),
        (0.41, 0.71),
        (0.73, 0.71),
    ];
    let mut pb = PathBuilder::new();
    pb.move_to(tip_x + pts[0].0 * size, tip_y + pts[0].1 * size);
    for &(dx, dy) in &pts[1..] {
        pb.line_to(tip_x + dx * size, tip_y + dy * size);
    }
    pb.close();
    if let Some(path) = pb.finish() {
        let mut fill = Paint::default();
        fill.set_color(Color::WHITE);
        fill.anti_alias = true;
        pixmap.fill_path(&path, &fill, FillRule::Winding, Transform::identity(), None);

        let mut stroke_p = Paint::default();
        stroke_p.set_color(Color::from_rgba8(20, 20, 24, 255));
        stroke_p.anti_alias = true;
        let stroke = Stroke {
            width: 1.8,
            line_join: LineJoin::Miter,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &stroke_p, &stroke, Transform::identity(), None);
    }
}

/// Generates all 3 Stage-1 preview PNG boards into `out_dir`.
pub fn generate_stage1_previews(out_dir: &Path) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| format!("create_dir_all: {e}"))?;
    let mut paths = Vec::new();

    // ------------------------------------------------------------------
    // Board 1: 4 Coats x 8 Directions Turnaround + Bones Check
    // ------------------------------------------------------------------
    {
        let w = 1380u32;
        let h = 760u32;
        let mut pm = Pixmap::new(w, h).ok_or("pixmap alloc")?;
        fill_bg(&mut pm, Color::from_rgba8(236, 236, 238, 255));

        draw_text(
            &mut pm,
            "V2 THEME PREVIEW: ORANGE / LI HUA CAT & HUSKY / CORGI (8 DIRECTIONS)",
            28.0,
            22.0,
            2.4,
            Color::from_rgba8(32, 34, 40, 255),
        );

        let coats = [
            PetCoat::OrangeCat,
            PetCoat::TabbyCat,
            PetCoat::HuskyDog,
            PetCoat::CorgiDog,
        ];
        // 8 angles + 1 show-bones column
        let dirs: [(f32, &str); 8] = [
            (-PI * 0.5, "FRONT"),
            (-PI * 0.25, "SE"),
            (0.0, "RIGHT"),
            (PI * 0.25, "NE"),
            (PI * 0.5, "BACK"),
            (PI * 0.75, "NW"),
            (PI, "LEFT"),
            (-PI * 0.75, "SW"),
        ];

        for (ci, &(_, dlabel)) in dirs.iter().enumerate() {
            let cx = 185.0 + ci as f32 * 130.0;
            draw_text_centered(&mut pm, dlabel, cx, 72.0, 1.8, Color::from_rgba8(95, 98, 108, 255));
        }
        draw_text_centered(
            &mut pm,
            "BONES",
            185.0 + 8.0 * 130.0,
            72.0,
            1.8,
            Color::from_rgba8(95, 98, 108, 255),
        );

        for (ri, &coat) in coats.iter().enumerate() {
            let ry = 172.0 + ri as f32 * 158.0;
            fill_rounded_card(
                &mut pm,
                22.0,
                ry - 72.0,
                (w - 44) as f32,
                142.0,
                Color::from_rgba8(245, 245, 247, 255),
            );
            draw_text(
                &mut pm,
                coat.label(),
                36.0,
                ry - 8.0,
                2.0,
                Color::from_rgba8(42, 44, 52, 255),
            );

            let pose = evaluate_pose(coat, AnimClip::Walk, 0.15);
            for (ci, &(yaw, _)) in dirs.iter().enumerate() {
                let cx = 185.0 + ci as f32 * 130.0;
                render_pet(
                    &mut pm,
                    coat,
                    &pose,
                    yaw,
                    cx,
                    ry + 28.0,
                    RenderOptions {
                        scale: 46.0,
                        outline_px: 3.2,
                        show_bones: false,
                        time_sec: 0.4,
                    },
                );
            }
            // Show bones column
            render_pet(
                &mut pm,
                coat,
                &pose,
                -PI * 0.22,
                185.0 + 8.0 * 130.0,
                ry + 28.0,
                RenderOptions {
                    scale: 46.0,
                    outline_px: 3.2,
                    show_bones: true,
                    time_sec: 0.4,
                },
            );
        }

        let p = out_dir.join("01_species_turnaround.png");
        pm.save_png(&p).map_err(|e| format!("save_png: {e}"))?;
        paths.push(p.to_string_lossy().into_owned());
    }

    // ------------------------------------------------------------------
    // Board 2: 12 Key Actions Side-by-Side (Black Cat vs Brown Pup)
    // ------------------------------------------------------------------
    {
        let w = 1380u32;
        let h = 920u32;
        let mut pm = Pixmap::new(w, h).ok_or("pixmap alloc")?;
        fill_bg(&mut pm, Color::from_rgba8(236, 236, 238, 255));

        draw_text(
            &mut pm,
            "V2 THEME ACTIONS: LI HUA CAT vs CORGI & HUSKY HIGHLIGHTS",
            28.0,
            22.0,
            2.5,
            Color::from_rgba8(32, 34, 40, 255),
        );

        let showcase: [(AnimClip, f32, f32); 12] = [
            (AnimClip::Walk, 0.18, -PI * 0.22),
            (AnimClip::Run, 0.22, -PI * 0.15),
            (AnimClip::LeftPaw, 0.50, -PI * 0.35),
            (AnimClip::RightPaw, 0.50, -PI * 0.65),
            (AnimClip::BothPaws, 0.36, -PI * 0.32),
            (AnimClip::Roll, 0.25, 0.0),
            (AnimClip::Loading, 0.20, -PI * 0.45),
            (AnimClip::Speak, 0.50, -PI * 0.35),
            (AnimClip::PurrAndTurn, 0.30, -PI * 0.50),
            (AnimClip::SpinAndFall, 0.58, -PI * 0.35),
            (AnimClip::Stretch, 0.50, -PI * 0.12),
            (AnimClip::Sleep, 0.25, -PI * 0.30),
        ];

        let cols = 4;
        let cell_w = 326.0;
        let cell_h = 272.0;

        for (idx, &(clip, phase, yaw)) in showcase.iter().enumerate() {
            let col = idx % cols;
            let row = idx / cols;
            let x0 = 26.0 + col as f32 * (cell_w + 10.0);
            let y0 = 72.0 + row as f32 * (cell_h + 10.0);

            fill_rounded_card(&mut pm, x0, y0, cell_w, cell_h, Color::from_rgba8(246, 246, 248, 255));

            let cat_coat = if idx % 2 == 0 { PetCoat::OrangeCat } else { PetCoat::TabbyCat };
            let dog_coat = if idx % 2 == 0 { PetCoat::CorgiDog } else { PetCoat::HuskyDog };
            let cat_pose = evaluate_pose(cat_coat, clip, phase);
            let dog_pose = evaluate_pose(dog_coat, clip, phase);

            render_pet(
                &mut pm,
                cat_coat,
                &cat_pose,
                yaw,
                x0 + cell_w * 0.28,
                y0 + cell_h * 0.65,
                RenderOptions {
                    scale: 52.0,
                    outline_px: 3.4,
                    show_bones: false,
                    time_sec: 0.65,
                },
            );
            render_pet(
                &mut pm,
                dog_coat,
                &dog_pose,
                yaw,
                x0 + cell_w * 0.72,
                y0 + cell_h * 0.65,
                RenderOptions {
                    scale: 52.0,
                    outline_px: 3.4,
                    show_bones: false,
                    time_sec: 0.65,
                },
            );

            let title = format!(
                "{} / {}",
                clip.label(cat_coat.species()),
                clip.label(dog_coat.species())
            );
            let short_title = if clip.label(cat_coat.species()) == clip.label(dog_coat.species()) {
                clip.label(cat_coat.species()).to_string()
            } else {
                title
            };
            draw_text_centered(
                &mut pm,
                &short_title,
                x0 + cell_w * 0.5,
                y0 + cell_h - 24.0,
                2.0,
                Color::from_rgba8(48, 52, 62, 255),
            );
        }

        let p = out_dir.join("02_actions_comparison.png");
        pm.save_png(&p).map_err(|e| format!("save_png: {e}"))?;
        paths.push(p.to_string_lossy().into_owned());
    }

    // ------------------------------------------------------------------
    // Board 3: Native Windows Cursor + Companion Offset Demo (1:1 & 1.5x)
    // ------------------------------------------------------------------
    {
        let w = 1120u32;
        let h = 420u32;
        let mut pm = Pixmap::new(w, h).ok_or("pixmap alloc")?;
        fill_bg(&mut pm, Color::from_rgba8(236, 236, 238, 255));

        draw_text(
            &mut pm,
            "NATIVE CURSOR + PET COMPANION OFFSET (NON-BLOCKING CLICK HOTSPOT)",
            28.0,
            22.0,
            2.3,
            Color::from_rgba8(32, 34, 40, 255),
        );

        let cards = [
            ("ORANGE CAT", PetCoat::OrangeCat, AnimClip::Idle, 0.2, -PI * 0.72, 42.0),
            ("LI HUA CAT SWAT", PetCoat::TabbyCat, AnimClip::LeftPaw, 0.48, -PI * 0.75, 42.0),
            ("HUSKY COMPANION", PetCoat::HuskyDog, AnimClip::Idle, 0.2, -PI * 0.72, 42.0),
            ("CORGI HAPPY WAG", PetCoat::CorgiDog, AnimClip::PurrAndTurn, 0.25, -PI * 0.65, 42.0),
        ];

        for (i, &(label, coat, clip, ph, yaw, scale)) in cards.iter().enumerate() {
            let x0 = 26.0 + i as f32 * 270.0;
            let y0 = 74.0;
            let cw = 256.0;
            let ch = 316.0;
            fill_rounded_card(&mut pm, x0, y0, cw, ch, Color::from_rgba8(248, 248, 250, 255));

            // Mock desktop button to prove hotspot stays 100% unobstructed
            fill_rounded_card(&mut pm, x0 + 36.0, y0 + 84.0, 120.0, 38.0, Color::from_rgba8(54, 128, 240, 255));
            draw_text_centered(&mut pm, "CLICK ME", x0 + 96.0, y0 + 103.0, 1.8, Color::WHITE);

            let tip_x = x0 + 106.0;
            let tip_y = y0 + 102.0;

            // Companion sits slightly lower-right (+42px, +54px) so pointer tip is always clear
            let pose = evaluate_pose(coat, clip, ph);
            render_pet(
                &mut pm,
                coat,
                &pose,
                yaw,
                tip_x + 42.0,
                tip_y + 62.0,
                RenderOptions {
                    scale,
                    outline_px: 2.8,
                    show_bones: false,
                    time_sec: 0.5,
                },
            );
            draw_windows_arrow(&mut pm, tip_x, tip_y, 24.0);

            draw_text_centered(
                &mut pm,
                label,
                x0 + cw * 0.5,
                y0 + ch - 26.0,
                1.7,
                Color::from_rgba8(48, 52, 62, 255),
            );
        }

        let p = out_dir.join("03_cursor_offset_preview.png");
        pm.save_png(&p).map_err(|e| format!("save_png: {e}"))?;
        paths.push(p.to_string_lossy().into_owned());
    }

    // ------------------------------------------------------------------
    // Board 4: Apple-Style Pointer Themes Preview (macOS Arrow / Hand / iPadOS Dot)
    // ------------------------------------------------------------------
    {
        let w = 960u32;
        let h = 340u32;
        let mut pm = Pixmap::new(w, h).ok_or("pixmap alloc")?;
        fill_bg(&mut pm, Color::from_rgba8(236, 236, 238, 255));

        draw_text(
            &mut pm,
            "APPLE-STYLE POINTER MODES (TRAY SWITCHABLE + AUTO RESTORE ON EXIT)",
            26.0,
            22.0,
            2.1,
            Color::from_rgba8(32, 34, 40, 255),
        );

        let arrow_pm = render_mac_arrow_pixmap(64);
        let hand_pm = render_mac_hand_pixmap(64);
        let dot_pm = render_ipad_dot_pixmap(64);

        let cards: [(&str, &Pixmap, PetCoat, Color); 3] = [
            ("MACOS BLACK ARROW (DEFAULT)", &arrow_pm, PetCoat::TabbyCat, Color::from_rgba8(248, 248, 250, 255)),
            ("MACOS POINTING HAND", &hand_pm, PetCoat::CorgiDog, Color::from_rgba8(248, 248, 250, 255)),
            ("IPADOS FROSTED DOT", &dot_pm, PetCoat::HuskyDog, Color::from_rgba8(44, 46, 54, 255)),
        ];

        for (i, &(label, cpm, coat, bg)) in cards.iter().enumerate() {
            let x0 = 26.0 + i as f32 * 308.0;
            let y0 = 68.0;
            let cw = 292.0;
            let ch = 246.0;
            fill_rounded_card(&mut pm, x0, y0, cw, ch, bg);

            // Render companion pet slightly below-right of cursor
            let pose = evaluate_pose(coat, AnimClip::Idle, 0.2);
            render_pet(
                &mut pm,
                coat,
                &pose,
                -PI * 0.72,
                x0 + 168.0,
                y0 + 168.0,
                RenderOptions {
                    scale: 38.0,
                    outline_px: 2.8,
                    show_bones: false,
                    time_sec: 0.4,
                },
            );
            // Blit cursor pixmap at 1x on top
            pm.draw_pixmap(
                (x0 + 72.0) as i32,
                (y0 + 54.0) as i32,
                cpm.as_ref(),
                &tiny_skia::PixmapPaint::default(),
                Transform::identity(),
                None,
            );

            let txt_col = if i == 2 {
                Color::from_rgba8(236, 238, 244, 255)
            } else {
                Color::from_rgba8(44, 48, 56, 255)
            };
            draw_text_centered(&mut pm, label, x0 + cw * 0.5, y0 + ch - 24.0, 1.6, txt_col);
        }

        let p = out_dir.join("04_apple_cursor_styles.png");
        pm.save_png(&p).map_err(|e| format!("save_png: {e}"))?;
        paths.push(p.to_string_lossy().into_owned());
    }

    // ------------------------------------------------------------------
    // Board 5: High-Legibility Speech Bubble + Organic Typing Poses Preview
    // ------------------------------------------------------------------
    {
        let w = 1220u32;
        let h = 360u32;
        let mut pm = Pixmap::new(w, h).ok_or("pixmap alloc")?;
        fill_bg(&mut pm, Color::from_rgba8(236, 236, 238, 255));

        draw_text(
            &mut pm,
            "UPGRADED SPEECH BUBBLE (AT DESKTOP 1X SCALE) + ORGANIC TYPING REACTIONS",
            26.0,
            22.0,
            2.1,
            Color::from_rgba8(32, 34, 40, 255),
        );

        let cards: [(&str, PetCoat, Option<TypingDynamics>, AnimClip, f32); 5] = [
            ("LI HUA CAT (MEOW!)", PetCoat::TabbyCat, None, AnimClip::Speak, 0.35),
            ("HUSKY (WOOF!)", PetCoat::HuskyDog, None, AnimClip::Speak, 0.35),
            (
                "ORANGE CAT TYPING",
                PetCoat::OrangeCat,
                Some(TypingDynamics {
                    active: 1.0,
                    left_strike: 0.9,
                    right_strike: 0.15,
                    intensity: 0.55,
                    weight_shift: 0.42,
                    rhythm_phase: 0.9,
                    tail_phase: 1.4,
                    spark_side: 1,
                    spark_alpha: 0.85,
                    ..TypingDynamics::default()
                }),
                AnimClip::Typing,
                0.0,
            ),
            (
                "CORGI ENTER SLAM!",
                PetCoat::CorgiDog,
                Some(TypingDynamics {
                    active: 1.0,
                    left_strike: 0.9,
                    right_strike: 0.9,
                    enter_slam: 0.85,
                    intensity: 0.95,
                    weight_shift: 0.0,
                    rhythm_phase: 1.5,
                    tail_phase: 2.2,
                    spark_side: 3,
                    spark_alpha: 1.0,
                    ..TypingDynamics::default()
                }),
                AnimClip::Typing,
                0.0,
            ),
            (
                "HUSKY BACKSPACE",
                PetCoat::HuskyDog,
                Some(TypingDynamics {
                    active: 1.0,
                    left_strike: 0.1,
                    right_strike: 0.65,
                    backspace_tilt: 0.95,
                    intensity: 0.4,
                    weight_shift: -0.45,
                    rhythm_phase: 2.1,
                    tail_phase: 0.8,
                    spark_side: 2,
                    spark_alpha: 0.5,
                    ..TypingDynamics::default()
                }),
                AnimClip::Typing,
                0.0,
            ),
        ];

        for (i, (label, coat, td, clip, ph)) in cards.iter().enumerate() {
            let x0 = 24.0 + i as f32 * 236.0;
            let y0 = 68.0;
            let cw = 224.0;
            let ch = 266.0;
            fill_rounded_card(&mut pm, x0, y0, cw, ch, Color::from_rgba8(248, 248, 250, 255));

            let pose = if let Some(dyn_t) = td {
                evaluate_typing_pose(*coat, dyn_t, 1.3)
            } else {
                evaluate_pose(*coat, *clip, *ph)
            };
            render_pet(
                &mut pm,
                *coat,
                &pose,
                -PI * 0.42,
                x0 + cw * 0.5,
                y0 + ch * 0.73,
                RenderOptions {
                    scale: 34.0, // Exact desktop Medium scale!
                    outline_px: 2.8,
                    show_bones: false,
                    time_sec: 0.5,
                },
            );
            draw_text_centered(
                &mut pm,
                label,
                x0 + cw * 0.5,
                y0 + ch - 22.0,
                1.45,
                Color::from_rgba8(46, 50, 58, 255),
            );
        }

        let p = out_dir.join("05_bubble_and_typing.png");
        pm.save_png(&p).map_err(|e| format!("save_png: {e}"))?;
        paths.push(p.to_string_lossy().into_owned());
    }

    // ------------------------------------------------------------------
    // Board 6: Hidden Easter Egg — 老吴猫 (Lao Wu Cat) Turnaround + "老吴!" Bubble
    // ------------------------------------------------------------------
    {
        let w = 1140u32;
        let h = 380u32;
        let mut pm = Pixmap::new(w, h).ok_or("pixmap alloc")?;
        fill_bg(&mut pm, Color::from_rgba8(236, 236, 238, 255));

        draw_text(
            &mut pm,
            "EASTER EGG PREVIEW: LAO WU CAT (COW PATCHES + AIRPLANE EARS + CHINESE SPEECH)",
            26.0,
            22.0,
            1.9,
            Color::from_rgba8(32, 34, 40, 255),
        );

        let shots: [(&str, AnimClip, f32, f32, Color); 5] = [
            ("FRONT (DEADPAN)", AnimClip::Idle, 0.0, -PI * 0.50, Color::from_rgba8(248, 248, 250, 255)),
            ("SPEECH ON WHITE BG", AnimClip::Speak, 0.35, -PI * 0.40, Color::from_rgba8(255, 255, 255, 255)),
            ("SIDE COW PATCHES", AnimClip::Walk, 0.15, 0.0, Color::from_rgba8(248, 248, 250, 255)),
            ("3/4 VIEW (DARK BG)", AnimClip::Speak, 0.35, -PI * 0.32, Color::from_rgba8(42, 46, 54, 255)),
            ("BACK & BLACK TAIL", AnimClip::Walk, 0.15, PI * 0.45, Color::from_rgba8(248, 248, 250, 255)),
        ];

        for (i, &(label, clip, ph, yaw, bg)) in shots.iter().enumerate() {
            let x0 = 22.0 + i as f32 * 222.0;
            let y0 = 66.0;
            let cw = 212.0;
            let ch = 286.0;
            fill_rounded_card(&mut pm, x0, y0, cw, ch, bg);
            let pose = evaluate_pose(PetCoat::LaoWuCat, clip, ph);
            render_pet(
                &mut pm,
                PetCoat::LaoWuCat,
                &pose,
                yaw,
                x0 + cw * 0.5,
                y0 + ch * 0.72,
                RenderOptions {
                    scale: 46.0,
                    outline_px: 3.2,
                    show_bones: false,
                    time_sec: 0.4,
                },
            );
            let tc = if i == 3 {
                Color::from_rgba8(236, 238, 244, 255)
            } else {
                Color::from_rgba8(46, 50, 58, 255)
            };
            draw_text_centered(&mut pm, label, x0 + cw * 0.5, y0 + ch - 22.0, 1.4, tc);
        }

        let p = out_dir.join("06_laowu_easter_egg.png");
        pm.save_png(&p).map_err(|e| format!("save_png: {e}"))?;
        paths.push(p.to_string_lossy().into_owned());
    }

    // ------------------------------------------------------------------
    // Board 7: 3 Sleep Postures Showcase (Donut / Superman Sploot / REM Dream Twitch)
    // ------------------------------------------------------------------
    {
        let w = 1220u32;
        let h = 680u32;
        let mut pm = Pixmap::new(w, h).ok_or("pixmap alloc")?;
        fill_bg(&mut pm, Color::from_rgba8(236, 236, 238, 255));

        draw_text(
            &mut pm,
            "3 SLEEP POSTURES: 1. DONUT CURL  /  2. SUPERMAN SPLOOT  /  3. REM DREAM TWITCH",
            26.0,
            22.0,
            2.0,
            Color::from_rgba8(32, 34, 40, 255),
        );

        let rows: [(&str, SleepVariant, f32, f32); 3] = [
            ("1. DONUT CURL (TAIL WRAPS NOSE)", SleepVariant::Donut, 0.20, -PI * 0.30),
            ("2. SUPERMAN SPLOOT (RELAXED FLAT)", SleepVariant::SupermanSploot, 0.20, -PI * 0.14),
            ("3. REM DREAM TWITCH (PAWS + TAIL)", SleepVariant::DreamTwitch, 0.76, -PI * 0.20),
        ];
        let pets = [
            PetCoat::OrangeCat,
            PetCoat::TabbyCat,
            PetCoat::HuskyDog,
            PetCoat::CorgiDog,
            PetCoat::LaoWuCat,
        ];

        for (ri, &(row_title, variant, phase, yaw)) in rows.iter().enumerate() {
            let y0 = 66.0 + ri as f32 * 200.0;
            fill_rounded_card(&mut pm, 22.0, y0, (w - 44) as f32, 186.0, Color::from_rgba8(247, 248, 250, 255));
            draw_text(&mut pm, row_title, 38.0, y0 + 14.0, 1.7, Color::from_rgba8(54, 58, 68, 255));

            for (ci, &coat) in pets.iter().enumerate() {
                let cx = 140.0 + ci as f32 * 232.0;
                let cy = y0 + 126.0;
                let pose = evaluate_sleep_pose(coat, variant, phase, 0.0);
                render_pet(
                    &mut pm,
                    coat,
                    &pose,
                    yaw,
                    cx,
                    cy,
                    RenderOptions {
                        scale: 48.0,
                        outline_px: 3.2,
                        show_bones: false,
                        time_sec: 0.55,
                    },
                );
                draw_text_centered(
                    &mut pm,
                    coat.label(),
                    cx,
                    y0 + 168.0,
                    1.4,
                    Color::from_rgba8(96, 100, 112, 255),
                );
            }
        }

        let p = out_dir.join("07_sleep_3_variants.png");
        pm.save_png(&p).map_err(|e| format!("save_png: {e}"))?;
        paths.push(p.to_string_lossy().into_owned());
    }

    // ------------------------------------------------------------------
    // Board 8: Hunting Behavior Showcase (Cat Ambush+Pounce vs Dog Pointing+Airborne Sprint)
    // ------------------------------------------------------------------
    {
        let w = 1180u32;
        let h = 560u32;
        let mut pm = Pixmap::new(w, h).ok_or("pixmap alloc")?;
        fill_bg(&mut pm, Color::from_rgba8(236, 236, 238, 255));

        draw_text(
            &mut pm,
            "HUNTING BEHAVIOR: CAT (LOW CROUCH + DILATED PUPILS + POUNCE) vs DOG (POINTER FREEZE + SPRINT)",
            24.0,
            22.0,
            1.75,
            Color::from_rgba8(32, 34, 40, 255),
        );

        let cat_row: [(&str, PetCoat, AnimClip, f32, f32); 4] = [
            ("1. LOW CROUCH + DILATED EYES", PetCoat::TabbyCat, AnimClip::BothPaws, 0.28, -PI * 0.26),
            ("2. PRE-JUMP BUTT WIGGLE", PetCoat::OrangeCat, AnimClip::BothPaws, 0.38, -PI * 0.14),
            ("3. AIRBORNE 4-PAW POUNCE!", PetCoat::TabbyCat, AnimClip::BothPaws, 0.60, -PI * 0.12),
            ("4. LOW HUNTING SPRINT", PetCoat::LaoWuCat, AnimClip::Run, 0.22, -PI * 0.10),
        ];

        let dog_row: [(&str, PetCoat, AnimClip, f32, f32); 4] = [
            ("1. POINTER FREEZE (1 PAW UP)", PetCoat::HuskyDog, AnimClip::BothPaws, 0.30, -PI * 0.12),
            ("2. LASER FOCUS + TAUT TAIL", PetCoat::CorgiDog, AnimClip::BothPaws, 0.30, -PI * 0.24),
            ("3. 4-PAW AIRBORNE SPRINT!", PetCoat::HuskyDog, AnimClip::BothPaws, 0.62, -PI * 0.10),
            ("4. TAUT-TAIL CHASE SPRINT", PetCoat::CorgiDog, AnimClip::Run, 0.22, -PI * 0.10),
        ];

        for (row_idx, (title, items)) in [
            ("CAT HUNTING (LOW GRAVITY, DILATED PUPILS, LOW TREMBLING TAIL, SPLAYED POUNCE)", cat_row),
            ("DOG HUNTING (HEAD FORWARD, SINGLE-PAW POINT FREEZE, AIRBORNE SPRINT, HORIZONTAL TAIL)", dog_row),
        ]
        .iter()
        .enumerate()
        {
            let y0 = 64.0 + row_idx as f32 * 244.0;
            fill_rounded_card(&mut pm, 22.0, y0, (w - 44) as f32, 228.0, Color::from_rgba8(247, 248, 250, 255));
            draw_text(&mut pm, title, 36.0, y0 + 14.0, 1.55, Color::from_rgba8(50, 54, 66, 255));

            for (ci, &(label, coat, clip, ph, yaw)) in items.iter().enumerate() {
                let cx = 160.0 + ci as f32 * 282.0;
                let cy = y0 + 158.0;
                let pose = evaluate_pose(coat, clip, ph);
                render_pet(
                    &mut pm,
                    coat,
                    &pose,
                    yaw,
                    cx,
                    cy,
                    RenderOptions {
                        scale: 52.0,
                        outline_px: 3.3,
                        show_bones: false,
                        time_sec: 0.45,
                    },
                );
                draw_text_centered(
                    &mut pm,
                    label,
                    cx,
                    y0 + 206.0,
                    1.35,
                    Color::from_rgba8(82, 86, 98, 255),
                );
            }
        }

        let p = out_dir.join("08_hunting_cat_vs_dog.png");
        pm.save_png(&p).map_err(|e| format!("save_png: {e}"))?;
        paths.push(p.to_string_lossy().into_owned());
    }

    Ok(paths)
}
