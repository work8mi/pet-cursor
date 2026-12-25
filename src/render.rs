use std::f32::consts::PI;

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

use crate::font::{draw_text_centered, draw_unicode_text_centered, measure_unicode_text};
use crate::math::{Camera, Projected, Vec3};
use crate::pet::{CoatPalette, EyeStyle, PetCoat, PetSpecies, Pose, Rgb};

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

fn color_rgb(c: Rgb, alpha: u8) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, alpha)
}

fn shade_rgb(c: Rgb, factor: f32) -> Rgb {
    Rgb::new(
        ((c.r as f32 * factor).clamp(0.0, 255.0)) as u8,
        ((c.g as f32 * factor).clamp(0.0, 255.0)) as u8,
        ((c.b as f32 * factor).clamp(0.0, 255.0)) as u8,
    )
}

#[derive(Clone)]
enum Prim {
    Capsule {
        a: Projected,
        b: Projected,
        ra: f32,
        rb: f32,
        color: Rgb,
        depth: f32,
    },
    Circle {
        c: Projected,
        r: f32,
        color: Rgb,
        depth: f32,
    },
    Poly {
        pts: Vec<(f32, f32)>,
        color: Rgb,
        depth: f32,
    },
}

impl Prim {
    fn depth(&self) -> f32 {
        match self {
            Prim::Capsule { depth, .. } => *depth,
            Prim::Circle { depth, .. } => *depth,
            Prim::Poly { depth, .. } => *depth,
        }
    }
}

