use std::f32::consts::PI;

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

use crate::font::{draw_text_centered, draw_unicode_text_centered, measure_unicode_text};
use crate::math::{Camera, Projected, Vec3};
use crate::pet::{PetCoat, Pose};
use crate::zrender::render_pet_zbuffer;

#[derive(Debug, Clone, Copy)]
pub struct RenderOptions {
    pub scale: f32,
    pub outline_px: f32,
    pub show_bones: bool,
    pub time_sec: f32,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            scale: 48.0,
            outline_px: 3.4,
            show_bones: false,
            time_sec: 0.0,
        }
    }
}

fn xform_body_point(p: Vec3, pivot: Vec3, pose: &Pose) -> Vec3 {
    let mut v = p.sub(pivot);
    if pose.body_roll.abs() > 1e-4 {
        v = v.rot_x(pose.body_roll);
    }
    if pose.body_pitch.abs() > 1e-4 {
        v = v.rot_y(pose.body_pitch);
    }
    v.add(pivot)
}

fn head_local_to_body(local: Vec3, pose: &Pose, pivot: Vec3) -> Vec3 {
    let v = local
        .rot_x(pose.head_roll)
        .rot_y(pose.head_pitch)
        .rot_z(pose.head_yaw)
        .add(pose.head);
    xform_body_point(v, pivot, pose)
}