fn capsule_path(ax: f32, ay: f32, ra: f32, bx: f32, by: f32, rb: f32) -> Option<Path> {
    let dx = bx - ax;
    let dy = by - ay;
    let d = (dx * dx + dy * dy).sqrt();
    if d < 1e-3 || d + rb <= ra || d + ra <= rb {
        let (cx, cy, r) = if ra >= rb { (ax, ay, ra) } else { (bx, by, rb) };
        return PathBuilder::from_circle(cx, cy, r.max(0.5));
    }

    let base_angle = dy.atan2(dx);
    let cos_off = ((ra - rb) / d).clamp(-0.999, 0.999);
    let off = cos_off.acos();

    let a1 = base_angle + off;
    let a2 = base_angle - off;

    let mut pb = PathBuilder::new();
    // Arc around A from a1 to a2 (going through the back of A)
    let steps = 12;
    let mut start = a1;
    let mut end = a2;
    if end < start {
        end += 2.0 * PI;
    }
    for i in 0..=steps {
        let ang = start + (end - start) * (i as f32 / steps as f32);
        let px = ax + ang.cos() * ra;
        let py = ay + ang.sin() * ra;
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    // Arc around B from a2 to a1 (front of B)
    start = a2;
    end = a1;
    if end < start {
        end += 2.0 * PI;
    }
    for i in 0..=steps {
        let ang = start + (end - start) * (i as f32 / steps as f32);
        let px = bx + ang.cos() * rb;
        let py = by + ang.sin() * rb;
        pb.line_to(px, py);
    }
    pb.close();
    pb.finish()
}

fn fill_prim(pixmap: &mut Pixmap, prim: &Prim, override_color: Option<Color>) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    match prim {
        Prim::Capsule { a, b, ra, rb, color, .. } => {
            paint.set_color(override_color.unwrap_or_else(|| color_rgb(*color, 255)));
            if let Some(path) = capsule_path(a.x, a.y, *ra, b.x, b.y, *rb) {
                pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        Prim::Circle { c, r, color, .. } => {
            paint.set_color(override_color.unwrap_or_else(|| color_rgb(*color, 255)));
            if let Some(path) = PathBuilder::from_circle(c.x, c.y, (*r).max(0.5)) {
                pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        Prim::Poly { pts, color, .. } => {
            if pts.len() < 3 {
                return;
            }
            paint.set_color(override_color.unwrap_or_else(|| color_rgb(*color, 255)));
            let mut pb = PathBuilder::new();
            pb.move_to(pts[0].0, pts[0].1);
            for &(x, y) in &pts[1..] {
                pb.line_to(x, y);
            }
            pb.close();
            if let Some(path) = pb.finish() {
                pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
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

fn head_dir_to_body(dir: Vec3, pose: &Pose) -> Vec3 {
    let mut v = dir
        .rot_x(pose.head_roll)
        .rot_y(pose.head_pitch)
        .rot_z(pose.head_yaw);
    if pose.body_roll.abs() > 1e-4 {
        v = v.rot_x(pose.body_roll);
    }
    if pose.body_pitch.abs() > 1e-4 {
        v = v.rot_y(pose.body_pitch);
    }
    v.norm()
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
    let w = dst.width();
    let h = dst.height();
    let pal = coat.palette();
    let prop = coat.proportions();
    let species = coat.species();
    let cam = Camera::new(yaw + pose.body_yaw_offset, opts.scale, origin_x, origin_y);
    let pivot = Vec3::new(0.0, 0.0, 0.32);

    let body_pt = |v: Vec3| xform_body_point(v, pivot, pose);

    // ------------------------------------------------------------------
    // PASS 1: Soft elliptical ground shadow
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
        0.64 * opts.scale
    };
    let shadow_ry = shadow_rx * 0.44;
    fill_ellipse(
        dst,
        shadow_center.x,
        shadow_center.y + opts.scale * 0.04,
        shadow_rx * 1.08,
        shadow_ry * 1.12,
        0.0,
        Color::from_rgba8(0, 0, 0, 18),
    );
    fill_ellipse(
        dst,
        shadow_center.x,
        shadow_center.y + opts.scale * 0.04,
        shadow_rx * 0.82,
        shadow_ry * 0.80,
        0.0,
        Color::from_rgba8(0, 0, 0, 26),
    );

    // ------------------------------------------------------------------
    // Collect 3D geometry primitives
    // ------------------------------------------------------------------
    let mut prims: Vec<Prim> = Vec::with_capacity(48);

    if pose.roll_ball_amount > 0.5 {
        // Curled fuzzy rolling ball with tucked ear/tail silhouette bumps!
        let center = cam.project(body_pt(pose.waist));
        let r = 0.42 * opts.scale;
        prims.push(Prim::Circle {
            c: center,
            r,
            color: pal.primary,
            depth: center.depth,
        });
        // Asymmetric curled silhouette bumps (tucked ears + tucked rump/tail) so it reads as a rolling pet
        let ear_ang = pose.roll_spin_angle;
        let e1 = cam.project(Vec3::new(
            ear_ang.cos() * 0.38,
            0.14,
            0.36 + ear_ang.sin() * 0.38,
        ));
        let e2 = cam.project(Vec3::new(
            ear_ang.cos() * 0.38,
            -0.14,
            0.36 + ear_ang.sin() * 0.38,
        ));
        prims.push(Prim::Circle {
            c: e1,
            r: 0.14 * opts.scale,
            color: pal.ear_outer,
            depth: e1.depth - 0.02,
        });
        prims.push(Prim::Circle {
            c: e2,
            r: 0.14 * opts.scale,
            color: pal.ear_outer,
            depth: e2.depth - 0.02,
        });
        let tail_ang = pose.roll_spin_angle + PI;
        let t_bump = cam.project(Vec3::new(
            tail_ang.cos() * 0.40,
            0.0,
            0.36 + tail_ang.sin() * 0.40,
        ));
        prims.push(Prim::Circle {
            c: t_bump,
            r: 0.13 * opts.scale,
            color: if pal.has_light_tail_tip { pal.secondary } else { pal.primary },
            depth: t_bump.depth - 0.02,
        });
        // Inner swirl stripe/belly patch
        let belly_ang = pose.roll_spin_angle + PI * 0.55;
        let b_pt = cam.project(Vec3::new(
            belly_ang.cos() * 0.18,
            0.0,
            0.36 + belly_ang.sin() * 0.18,
        ));
        prims.push(Prim::Circle {
            c: b_pt,
            r: 0.15 * opts.scale,
            color: if pal.has_light_muzzle {
                pal.secondary
            } else {
                shade_rgb(pal.primary, 1.35)
            },
            depth: b_pt.depth - 0.05,
        });
    } else {
        let hips = body_pt(pose.hips);
        let waist = body_pt(pose.waist);
        let chest = body_pt(pose.chest);
        let neck = body_pt(pose.neck);
        let head = body_pt(pose.head);

        let p_hips = cam.project(hips);
        let p_waist = cam.project(waist);
        let p_chest = cam.project(chest);
        let p_neck = cam.project(neck);
        let p_head = cam.project(head);

        // Spine body capsules
        prims.push(Prim::Capsule {
            a: p_hips,
            b: p_waist,
            ra: prop.hip_r * opts.scale,
            rb: prop.waist_r * opts.scale,
            color: pal.primary,
            depth: (p_hips.depth + p_waist.depth) * 0.5,
        });
        prims.push(Prim::Capsule {
            a: p_waist,
            b: p_chest,
            ra: prop.waist_r * opts.scale,
            rb: prop.chest_r * opts.scale,
            color: pal.primary,
            depth: (p_waist.depth + p_chest.depth) * 0.5,
        });
        prims.push(Prim::Capsule {
            a: p_chest,
            b: p_neck,
            ra: prop.chest_r * 0.88 * opts.scale,
            rb: prop.head_r * 0.66 * opts.scale,
            color: pal.primary,
            depth: (p_chest.depth + p_neck.depth) * 0.5,
        });

        // Body-frame outward normals for true 3D backface culling (prevents front/back color bleed!)
        let body_dir = |d: Vec3| {
            let mut v = d;
            if pose.body_roll.abs() > 1e-4 {
                v = v.rot_x(pose.body_roll);
            }
            if pose.body_pitch.abs() > 1e-4 {
                v = v.rot_y(pose.body_pitch);
            }
            v.norm()
        };
        let body_front_vis = cam.facing_camera(body_dir(Vec3::new(1.0, 0.0, -0.10)));
        let body_back_vis = cam.facing_camera(body_dir(Vec3::new(-1.0, 0.0, -0.10)));
        let body_up_vis = cam.facing_camera(body_dir(Vec3::new(0.0, 0.0, 1.0)));

        // Soft cream/white chest & belly fluff (only visible from front / side — NEVER bleeds through back!)
        if pal.has_light_muzzle {
            if body_front_vis > -0.22 {
                let belly_a = cam.project(hips.add(Vec3::new(0.10, 0.0, -0.14)));
                let belly_b = cam.project(chest.add(Vec3::new(0.16, 0.0, -0.09)));
                let ruff_mul = if pal.corgi_blaze || pal.husky_mask { 1.15 } else { 1.0 };
                let belly_bias = if body_front_vis > 0.15 { -0.03 } else { 0.01 };
                prims.push(Prim::Capsule {
                    a: belly_a,
                    b: belly_b,
                    ra: prop.waist_r * 0.44 * ruff_mul * opts.scale,
                    rb: prop.chest_r * 0.58 * ruff_mul * opts.scale,
                    color: pal.secondary,
                    depth: (belly_a.depth + belly_b.depth) * 0.5 + belly_bias,
                });
            }
            // Corgi's iconic snow-white front chest ruff (front/side only!) & cream peach-butt (back/side only!)
            if pal.corgi_blaze {
                if body_front_vis > 0.02 {
                    let ruff = cam.project(chest.add(Vec3::new(0.20, 0.0, 0.01)));
                    prims.push(Prim::Circle {
                        c: ruff,
                        r: prop.chest_r * 0.72 * opts.scale,
                        color: pal.secondary,
                        depth: ruff.depth - 0.03,
                    });
                }
                if body_back_vis > -0.12 {
                    let peach = cam.project(hips.add(Vec3::new(-0.18, 0.0, -0.04)));
                    prims.push(Prim::Circle {
                        c: peach,
                        r: prop.hip_r * 0.62 * opts.scale,
                        color: pal.secondary,
                        depth: peach.depth - 0.02,
                    });
                }
            }
        }

        // Tabby back stripes for Orange Cat & Li Hua Cat, OR iconic cow patches for Lao Wu Cat (upper back only!)
        if body_up_vis > 0.05 {
            if pal.laowu_markings {
                let cow_black = Rgb::new(24, 24, 28);
                // Iconic shoulder cow patch (near neck/upper back)
                let p_sh = cam.project(chest.add(Vec3::new(-0.04, 0.02, prop.chest_r * 0.56)));
                prims.push(Prim::Circle {
                    c: p_sh,
                    r: 0.145 * opts.scale,
                    color: cow_black,
                    depth: p_sh.depth - 0.05,
                });
                // Iconic big rounded black hip/rump patch (matches the Lao Wu meme photo!)
                let p_hip_a = cam.project(hips.add(Vec3::new(0.06, -0.05, prop.hip_r * 0.48)));
                let p_hip_b = cam.project(hips.add(Vec3::new(-0.06, -0.04, prop.hip_r * 0.44)));
                prims.push(Prim::Capsule {
                    a: p_hip_a,
                    b: p_hip_b,
                    ra: 0.155 * opts.scale,
                    rb: 0.145 * opts.scale,
                    color: cow_black,
                    depth: (p_hip_a.depth + p_hip_b.depth) * 0.5 - 0.05,
                });
            } else if let Some(stripe_col) = pal.stripe {
                let stripe_r = if coat == PetCoat::TabbyCat { 0.056 } else { 0.048 };
                for frac in [0.18_f32, 0.44, 0.70, 0.90] {
                    let s_pos = hips.lerp(chest, frac).add(Vec3::new(0.0, 0.0, prop.waist_r * 0.52));
                    let s_l = cam.project(s_pos.add(Vec3::new(0.0, 0.14, -0.06)));
                    let s_r = cam.project(s_pos.add(Vec3::new(0.0, -0.14, -0.06)));
                    prims.push(Prim::Capsule {
                        a: s_l,
                        b: s_r,
                        ra: stripe_r * opts.scale,
                        rb: stripe_r * opts.scale,
                        color: stripe_col,
                        depth: (s_l.depth + s_r.depth) * 0.5 - 0.06,
                    });
                }
            }
        }

        // Collar for Dogs (front-facing depth-accurate so tag/collar never poke through the back of neck!)
        if let Some(collar_col) = pal.collar {
            if body_front_vis > -0.15 {
                let col_pos = chest.lerp(neck, 0.58);
                let col_a = cam.project(col_pos.add(Vec3::new(0.08, 0.13, -0.01)));
                let col_b = cam.project(col_pos.add(Vec3::new(0.08, -0.13, -0.01)));
                prims.push(Prim::Capsule {
                    a: col_a,
                    b: col_b,
                    ra: 0.058 * opts.scale,
                    rb: 0.058 * opts.scale,
                    color: collar_col,
                    depth: (col_a.depth + col_b.depth) * 0.5 - 0.04,
                });
                if body_front_vis > 0.10 {
                    // Little gold collar tag at front
                    let tag = cam.project(col_pos.add(Vec3::new(0.18, 0.0, -0.06)));
                    prims.push(Prim::Circle {
                        c: tag,
                        r: 0.050 * opts.scale,
                        color: Rgb::new(248, 206, 74),
                        depth: tag.depth - 0.05,
                    });
                }
            }
        }

        // 4 Articulated Legs
        for leg in &pose.legs {
            let r_pt = cam.project(body_pt(leg.root));
            let m_pt = cam.project(body_pt(leg.mid));
            let p_pt = cam.project(body_pt(leg.paw));
            // Slight depth shading so far legs separate subtly on colored coats
            let far_factor = if m_pt.depth > p_waist.depth + 0.05 { 0.90 } else { 1.0 };
            let upper_col = shade_rgb(pal.primary, far_factor);
            let paw_col = if pal.has_light_paws {
                shade_rgb(pal.secondary, far_factor)
            } else {
                upper_col
            };
            prims.push(Prim::Capsule {
                a: r_pt,
                b: m_pt,
                ra: prop.leg_r_top * opts.scale,
                rb: prop.leg_r_top * 0.86 * opts.scale,
                color: upper_col,
                depth: (r_pt.depth + m_pt.depth) * 0.5,
            });
            prims.push(Prim::Capsule {
                a: m_pt,
                b: p_pt,
                ra: prop.leg_r_top * 0.84 * opts.scale,
                rb: prop.leg_r_paw * opts.scale,
                color: upper_col,
                depth: (m_pt.depth + p_pt.depth) * 0.5,
            });
            prims.push(Prim::Circle {
                c: p_pt,
                r: prop.leg_r_paw * 1.04 * opts.scale,
                color: paw_col,
                depth: p_pt.depth - 0.01,
            });
        }

        // 5-Segment Expressive Tail (or adorable plump Corgi peach nub!)
        if prop.short_nub_tail {
            let pa = cam.project(body_pt(pose.tail[0]));
            let pb = cam.project(body_pt(pose.tail[4]));
            prims.push(Prim::Capsule {
                a: pa,
                b: pb,
                ra: prop.tail_r_base * opts.scale,
                rb: prop.tail_r_tip * opts.scale,
                color: pal.secondary,
                depth: (pa.depth + pb.depth) * 0.5,
            });
        } else {
            for i in 0..5 {
                let a3 = body_pt(pose.tail[i]);
                let b3 = body_pt(pose.tail[i + 1]);
                let pa = cam.project(a3);
                let pb = cam.project(b3);
                let fa = i as f32 / 5.0;
                let fb = (i + 1) as f32 / 5.0;
                let ra = (prop.tail_r_base * (1.0 - fa) + prop.tail_r_tip * fa) * opts.scale;
                let rb = (prop.tail_r_base * (1.0 - fb) + prop.tail_r_tip * fb) * opts.scale;
                let seg_col = if pal.laowu_markings {
                    // Lao Wu Cat's sleek jet-black tail
                    Rgb::new(24, 24, 28)
                } else if i == 4 && pal.has_light_tail_tip {
                    pal.secondary
                } else if i == 4 && coat == PetCoat::TabbyCat {
                    // Li Hua cat's iconic charcoal-black tail tip!
                    pal.stripe.unwrap_or(pal.primary)
                } else if let Some(st) = pal.stripe {
                    if i % 2 == 1 { st } else { pal.primary }
                } else {
                    pal.primary
                };
                prims.push(Prim::Capsule {
                    a: pa,
                    b: pb,
                    ra,
                    rb,
                    color: seg_col,
                    depth: (pa.depth + pb.depth) * 0.5,
                });
            }
        }

        // Head Sphere + Iconic Species Face Mask / Cheeks (with 3D backface culling!)
        let head_fwd_vis = cam.facing_camera(head_dir_to_body(Vec3::new(1.0, 0.0, 0.0), pose));
        prims.push(Prim::Circle {
            c: p_head,
            r: prop.head_r * opts.scale,
            color: pal.primary,
            depth: p_head.depth,
        });
        for side in [-1.0_f32, 1.0] {
            let cheek_vis =
                cam.facing_camera(head_dir_to_body(Vec3::new(0.65, side * 0.72, -0.15), pose));
            let is_light_cheek = pal.husky_mask || pal.corgi_blaze;
            // Only draw contrasting white cheeks when that cheek clearly faces camera (never peeks on back-3/4!)
            if !is_light_cheek || (cheek_vis > 0.24 && head_fwd_vis > -0.22) {
                let cheek = cam.project(head_local_to_body(
                    Vec3::new(0.08, side * 0.12, -0.05),
                    pose,
                    pivot,
                ));
                let cheek_col = if is_light_cheek {
                    pal.secondary
                } else {
                    pal.primary
                };
                let cheek_r = if pal.husky_mask {
                    prop.head_r * 0.76
                } else {
                    prop.head_r * 0.70
                };
                prims.push(Prim::Circle {
                    c: cheek,
                    r: cheek_r * opts.scale,
                    color: cheek_col,
                    depth: cheek.depth + if is_light_cheek && cheek_vis > 0.15 { -0.015 } else { 0.01 },
                });
            }
        }
        // Husky iconic white face mask around eyes & forehead "three-flame" accent (front-facing only!)
        if pal.husky_mask {
            for side in [-1.0_f32, 1.0] {
                let side_vis =
                    cam.facing_camera(head_dir_to_body(Vec3::new(0.85, side * 0.45, 0.05), pose));
                if side_vis > 0.02 {
                    let mask_eye = cam.project(head_local_to_body(
                        Vec3::new(prop.head_r * 0.62, side * prop.head_r * 0.36, prop.head_r * 0.06),
                        pose,
                        pivot,
                    ));
                    prims.push(Prim::Circle {
                        c: mask_eye,
                        r: prop.head_r * 0.44 * opts.scale,
                        color: pal.secondary,
                        depth: mask_eye.depth - 0.04,
                    });
                }
            }
            if head_fwd_vis > 0.05 {
                // Dark widow's-peak cap between Husky's eyes
                let peak_top = cam.project(head_local_to_body(
                    Vec3::new(prop.head_r * 0.56, 0.0, prop.head_r * 0.58),
                    pose,
                    pivot,
                ));
                let peak_mid = cam.project(head_local_to_body(
                    Vec3::new(prop.head_r * 0.76, 0.0, prop.head_r * 0.18),
                    pose,
                    pivot,
                ));
                prims.push(Prim::Capsule {
                    a: peak_top,
                    b: peak_mid,
                    ra: 0.085 * opts.scale,
                    rb: 0.042 * opts.scale,
                    color: pal.primary,
                    depth: peak_mid.depth - 0.05,
                });
            }
        }
        // Corgi iconic snow-white vertical nose-to-forehead blaze (front-facing only!)
        if pal.corgi_blaze && head_fwd_vis > 0.05 {
            let bl_a = cam.project(head_local_to_body(
                Vec3::new(prop.head_r * 0.78, 0.0, -0.02),
                pose,
                pivot,
            ));
            let bl_b = cam.project(head_local_to_body(
                Vec3::new(prop.head_r * 0.68, 0.0, prop.head_r * 0.58),
                pose,
                pivot,
            ));
            prims.push(Prim::Capsule {
                a: bl_a,
                b: bl_b,
                ra: 0.068 * opts.scale,
                rb: 0.040 * opts.scale,
                color: pal.secondary,
                depth: bl_a.depth - 0.05,
            });
        }
        // Lao Wu Cat iconic symmetrical black "middle-part bangs" (中分黑刘海!) framing the white forehead
        if pal.laowu_markings {
            let bang_col = Rgb::new(24, 24, 28);
            for side in [-1.0_f32, 1.0] {
                let b_top = cam.project(head_local_to_body(
                    Vec3::new(prop.head_r * 0.25, side * prop.head_r * 0.36, prop.head_r * 0.76),
                    pose,
                    pivot,
                ));
                let b_side = cam.project(head_local_to_body(
                    Vec3::new(prop.head_r * 0.42, side * prop.head_r * 0.78, prop.head_r * 0.24),
                    pose,
                    pivot,
                ));
                prims.push(Prim::Capsule {
                    a: b_top,
                    b: b_side,
                    ra: 0.135 * opts.scale,
                    rb: 0.115 * opts.scale,
                    color: bang_col,
                    depth: (b_top.depth + b_side.depth) * 0.5 - 0.03,
                });
            }
        }

        // Snout / Muzzle (true 3D depth so it never bleeds through the back of the head!)
        let snout_tip = head_local_to_body(Vec3::new(prop.snout_len + 0.14, 0.0, -0.06), pose, pivot);
        let snout_base = head_local_to_body(Vec3::new(0.10, 0.0, -0.05), pose, pivot);
        let ps_a = cam.project(snout_base);
        let ps_b = cam.project(snout_tip);
        let snout_bias = if head_fwd_vis > 0.05 { -0.02 } else { 0.02 };
        if species == PetSpecies::Dog {
            prims.push(Prim::Capsule {
                a: ps_a,
                b: ps_b,
                ra: prop.snout_r * 1.05 * opts.scale,
                rb: prop.snout_r * 0.86 * opts.scale,
                color: pal.secondary,
                depth: (ps_a.depth + ps_b.depth) * 0.5 + snout_bias,
            });
        } else if pal.has_light_muzzle && head_fwd_vis > -0.15 {
            prims.push(Prim::Circle {
                c: ps_b,
                r: prop.snout_r * 0.82 * opts.scale,
                color: pal.secondary,
                depth: ps_b.depth + snout_bias,
            });
        }

        // Ears (Pointed triangular for Cat/Shiba vs Cute floppy rounded lobes for Brown Pup!)
        for side in [-1.0_f32, 1.0] {
            let twitch = if side > 0.0 { pose.ear_twitch * 0.18 } else { 0.0 };
            if prop.floppy_ears {
                // Floppy dog ears: soft rounded drooping lobes hanging beside head
                let ear_root = head_local_to_body(
                    Vec3::new(-0.02, side * (prop.head_r * 0.82), prop.head_r * 0.44),
                    pose,
                    pivot,
                );
                let ear_mid = head_local_to_body(
                    Vec3::new(
                        -0.05,
                        side * (prop.head_r * 1.12 + pose.ear_droop * 0.12),
                        prop.head_r * 0.12 - pose.ear_droop * 0.06,
                    ),
                    pose,
                    pivot,
                );
                let ear_tip = head_local_to_body(
                    Vec3::new(
                        -0.02,
                        side * (prop.head_r * 1.06 + pose.ear_droop * 0.16),
                        -prop.head_r * 0.36 - pose.ear_droop * 0.06,
                    ),
                    pose,
                    pivot,
                );
                let pr = cam.project(ear_root);
                let pm = cam.project(ear_mid);
                let pt = cam.project(ear_tip);
                let d_ear = (pr.depth + pm.depth + pt.depth) / 3.0;
                prims.push(Prim::Capsule {
                    a: pr,
                    b: pm,
                    ra: prop.ear_width * 0.78 * opts.scale,
                    rb: prop.ear_width * 0.92 * opts.scale,
                    color: pal.ear_outer,
                    depth: d_ear,
                });
                prims.push(Prim::Capsule {
                    a: pm,
                    b: pt,
                    ra: prop.ear_width * 0.92 * opts.scale,
                    rb: prop.ear_width * 0.72 * opts.scale,
                    color: pal.ear_outer,
                    depth: d_ear - 0.01,
                });
            } else {
                // Volumetric 3D chunky triangular ears (wide in BOTH X and Y so side views look plump, never thin sticks!)
                let ear_base_c = head_local_to_body(
                    Vec3::new(-0.01, side * (prop.head_r * 0.56), prop.head_r * 0.66),
                    pose,
                    pivot,
                );
                let base_front = head_local_to_body(
                    Vec3::new(0.13, side * (prop.head_r * 0.44), prop.head_r * 0.62),
                    pose,
                    pivot,
                );
                let base_back = head_local_to_body(
                    Vec3::new(-0.15, side * (prop.head_r * 0.56), prop.head_r * 0.58),
                    pose,
                    pivot,
                );
                let base_in = head_local_to_body(
                    Vec3::new(0.02, side * (prop.head_r * 0.16), prop.head_r * 0.78),
                    pose,
                    pivot,
                );
                let base_out = head_local_to_body(
                    Vec3::new(-0.03, side * (prop.head_r * 0.88), prop.head_r * 0.42),
                    pose,
                    pivot,
                );
                let airplane_drop = if pal.laowu_markings { 0.16 } else { 0.0 };
                let tip = head_local_to_body(
                    Vec3::new(
                        0.02 - pose.ear_droop * 0.10,
                        side * (prop.head_r * prop.ear_spread + twitch * 0.22),
                        prop.head_r * 0.84 + prop.ear_len - pose.ear_droop * 0.10 - airplane_drop,
                    ),
                    pose,
                    pivot,
                );
                let pc = cam.project(ear_base_c);
                let pf = cam.project(base_front);
                let pb = cam.project(base_back);
                let p_in = cam.project(base_in);
                let p_out = cam.project(base_out);
                let p_tip = cam.project(tip);
                let d_ear = (pc.depth + p_tip.depth) * 0.5;
                let tip_r = if coat == PetCoat::CorgiDog { 0.072 } else { 0.044 };

                // Core tapered cone capsule + 3D pyramid faces so EVERY 360-deg angle has crisp chunky ears
                prims.push(Prim::Capsule {
                    a: pc,
                    b: p_tip,
                    ra: prop.ear_width * 0.78 * opts.scale,
                    rb: tip_r * opts.scale,
                    color: pal.ear_outer,
                    depth: d_ear,
                });
                prims.push(Prim::Poly {
                    pts: vec![(p_in.x, p_in.y), (p_out.x, p_out.y), (p_tip.x, p_tip.y)],
                    color: pal.ear_outer,
                    depth: d_ear,
                });
                prims.push(Prim::Poly {
                    pts: vec![(pf.x, pf.y), (pb.x, pb.y), (p_tip.x, p_tip.y)],
                    color: pal.ear_outer,
                    depth: d_ear,
                });
                // Subtle inner ear triangle when facing camera
                if cam.facing_camera(head_dir_to_body(Vec3::new(1.0, 0.0, 0.15), pose)) > 0.18 {
                    let i_in = base_in.lerp(tip, 0.24).lerp(base_out, 0.22);
                    let i_out = base_out.lerp(tip, 0.24).lerp(base_in, 0.22);
                    let i_tip = tip.lerp(ear_base_c, 0.34);
                    let pi1 = cam.project(i_in);
                    let pi2 = cam.project(i_out);
                    let pi3 = cam.project(i_tip);
                    prims.push(Prim::Poly {
                        pts: vec![(pi1.x, pi1.y), (pi2.x, pi2.y), (pi3.x, pi3.y)],
                        color: pal.ear_inner,
                        depth: d_ear - 0.02,
                    });
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // PASS 2: Unified Silhouette Mask
    // ------------------------------------------------------------------
    let mut mask = Pixmap::new(w, h).expect("alloc mask pixmap");
    let solid_white = Color::from_rgba8(255, 255, 255, 255);
    for prim in &prims {
        fill_prim(&mut mask, prim, Some(solid_white));
    }

    // ------------------------------------------------------------------
    // PASS 3: Smooth Euclidean White Sticker Outline (+ subtle outer rim for white coats like Lao Wu!)
    // ------------------------------------------------------------------
    let radius = opts.outline_px.max(1.0);
    let rim_extra = if pal.outline_rim.is_some() { 1.35 } else { 0.0 };
    let total_radius = radius + rim_extra;
    let r_ceil = total_radius.ceil() as i32;
    let mut offsets: Vec<(i32, i32, f32)> = Vec::new();
    for dy in -r_ceil..=r_ceil {
        for dx in -r_ceil..=r_ceil {
            let dist = ((dx * dx + dy * dy) as f32).sqrt();
            if dist <= total_radius + 0.6 {
                offsets.push((dx, dy, dist));
            }
        }
    }

    // Compute tight bounding box of non-zero mask pixels so dilation is ultra-fast!
    let mdata = mask.data();
    let wi = w as i32;
    let hi = h as i32;
    let mut min_x = wi;
    let mut min_y = hi;
    let mut max_x = -1_i32;
    let mut max_y = -1_i32;
    for y in 0..hi {
        let row = (y as usize) * (w as usize) * 4;
        for x in 0..wi {
            if mdata[row + (x as usize) * 4 + 3] > 0 {
                if x < min_x { min_x = x; }
                if x > max_x { max_x = x; }
                if y < min_y { min_y = y; }
                if y > max_y { max_y = y; }
            }
        }
    }

    if max_x >= min_x {
        let bx0 = (min_x - r_ceil - 1).max(0);
        let by0 = (min_y - r_ceil - 1).max(0);
        let bx1 = (max_x + r_ceil + 1).min(wi - 1);
        let by1 = (max_y + r_ceil + 1).min(hi - 1);

        let ddata = dst.data_mut();
        for y in by0..=by1 {
            for x in bx0..=bx1 {
                let mut best_white: f32 = 0.0;
                let mut best_rim: f32 = 0.0;
                for &(ox, oy, dist) in &offsets {
                    let sx = x + ox;
                    let sy = y + oy;
                    if sx >= min_x && sx <= max_x && sy >= min_y && sy <= max_y {
                        let a = mdata[((sy as usize) * (w as usize) + (sx as usize)) * 4 + 3] as f32
                            / 255.0;
                        if a > 0.0 {
                            if dist <= radius + 0.6 {
                                let w_val = a * (radius + 0.6 - dist).clamp(0.0, 1.0);
                                if w_val > best_white {
                                    best_white = w_val;
                                }
                            }
                            if rim_extra > 0.0 {
                                let r_val = a * (total_radius + 0.6 - dist).clamp(0.0, 1.0);
                                if r_val > best_rim {
                                    best_rim = r_val;
                                }
                            }
                            if best_white >= 0.995 && (rim_extra == 0.0 || best_rim >= 0.995) {
                                break;
                            }
                        }
                    }
                }
                let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
                // Optional crisp outer grey rim for snow-white coats (so Lao Wu pops on white windows!)
                if let Some(rim_c) = pal.outline_rim {
                    if best_rim > 0.01 && best_white < 0.99 {
                        let sa = best_rim.clamp(0.0, 1.0);
                        let inv = 1.0 - sa;
                        ddata[idx] = (rim_c.r as f32 * sa + ddata[idx] as f32 * inv).min(255.0) as u8;
                        ddata[idx + 1] = (rim_c.g as f32 * sa + ddata[idx + 1] as f32 * inv).min(255.0) as u8;
                        ddata[idx + 2] = (rim_c.b as f32 * sa + ddata[idx + 2] as f32 * inv).min(255.0) as u8;
                        ddata[idx + 3] = (255.0 * sa + ddata[idx + 3] as f32 * inv).min(255.0) as u8;
                    }
                }
                if best_white > 0.01 {
                    let sa = best_white.clamp(0.0, 1.0);
                    let inv = 1.0 - sa;
                    ddata[idx] = (255.0 * sa + ddata[idx] as f32 * inv).min(255.0) as u8;
                    ddata[idx + 1] = (255.0 * sa + ddata[idx + 1] as f32 * inv).min(255.0) as u8;
                    ddata[idx + 2] = (255.0 * sa + ddata[idx + 2] as f32 * inv).min(255.0) as u8;
                    ddata[idx + 3] = (255.0 * sa + ddata[idx + 3] as f32 * inv).min(255.0) as u8;
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // PASS 4: Depth-Sorted Body Primitives
    // ------------------------------------------------------------------
    prims.sort_by(|a, b| b.depth().total_cmp(&a.depth()));
    for prim in &prims {
        fill_prim(dst, prim, None);
    }

    // ------------------------------------------------------------------
    // PASS 4b: Facial Features (Eyes, Nose, Mouth, Tongue)
    // ------------------------------------------------------------------
    if pose.roll_ball_amount < 0.5 {
        draw_face(dst, coat, &pal, pose, &cam, pivot, opts.scale);
    }

    // ------------------------------------------------------------------
    // PASS 5: Expressive Props & FX
    // ------------------------------------------------------------------
    draw_effects(dst, coat, pose, &cam, pivot, opts);

    // ------------------------------------------------------------------
    // PASS 6: Optional Skeletal Bones Overlay (like "Show bones")
    // ------------------------------------------------------------------
    if opts.show_bones && pose.roll_ball_amount < 0.5 {
        draw_bones(dst, pose, &cam, pivot, opts.scale);
    }
}

fn draw_face(
    dst: &mut Pixmap,
    coat: PetCoat,
    pal: &CoatPalette,
    pose: &Pose,
    cam: &Camera,
    pivot: Vec3,
    scale: f32,
) {
    let prop = coat.proportions();
    let species = coat.species();
    let head_fwd = head_dir_to_body(Vec3::new(1.0, 0.0, 0.0), pose);
    let face_vis = cam.facing_camera(head_fwd);
    if face_vis < -0.15 {
        return;
    }

    // Forehead tabby "M" stripes for Orange Cat & Li Hua Cat!
    if let Some(m_col) = pal.forehead_m {
        if face_vis > 0.20 {
            let mut paint = Paint::default();
            paint.set_color(color_rgb(m_col, 235));
            paint.anti_alias = true;
            let stroke = Stroke {
                width: (0.026 * scale).max(1.3),
                line_cap: LineCap::Round,
                ..Stroke::default()
            };
            for off_y in [-0.075_f32, 0.0, 0.075] {
                let top = cam.project(head_local_to_body(
                    Vec3::new(prop.head_r * 0.74, off_y, prop.head_r * 0.54),
                    pose,
                    pivot,
                ));
                let bot = cam.project(head_local_to_body(
                    Vec3::new(prop.head_r * 0.84, off_y * 0.72, prop.head_r * 0.28),
                    pose,
                    pivot,
                ));
                let mut pb = PathBuilder::new();
                pb.move_to(top.x, top.y);
                pb.line_to(bot.x, bot.y);
                if let Some(path) = pb.finish() {
                    dst.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
        }
    }

    // Eyes (each checked individually so profile views show the near eye cleanly!)
    let eye_r_base = if species == PetSpecies::Cat {
        0.092 * scale
    } else if coat == PetCoat::HuskyDog {
        0.076 * scale
    } else {
        0.068 * scale
    };

    for side in [-1.0_f32, 1.0] {
        let eye_normal = head_dir_to_body(Vec3::new(0.88, side * 0.44, 0.05), pose);
        let vis = cam.facing_camera(eye_normal);
        if vis < 0.06 {
            continue;
        }
        let eye_local = Vec3::new(
            prop.head_r * 0.86,
            side * prop.head_r * 0.44,
            prop.head_r * 0.02,
        );
        let pe = cam.project(head_local_to_body(eye_local, pose, pivot));
        let foreshorten = vis.clamp(0.32, 1.0);
        let rx = eye_r_base * foreshorten;
        let ry = eye_r_base * if pose.eyes == EyeStyle::Wide { 1.15 } else { 1.0 };

        // Optional cute eyebrow dot for Dogs
        if pal.has_eyebrows {
            let brow_local = Vec3::new(
                prop.head_r * 0.80,
                side * prop.head_r * 0.44,
                prop.head_r * 0.42,
            );
            let pb = cam.project(head_local_to_body(brow_local, pose, pivot));
            fill_ellipse(
                dst,
                pb.x,
                pb.y,
                0.036 * scale * foreshorten,
                0.022 * scale,
                0.0,
                color_rgb(pal.secondary, 235),
            );
        }

        match pose.eyes {
            EyeStyle::Normal | EyeStyle::Wide | EyeStyle::Dilated | EyeStyle::Focused => {
                // Dark eyeliner ring for Husky, Li Hua Cat & Lao Wu Cat so eyes POP!
                let is_dilated = pose.eyes == EyeStyle::Dilated;
                let is_focused = pose.eyes == EyeStyle::Focused;
                if coat == PetCoat::HuskyDog || coat == PetCoat::TabbyCat || pal.laowu_markings {
                    fill_ellipse(
                        dst,
                        pe.x,
                        pe.y,
                        rx * if is_dilated { 1.22 } else { 1.16 },
                        ry * if pal.laowu_markings && !is_dilated {
                            0.85
                        } else if is_dilated {
                            1.22
                        } else {
                            1.16
                        },
                        0.0,
                        Color::from_rgba8(24, 26, 30, 240),
                    );
                }
                let eye_rx = if is_dilated { rx * 1.12 } else { rx };
                let eye_ry = if is_dilated {
                    ry * 1.12
                } else if is_focused {
                    ry * 0.82
                } else if pal.laowu_markings && pose.eyes == EyeStyle::Normal {
                    ry * 0.70
                } else {
                    ry
                };
                fill_ellipse(dst, pe.x, pe.y, eye_rx, eye_ry, 0.0, color_rgb(pal.eye_iris, 255));
                let pupil_r = if is_dilated {
                    // Iconic cat hunting mode: huge black dilated pupils leaving a thin glowing iris ring!
                    0.84
                } else if species == PetSpecies::Cat {
                    if pose.eyes == EyeStyle::Wide { 0.44 } else { 0.56 }
                } else if coat == PetCoat::HuskyDog {
                    if is_focused { 0.46 } else { 0.52 }
                } else {
                    0.78
                };
                fill_ellipse(
                    dst,
                    pe.x,
                    pe.y,
                    eye_rx * pupil_r,
                    eye_ry * pupil_r * if species == PetSpecies::Cat && !is_dilated { 1.12 } else { 1.0 },
                    0.0,
                    color_rgb(pal.eye_pupil, 255),
                );
                // Crisp white specular glint (extra shiny twin glint in dilated cat hunting mode!)
                fill_ellipse(
                    dst,
                    pe.x - eye_rx * 0.28,
                    pe.y - eye_ry * 0.24,
                    (eye_rx * 0.30).max(1.1),
                    (eye_ry * 0.30).max(1.1),
                    0.0,
                    Color::from_rgba8(255, 255, 255, 245),
                );
                if is_dilated {
                    fill_ellipse(
                        dst,
                        pe.x + eye_rx * 0.24,
                        pe.y + eye_ry * 0.22,
                        (eye_rx * 0.14).max(0.8),
                        (eye_ry * 0.14).max(0.8),
                        0.0,
                        Color::from_rgba8(255, 255, 255, 220),
                    );
                }
                // Focused hunting brow slant for Dog / deadpan eyelid for Lao Wu Cat
                if (pal.laowu_markings && pose.eyes == EyeStyle::Normal) || is_focused {
                    let mut pb = PathBuilder::new();
                    let tilt = side * (if is_focused { 0.30 } else { 0.24 }) * ry;
                    pb.move_to(pe.x - eye_rx * 1.18, pe.y - eye_ry * 0.70 - tilt);
                    pb.line_to(pe.x + eye_rx * 1.18, pe.y - eye_ry * 0.70 + tilt);
                    if let Some(path) = pb.finish() {
                        let mut paint = Paint::default();
                        paint.set_color(Color::from_rgba8(24, 24, 28, 255));
                        paint.anti_alias = true;
                        let stroke = Stroke {
                            width: (0.032 * scale).max(1.6),
                            line_cap: LineCap::Round,
                            ..Stroke::default()
                        };
                        dst.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                    }
                }
            }
            EyeStyle::Closed | EyeStyle::Happy | EyeStyle::Squint => {
                let mut pb = PathBuilder::new();
                let arc_col = Color::from_rgba8(32, 24, 20, 255);
                let cy_off = match pose.eyes {
                    EyeStyle::Happy => -ry * 0.55,
                    EyeStyle::Closed => ry * 0.45,
                    EyeStyle::Squint => -ry * 0.25,
                    _ => 0.0,
                };
                pb.move_to(pe.x - rx * 0.9, pe.y);
                pb.quad_to(pe.x, pe.y + cy_off, pe.x + rx * 0.9, pe.y);
                if let Some(path) = pb.finish() {
                    let mut paint = Paint::default();
                    paint.set_color(arc_col);
                    paint.anti_alias = true;
                    let stroke = Stroke {
                        width: (0.030 * scale).max(1.5),
                        line_cap: LineCap::Round,
                        ..Stroke::default()
                    };
                    dst.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
        }
    }

    // Nose
    if face_vis > 0.02 {
        let nose_local = Vec3::new(prop.snout_len + 0.21, 0.0, -0.02);
        let pn = cam.project(head_local_to_body(nose_local, pose, pivot));
        if species == PetSpecies::Dog {
            fill_ellipse(
                dst,
                pn.x,
                pn.y,
                0.068 * scale,
                0.052 * scale,
                0.0,
                color_rgb(pal.nose, 255),
            );
            // Glossy nose highlight
            fill_ellipse(
                dst,
                pn.x - 0.018 * scale,
                pn.y - 0.014 * scale,
                0.020 * scale,
                0.013 * scale,
                0.0,
                Color::from_rgba8(255, 255, 255, 165),
            );
        } else {
            fill_ellipse(
                dst,
                pn.x,
                pn.y,
                0.036 * scale,
                0.028 * scale,
                0.0,
                color_rgb(pal.nose, 255),
            );
        }

        // Open mouth (Meow / Woof / Panting)
        if pose.mouth_open > 0.12 {
            let m_local = Vec3::new(prop.snout_len + 0.18, 0.0, -0.10);
            let pm = cam.project(head_local_to_body(m_local, pose, pivot));
            fill_ellipse(
                dst,
                pm.x,
                pm.y,
                0.052 * scale * pose.mouth_open,
                0.062 * scale * pose.mouth_open,
                0.0,
                Color::from_rgba8(190, 62, 74, 255),
            );
        }

        // Happy pink dog tongue!
        if pose.tongue_out > 0.15 {
            let t_base = cam.project(head_local_to_body(
                Vec3::new(prop.snout_len + 0.18, 0.0, -0.10),
                pose,
                pivot,
            ));
            let t_tip = cam.project(head_local_to_body(
                Vec3::new(prop.snout_len + 0.21, 0.0, -0.17 - 0.06 * pose.tongue_out),
                pose,
                pivot,
            ));
            if let Some(path) = capsule_path(
                t_base.x,
                t_base.y,
                0.038 * scale * pose.tongue_out,
                t_tip.x,
                t_tip.y,
                0.034 * scale * pose.tongue_out,
            ) {
                let mut paint = Paint::default();
                paint.set_color(Color::from_rgba8(240, 118, 134, 255));
                paint.anti_alias = true;
                dst.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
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
                if s == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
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

    // Crisp high-legibility Chinese comic speech pill ("喵!" / "汪!") floated clearly above ears
    if pose.show_speech > 0.06 {
        let text = coat.speech_text();
        let vis = pose.show_speech.clamp(0.0, 1.0);
        let alpha = (vis * 255.0) as u8;
        // Bold native Microsoft YaHei UI Chinese typography — crystal clear at every DPI!
        let px_h = ((0.54 * scale).round() as i32).clamp(20, 42);
        let (tw, th) = measure_unicode_text(text, px_h);
        let pad_x = (px_h as f32 * 0.62).max(14.0);
        let pad_y = (px_h as f32 * 0.34).max(7.5);
        let bw = (tw + pad_x * 2.0).max(58.0);
        let bh = (th + pad_y * 2.0).max(32.0);
        let bx = p_head.x.clamp(bw * 0.5 + 8.0, dst.width() as f32 - bw * 0.5 - 8.0);
        let by = (p_head.y - 0.96 * scale - bh * 0.42).max(bh * 0.5 + 6.0);

        let r = bh * 0.48;
        let draw_pill = |target: &mut Pixmap, cx: f32, cy: f32, pw: f32, ph: f32, rad: f32, col: Color| {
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

        // Soft drop shadow behind pill
        draw_pill(
            dst,
            bx,
            by + 2.2,
            bw + 4.0,
            bh + 4.0,
            r + 2.0,
            Color::from_rgba8(0, 0, 0, (44.0 * vis) as u8),
        );

        // Pointer tail with crisp border pointing down toward pet's head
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

        // Bold dark border + pure white interior pill
        draw_pill(dst, bx, by, bw + 4.2, bh + 4.2, r + 2.1, Color::from_rgba8(24, 26, 32, alpha));
        draw_pill(dst, bx, by, bw, bh, r, Color::from_rgba8(255, 255, 255, alpha));

        // White interior of pointer tail seamlessly merged into pill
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

    // Paw-swat crisp impact lines
    if let Some((paw3, strength)) = pose.paw_impact {
        let pp = cam.project(xform_body_point(paw3, pivot, pose));
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(72, 72, 82, (210.0 * strength) as u8));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: (0.026 * scale).max(1.2),
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        for a_deg in [-55.0_f32, -15.0, 25.0] {
            let a = a_deg.to_radians();
            let mut pb = PathBuilder::new();
            pb.move_to(pp.x + a.cos() * 0.14 * scale, pp.y + a.sin() * 0.14 * scale);
            pb.line_to(pp.x + a.cos() * 0.28 * scale, pp.y + a.sin() * 0.28 * scale);
            if let Some(path) = pb.finish() {
                dst.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
    }

    // Organic typing tap / Enter-slam crisp micro-sparks
    if let Some((spark3, strength, is_enter)) = pose.typing_spark {
        let sp = cam.project(xform_body_point(spark3, pivot, pose));
        if is_enter {
            // Golden celebratory burst on Enter!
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
            // Light airy tap ripple ticks near the tapping paw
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
    pb.cubic_to(cx - r * 1.4, cy + r * 0.1, cx - r * 1.1, cy - r * 1.0, cx, cy - r * 0.25);
    pb.cubic_to(cx + r * 1.1, cy - r * 1.0, cx + r * 1.4, cy + r * 0.1, cx, cy + r * 0.9);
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

    let spine = [pt(pose.hips), pt(pose.waist), pt(pose.chest), pt(pose.neck), pt(pose.head)];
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
        line(pt(pose.tail[i]), pt(pose.tail[i + 1]), Color::from_rgba8(168, 126, 250, 255));
    }
}