fn fill_ellipse(pixmap: &mut Pixmap, cx: f32, cy: f32, rx: f32, ry: f32, rot: f32, color: Color) {
    if rx < 0.3 || ry < 0.3 {
        return;
    }
    let mut pb = PathBuilder::new();
    let steps = 20;
    let (sr, cr) = rot.sin_cos();
    for i in 0..steps {
        let a = i as f32 / steps as f32 * 2.0 * PI;
        let lx = a.cos() * rx;
        let ly = a.sin() * ry;
        let px = cx + lx * cr - ly * sr;
        let py = cy + lx * sr + ly * cr;
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

/// Renders one pet onto `dst` centered around `(origin_x, origin_y)` (ground anchor).
pub fn render_pet(
    dst: &mut Pixmap,
    coat: PetCoat,
    pose: &Pose,
    yaw: f32,
    origin_x: f32,
    origin_y: f32,
    opts: RenderOptions,
) {
    let cam = Camera::new(yaw + pose.body_yaw_offset, opts.scale, origin_x, origin_y);
    let pivot = Vec3::new(0.0, 0.0, 0.32);

    let body_pt = |v: Vec3| xform_body_point(v, pivot, pose);

    // ------------------------------------------------------------------
    // PASS 1: Layered Soft Elliptical Ground Shadow
    // ------------------------------------------------------------------
    let shadow_center = if pose.roll_ball_amount > 0.5 {
        cam.project_ground(Vec3::new(0.0, 0.0, 0.0))
    } else {
        let mid_g = body_pt(pose.hips)
            .add(body_pt(pose.chest))
            .add(body_pt(pose.head))
            .scale(1.0 / 3.0);
        cam.project_ground(mid_g)
    };
    let shadow_rx = if pose.roll_ball_amount > 0.5 {
        0.42 * opts.scale
    } else {
        (0.56 + 0.14 * (yaw + pose.body_yaw_offset).cos().abs()) * opts.scale
    };
    let shadow_ry = shadow_rx * 0.42;
    for i in 0..4 {
        let f = 1.16 - i as f32 * 0.12;
        let alpha = 9 + i as u8 * 4;
        fill_ellipse(
            dst,
            shadow_center.x,
            shadow_center.y + opts.scale * 0.04,
            shadow_rx * f,
            shadow_ry * f,
            0.0,
            Color::from_rgba8(24, 22, 26, alpha),
        );
    }

    // ------------------------------------------------------------------
    // PASS 2: 3D Ellipsoid Z-Buffer + 3D Coat/Face Shader + Depth Creases + Sticker Outline
    // ------------------------------------------------------------------
    render_pet_zbuffer(dst, coat, pose, &cam, pivot, opts);

    // ------------------------------------------------------------------
    // PASS 3: Expressive Props & FX (Chinese speech pill, Zzz, hearts, stars, sparks)
    // ------------------------------------------------------------------
    draw_effects(dst, coat, pose, &cam, pivot, opts);

    // ------------------------------------------------------------------
    // PASS 4: Optional Debug Skeleton Overlay ("Show bones")
    // ------------------------------------------------------------------
    if opts.show_bones {
        draw_bones(dst, pose, &cam, pivot, opts.scale);
    }
}

fn draw_effects(
    dst: &mut Pixmap,
    coat: PetCoat,
    pose: &Pose,
    cam: &Camera,
    pivot: Vec3,
    opts: RenderOptions,
) {
    let scale = opts.scale;
    let p_head = cam.project(xform_body_point(pose.head, pivot, pose));

    // Forehead spinning loading indicator (placed high on forehead, clear of eyes!)
    if pose.show_loading > 0.1 {
        let fh = cam.project(head_local_to_body(Vec3::new(0.28, 0.0, 0.22), pose, pivot));
        let r = 0.078 * scale;
        let segs = 8;
        let spin = opts.time_sec * 6.0;
        for i in 0..segs {
            let ang = spin + i as f32 / segs as f32 * 2.0 * PI;
            let alpha = ((i as f32 / segs as f32) * 240.0 * pose.show_loading) as u8;
            let dx = ang.cos() * r;
            let dy = ang.sin() * r;
            fill_ellipse(
                dst,
                fh.x + dx,
                fh.y + dy,
                (0.020 * scale).max(1.2),
                (0.020 * scale).max(1.2),
                0.0,
                Color::from_rgba8(255, 255, 255, alpha),
            );
        }
    }

    // Roll motion lines around curled rolling pet
    if pose.roll_ball_amount > 0.5 {
        let pc = cam.project(xform_body_point(pose.waist, pivot, pose));
        let stroke = Stroke {
            width: (0.028 * scale).max(1.3),
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(115, 118, 130, 175));
        paint.anti_alias = true;
        for (start_deg, span_deg, rad) in [(-145.0_f32, 65.0_f32, 0.62_f32), (35.0, 65.0, 0.62)] {
            let mut pb = PathBuilder::new();
            let steps = 8;
            for s in 0..=steps {
                let a = (start_deg + span_deg * (s as f32 / steps as f32)).to_radians();
                let x = pc.x + a.cos() * rad * scale;
                let y = pc.y + a.sin() * rad * scale;
                if s == 0 {
                    pb.move_to(x, y);
                } else {
                    pb.line_to(x, y);
                }
            }
            if let Some(path) = pb.finish() {
                dst.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
    }

    // Sleep Zzz
    if pose.show_zzz > 0.1 {
        let phase = (opts.time_sec * 0.7).fract();
        for i in 0..3 {
            let u = (phase + i as f32 * 0.33).fract();
            let zx = p_head.x + (0.20 + u * 0.24) * scale;
            let zy = p_head.y - (0.30 + u * 0.44) * scale;
            let sz = (0.032 + u * 0.022) * scale;
            let a = (((1.0 - u) * 220.0 * pose.show_zzz).clamp(0.0, 255.0)) as u8;
            draw_text_centered(dst, "Z", zx, zy, sz.max(1.0), Color::from_rgba8(90, 96, 110, a));
        }
    }

    // Crisp high-legibility Chinese comic speech pill ("喵!" / "汪!" / "老吴!") floated clearly above ears
    if pose.show_speech > 0.06 {
        let text = coat.speech_text();
        let vis = pose.show_speech.clamp(0.0, 1.0);
        let alpha = (vis * 255.0) as u8;
        let px_h = ((0.54 * scale).round() as i32).clamp(20, 42);
        let (tw, th) = measure_unicode_text(text, px_h);
        let pad_x = (px_h as f32 * 0.62).max(14.0);
        let pad_y = (px_h as f32 * 0.34).max(7.5);
        let bw = (tw + pad_x * 2.0).max(58.0);
        let bh = (th + pad_y * 2.0).max(32.0);
        let bx = p_head.x.clamp(bw * 0.5 + 8.0, dst.width() as f32 - bw * 0.5 - 8.0);
        let by = (p_head.y - 0.96 * scale - bh * 0.42).max(bh * 0.5 + 6.0);

        let r = bh * 0.48;
        let draw_pill =
            |target: &mut Pixmap, cx: f32, cy: f32, pw: f32, ph: f32, rad: f32, col: Color| {
                let x0 = cx - pw * 0.5;
                let y0 = cy - ph * 0.5;
                let x1 = cx + pw * 0.5;
                let y1 = cy + ph * 0.5;
                let rr = rad.min(pw * 0.5).min(ph * 0.5);
                let mut pb = PathBuilder::new();
                pb.move_to(x0 + rr, y0);
                pb.line_to(x1 - rr, y0);
                pb.quad_to(x1, y0, x1, y0 + rr);
                pb.line_to(x1, y1 - rr);
                pb.quad_to(x1, y1, x1 - rr, y1);
                pb.line_to(x0 + rr, y1);
                pb.quad_to(x0, y1, x0, y1 - rr);
                pb.line_to(x0, y0 + rr);
                pb.quad_to(x0, y0, x0 + rr, y0);
                pb.close();
                if let Some(path) = pb.finish() {
                    let mut paint = Paint::default();
                    paint.set_color(col);
                    paint.anti_alias = true;
                    target.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
                }
            };

        draw_pill(
            dst,
            bx,
            by + 2.2,
            bw + 4.0,
            bh + 4.0,
            r + 2.0,
            Color::from_rgba8(0, 0, 0, (44.0 * vis) as u8),
        );

        let tail_tip_x = (bx + (p_head.x - bx) * 0.35).clamp(bx - bw * 0.25, bx + bw * 0.25);
        let tail_tip_y = by + bh * 0.5 + 8.5;
        let mut tpb_out = PathBuilder::new();
        tpb_out.move_to(tail_tip_x - 7.5, by + bh * 0.32);
        tpb_out.line_to(tail_tip_x, tail_tip_y + 2.2);
        tpb_out.line_to(tail_tip_x + 7.5, by + bh * 0.32);
        tpb_out.close();
        if let Some(tp) = tpb_out.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(24, 26, 32, alpha));
            paint.anti_alias = true;
            dst.fill_path(&tp, &paint, FillRule::Winding, Transform::identity(), None);
        }

        draw_pill(
            dst,
            bx,
            by,
            bw + 4.2,
            bh + 4.2,
            r + 2.1,
            Color::from_rgba8(24, 26, 32, alpha),
        );
        draw_pill(dst, bx, by, bw, bh, r, Color::from_rgba8(255, 255, 255, alpha));

        let mut tpb_in = PathBuilder::new();
        tpb_in.move_to(tail_tip_x - 5.2, by + bh * 0.34);
        tpb_in.line_to(tail_tip_x, tail_tip_y - 0.6);
        tpb_in.line_to(tail_tip_x + 5.2, by + bh * 0.34);
        tpb_in.close();
        if let Some(tp) = tpb_in.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(255, 255, 255, alpha));
            paint.anti_alias = true;
            dst.fill_path(&tp, &paint, FillRule::Winding, Transform::identity(), None);
        }

        draw_unicode_text_centered(dst, text, bx, by, px_h, 20, 22, 28, vis);
    }

    // Golden floating hearts + purr wiggle lines
    if pose.show_hearts > 0.1 {
        for (idx, (ox, oy, sz)) in [(-0.46_f32, -0.42_f32, 0.09_f32), (0.44, -0.54, 0.11)]
            .iter()
            .enumerate()
        {
            let bob = (opts.time_sec * 4.0 + idx as f32 * 2.0).sin() * 0.05 * scale;
            draw_heart(
                dst,
                p_head.x + ox * scale,
                p_head.y + oy * scale + bob,
                sz * scale * pose.show_hearts,
                Color::from_rgba8(246, 192, 54, 245),
            );
        }
    }
    if pose.purr_lines > 0.1 {
        let stroke = Stroke {
            width: (0.025 * scale).max(1.2),
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(110, 110, 118, 170));
        paint.anti_alias = true;
        for side in [-1.0_f32, 1.0] {
            for ring in [0.58_f32, 0.68] {
                let mut pb = PathBuilder::new();
                let x0 = p_head.x + side * ring * scale;
                pb.move_to(x0, p_head.y + 0.02 * scale);
                pb.quad_to(
                    x0 + side * 0.08 * scale,
                    p_head.y + 0.22 * scale,
                    x0,
                    p_head.y + 0.42 * scale,
                );
                if let Some(p) = pb.finish() {
                    dst.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
                }
            }
        }
    }

    // Dizzy stars (Spin & Fall)
    if pose.show_stars > 0.1 {
        for i in 0..3 {
            let ang = opts.time_sec * 5.0 + i as f32 * (2.0 * PI / 3.0);
            let sx = p_head.x + ang.cos() * 0.36 * scale;
            let sy = p_head.y - 0.38 * scale + ang.sin() * 0.14 * scale;
            draw_star(
                dst,
                sx,
                sy,
                0.085 * scale * pose.show_stars,
                Color::from_rgba8(246, 196, 52, 245),
            );
        }
    }

    // Paw-swat crisp impact lines (with white halo so they read cleanly on dark wallpapers too!)
    if let Some((paw3, strength)) = pose.paw_impact {
        let pp = cam.project(xform_body_point(paw3, pivot, pose));
        let mut white_paint = Paint::default();
        white_paint.set_color(Color::from_rgba8(255, 255, 255, (230.0 * strength) as u8));
        white_paint.anti_alias = true;
        let white_stroke = Stroke {
            width: (0.056 * scale).max(2.6),
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(54, 54, 62, (235.0 * strength) as u8));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: (0.026 * scale).max(1.3),
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        for a_deg in [-65.0_f32, -25.0, 15.0, 55.0] {
            let a = a_deg.to_radians();
            let mut pb = PathBuilder::new();
            pb.move_to(pp.x + a.cos() * 0.14 * scale, pp.y + a.sin() * 0.14 * scale);
            pb.line_to(pp.x + a.cos() * 0.29 * scale, pp.y + a.sin() * 0.29 * scale);
            if let Some(path) = pb.finish() {
                dst.stroke_path(&path, &white_paint, &white_stroke, Transform::identity(), None);
                dst.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
    }

    // Organic typing tap / Enter-slam crisp micro-sparks
    if let Some((spark3, strength, is_enter)) = pose.typing_spark {
        let sp = cam.project(xform_body_point(spark3, pivot, pose));
        if is_enter {
            draw_star(
                dst,
                sp.x,
                sp.y - 0.12 * scale,
                (0.11 * scale * strength).max(2.5),
                Color::from_rgba8(248, 196, 52, (240.0 * strength) as u8),
            );
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(248, 184, 48, (210.0 * strength) as u8));
            paint.anti_alias = true;
            let stroke = Stroke {
                width: (0.032 * scale).max(1.5),
                line_cap: LineCap::Round,
                ..Stroke::default()
            };
            for a_deg in [-135.0_f32, -90.0, -45.0, 0.0, 180.0] {
                let a = a_deg.to_radians();
                let mut pb = PathBuilder::new();
                pb.move_to(sp.x + a.cos() * 0.16 * scale, sp.y + a.sin() * 0.16 * scale);
                pb.line_to(sp.x + a.cos() * 0.30 * scale, sp.y + a.sin() * 0.30 * scale);
                if let Some(path) = pb.finish() {
                    dst.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
        } else {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(96, 108, 128, (185.0 * strength) as u8));
            paint.anti_alias = true;
            let stroke = Stroke {
                width: (0.026 * scale).max(1.3),
                line_cap: LineCap::Round,
                ..Stroke::default()
            };
            for a_deg in [-75.0_f32, -25.0, 25.0] {
                let a = a_deg.to_radians();
                let mut pb = PathBuilder::new();
                pb.move_to(sp.x + a.cos() * 0.10 * scale, sp.y + a.sin() * 0.10 * scale);
                pb.line_to(sp.x + a.cos() * 0.22 * scale, sp.y + a.sin() * 0.22 * scale);
                if let Some(path) = pb.finish() {
                    dst.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
        }
    }
}

fn draw_heart(dst: &mut Pixmap, cx: f32, cy: f32, r: f32, color: Color) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy + r * 0.9);
    pb.cubic_to(
        cx - r * 1.4,
        cy + r * 0.1,
        cx - r * 1.1,
        cy - r * 1.0,
        cx,
        cy - r * 0.25,
    );
    pb.cubic_to(
        cx + r * 1.1,
        cy - r * 1.0,
        cx + r * 1.4,
        cy + r * 0.1,
        cx,
        cy + r * 0.9,
    );
    pb.close();
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        dst.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn draw_star(dst: &mut Pixmap, cx: f32, cy: f32, r: f32, color: Color) {
    let mut pb = PathBuilder::new();
    for i in 0..10 {
        let ang = -PI * 0.5 + i as f32 * PI / 5.0;
        let rr = if i % 2 == 0 { r } else { r * 0.44 };
        let px = cx + ang.cos() * rr;
        let py = cy + ang.sin() * rr;
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    pb.close();
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        dst.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn draw_bones(dst: &mut Pixmap, pose: &Pose, cam: &Camera, pivot: Vec3, scale: f32) {
    let pt = |v: Vec3| cam.project(xform_body_point(v, pivot, pose));
    let mut line = |a: Projected, b: Projected, col: Color| {
        let mut pb = PathBuilder::new();
        pb.move_to(a.x, a.y);
        pb.line_to(b.x, b.y);
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(col);
            paint.anti_alias = true;
            let stroke = Stroke {
                width: (0.032 * scale).max(1.5),
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            dst.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
        fill_ellipse(dst, a.x, a.y, 0.045 * scale, 0.045 * scale, 0.0, Color::WHITE);
        fill_ellipse(dst, b.x, b.y, 0.045 * scale, 0.045 * scale, 0.0, Color::WHITE);
    };

    let spine = [
        pt(pose.hips),
        pt(pose.waist),
        pt(pose.chest),
        pt(pose.neck),
        pt(pose.head),
    ];
    for w in spine.windows(2) {
        line(w[0], w[1], Color::from_rgba8(82, 212, 168, 255));
    }
    let leg_cols = [
        Color::from_rgba8(244, 168, 56, 255),
        Color::from_rgba8(240, 108, 128, 255),
        Color::from_rgba8(96, 178, 252, 255),
        Color::from_rgba8(186, 134, 252, 255),
    ];
    for (i, leg) in pose.legs.iter().enumerate() {
        let a = pt(leg.root);
        let b = pt(leg.mid);
        let c = pt(leg.paw);
        line(a, b, leg_cols[i]);
        line(b, c, leg_cols[i]);
    }
    for i in 0..5 {
        line(
            pt(pose.tail[i]),
            pt(pose.tail[i + 1]),
            Color::from_rgba8(168, 126, 250, 255),
        );
    }
}
