//! Pure-Rust 3D Ellipsoid Z-Buffer Rasterizer & Procedural 3D Coat Shader.
//!
//! Renders every body part (spine, neck, skull, snout, volumetric ears, articulated
//! legs, multi-segment tail, 3D collar/bell, tongue) into a compact supersampled
//! orthographic Z-Buffer. Surface markings, eyes, nose, and mouth are evaluated
//! directly in each part's local 3D coordinate frame — eliminating 3/4-view color
//! bleed by construction — while depth-discontinuity crease lines and a merged
//! circular sticker outline give crisp illustrated depth.

use std::cell::RefCell;
use std::f32::consts::PI;

use tiny_skia::Pixmap;

use crate::math::{Camera, Vec3};
use crate::pet::{CoatPalette, EyeStyle, PetCoat, PetSpecies, Pose, Rgb, RigProportions};
use crate::render::RenderOptions;

// ---------------------------------------------------------------------------
// Part IDs stored in the per-pixel Z-Buffer
// ---------------------------------------------------------------------------
const PART_NONE: u8 = 0;
const PART_BODY: u8 = 1;
const PART_NECK: u8 = 2;
const PART_HEAD: u8 = 3;
const PART_EAR_L: u8 = 4;
const PART_EAR_R: u8 = 5;
const PART_LEG_FL: u8 = 6;
const PART_LEG_FR: u8 = 7;
const PART_LEG_BL: u8 = 8;
const PART_LEG_BR: u8 = 9;
const PART_COLLAR: u8 = 10;
const PART_BELL: u8 = 11;
const PART_TONGUE: u8 = 12;
const PART_ROLL: u8 = 13;
const PART_TAIL_BASE: u8 = 16; // 16..=40 (25 segments)
const TAIL_SEGS: usize = 25;

#[inline]
fn is_tail(part: u8) -> bool {
    part >= PART_TAIL_BASE && (part as usize) < PART_TAIL_BASE as usize + TAIL_SEGS
}

#[inline]
fn is_leg(part: u8) -> bool {
    (PART_LEG_FL..=PART_LEG_BR).contains(&part)
}

#[inline]
fn is_ear(part: u8) -> bool {
    part == PART_EAR_L || part == PART_EAR_R
}

// ---------------------------------------------------------------------------
// Camera-space orthogonal frame helpers
// ---------------------------------------------------------------------------
#[derive(Clone, Copy)]
struct CamSpace {
    yaw: f32,
    sp: f32,
    cp: f32,
    scale: f32,
    origin_x: f32,
    origin_y: f32,
}

impl CamSpace {
    #[inline]
    fn from_camera(cam: &Camera) -> Self {
        let (sp, cp) = cam.pitch.sin_cos();
        Self {
            yaw: cam.yaw,
            sp,
            cp,
            scale: cam.scale,
            origin_x: cam.origin_x,
            origin_y: cam.origin_y,
        }
    }

    /// Maps a model-space point or direction into orthogonal camera space:
    /// +x = screen right, +y = screen down, +z = toward camera (larger z = closer).
    #[inline]
    fn to_cam(&self, local: Vec3) -> Vec3 {
        let w = local.rot_z(self.yaw);
        Vec3::new(
            w.x,
            -(w.y * self.sp + w.z * self.cp),
            -w.y * self.cp + w.z * self.sp,
        )
    }

    #[inline]
    fn screen_xy(&self, cam_p: Vec3) -> (f32, f32) {
        (
            self.origin_x + cam_p.x * self.scale,
            self.origin_y + cam_p.y * self.scale,
        )
    }
}

/// Orthonormal 3D basis stored in camera space so local coordinates are just 3 dot products.
#[derive(Clone, Copy)]
struct Basis3 {
    origin: Vec3,
    ax: Vec3, // local +X (forward)
    ay: Vec3, // local +Y (left)
    az: Vec3, // local +Z (up)
}

impl Basis3 {
    #[inline]
    fn local(&self, p_cam: Vec3) -> Vec3 {
        let d = p_cam.sub(self.origin);
        Vec3::new(d.dot(self.ax), d.dot(self.ay), d.dot(self.az))
    }
}

/// One oriented 3D ellipsoid or sphere queued for Z-Buffer rasterization.
#[derive(Clone, Copy)]
struct Ellipsoid {
    center: Vec3,
    rx_cam: f32,
    ry_cam: f32,
    // Precomputed quadratic intersection terms in camera (dx, dy) space:
    // inside = 1 - qxx*dx^2 - qxy*dx*dy - qyy*dy^2
    // z_front = center.z + zx*dx + zy*dy + sqrt(inside * inv_zz)
    qxx: f32,
    qyy: f32,
    qxy: f32,
    zx: f32,
    zy: f32,
    inv_zz: f32,
    part: u8,
}

impl Ellipsoid {
    #[inline]
    fn sphere(center: Vec3, r: f32, part: u8) -> Self {
        let r = r.max(1e-4);
        let inv_r2 = 1.0 / (r * r);
        Self {
            center,
            rx_cam: r,
            ry_cam: r,
            qxx: inv_r2,
            qyy: inv_r2,
            qxy: 0.0,
            zx: 0.0,
            zy: 0.0,
            inv_zz: r * r,
            part,
        }
    }

    #[inline]
    fn oriented(center: Vec3, ax: Vec3, ay: Vec3, az: Vec3, a: f32, b: f32, c: f32, part: u8) -> Self {
        let a = a.max(1e-4);
        let b = b.max(1e-4);
        let c = c.max(1e-4);
        let u = ax.scale(1.0 / a);
        let v = ay.scale(1.0 / b);
        let w = az.scale(1.0 / c);

        let xx = u.x * u.x + v.x * v.x + w.x * w.x;
        let yy = u.y * u.y + v.y * v.y + w.y * w.y;
        let zz = (u.z * u.z + v.z * v.z + w.z * w.z).max(1e-6);
        let xy = u.x * u.y + v.x * v.y + w.x * w.y;
        let xz = u.x * u.z + v.x * v.z + w.x * w.z;
        let yz = u.y * u.z + v.y * v.z + w.y * w.z;

        let inv_zz = 1.0 / zz;
        // Exact projected screen bounding-box half-extents of an oriented ellipsoid
        let rx_cam = (a * a * ax.x * ax.x + b * b * ay.x * ay.x + c * c * az.x * az.x).sqrt();
        let ry_cam = (a * a * ax.y * ax.y + b * b * ay.y * ay.y + c * c * az.y * az.y).sqrt();

        Self {
            center,
            rx_cam,
            ry_cam,
            qxx: xx - xz * xz * inv_zz,
            qyy: yy - yz * yz * inv_zz,
            qxy: 2.0 * (xy - xz * yz * inv_zz),
            zx: -xz * inv_zz,
            zy: -yz * inv_zz,
            inv_zz,
            part,
        }
    }
}

// ---------------------------------------------------------------------------
// Reusable thread-local Z-Buffer scratch memory (zero per-frame heap churn)
// ---------------------------------------------------------------------------
struct ZScratch {
    depth: Vec<f32>,
    parts: Vec<u8>,
    rgba: Vec<u32>,
    prims: Vec<Ellipsoid>,
    rim_lut: Vec<i32>,
}

impl ZScratch {
    fn new() -> Self {
        Self {
            depth: Vec::new(),
            parts: Vec::new(),
            rgba: Vec::new(),
            prims: Vec::with_capacity(220),
            rim_lut: Vec::with_capacity(32),
        }
    }

    fn prepare(&mut self, len: usize) {
        if self.depth.len() < len {
            self.depth.resize(len, f32::NEG_INFINITY);
            self.parts.resize(len, 0);
            self.rgba.resize(len, 0);
        }
        self.parts[..len].fill(0);
        self.rgba[..len].fill(0);
    }
}

thread_local! {
    static ZBUF: RefCell<ZScratch> = RefCell::new(ZScratch::new());
}

// ---------------------------------------------------------------------------
// Color packing helpers (premultiplied RGBA in u32: R | G<<8 | B<<16 | A<<24)
// ---------------------------------------------------------------------------
#[inline]
fn pack_rgb(c: Rgb) -> u32 {
    (c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16) | (0xFFu32 << 24)
}

#[inline]
fn rgb_u8(r: u8, g: u8, b: u8) -> Rgb {
    Rgb::new(r, g, b)
}

#[inline]
fn lerp_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Rgb::new(
        (a.r as f32 * inv + b.r as f32 * t + 0.5) as u8,
        (a.g as f32 * inv + b.g as f32 * t + 0.5) as u8,
        (a.b as f32 * inv + b.b as f32 * t + 0.5) as u8,
    )
}

#[inline]
fn shade_rgb(c: Rgb, factor: f32) -> Rgb {
    Rgb::new(
        (c.r as f32 * factor).clamp(0.0, 255.0) as u8,
        (c.g as f32 * factor).clamp(0.0, 255.0) as u8,
        (c.b as f32 * factor).clamp(0.0, 255.0) as u8,
    )
}

#[inline]
fn quad_bezier(a: Vec3, b: Vec3, c: Vec3, t: f32) -> Vec3 {
    let u = 1.0 - t;
    a.scale(u * u)
        .add(b.scale(2.0 * u * t))
        .add(c.scale(t * t))
}

#[inline]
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

#[inline]
fn xform_body_dir(d: Vec3, pose: &Pose) -> Vec3 {
    let mut v = d;
    if pose.body_roll.abs() > 1e-4 {
        v = v.rot_x(pose.body_roll);
    }
    if pose.body_pitch.abs() > 1e-4 {
        v = v.rot_y(pose.body_pitch);
    }
    v.norm()
}

#[inline]
fn head_local_to_body(local: Vec3, pose: &Pose, pivot: Vec3) -> Vec3 {
    let v = local
        .rot_x(pose.head_roll)
        .rot_y(pose.head_pitch)
        .rot_z(pose.head_yaw)
        .add(pose.head);
    xform_body_point(v, pivot, pose)
}

#[inline]
fn head_dir_to_body(dir: Vec3, pose: &Pose) -> Vec3 {
    let v = dir
        .rot_x(pose.head_roll)
        .rot_y(pose.head_pitch)
        .rot_z(pose.head_yaw);
    xform_body_dir(v, pose)
}

/// Precomputed rig frames & skin parameters passed into the per-pixel 3D shader.
struct ShadeCtx {
    coat: PetCoat,
    species: PetSpecies,
    pal: CoatPalette,
    prop: RigProportions,
    seam: Rgb,
    eyes: EyeStyle,
    mouth_open: f32,
    head_basis: Basis3,
    body_basis: Basis3,
    spine_len: f32,
    ear_l_basis: Basis3,
    ear_r_basis: Basis3,
    ear_l_len: f32,
    ear_r_len: f32,
    ear_width: f32,
    leg_paws: [Vec3; 4],
    leg_roots: [Vec3; 4],
    tail_up_cam: Vec3,
    tail_pts_cam: [Vec3; 6],
    waist_z: f32,
    snout_tip_x: f32,
    snout_z: f32,
    roll_basis: Basis3,
    bell_center: Vec3,
}

impl ShadeCtx {
    fn seam_color(coat: PetCoat, pal: &CoatPalette) -> Rgb {
        match coat {
            PetCoat::OrangeCat => Rgb::new(152, 74, 22),
            PetCoat::TabbyCat => Rgb::new(52, 50, 56),
            PetCoat::HuskyDog => Rgb::new(42, 48, 60),
            PetCoat::CorgiDog => Rgb::new(150, 82, 30),
            PetCoat::LaoWuCat => Rgb::new(138, 144, 156),
        }
        .max_contrast_fallback(pal)
    }
}

trait RgbExt {
    fn max_contrast_fallback(self, _pal: &CoatPalette) -> Rgb;
}
impl RgbExt for Rgb {
    #[inline]
    fn max_contrast_fallback(self, _pal: &CoatPalette) -> Rgb {
        self
    }
}

// ---------------------------------------------------------------------------
// Per-pixel 3D procedural coat & face shader
// ---------------------------------------------------------------------------
#[inline]
fn shade_pixel(ctx: &ShadeCtx, p_cam: Vec3, part: u8) -> Rgb {
    match part {
        PART_ROLL => shade_roll_ball(ctx, p_cam),
        PART_HEAD => shade_head(ctx, p_cam),
        PART_EAR_L => shade_ear(ctx, p_cam, &ctx.ear_l_basis, ctx.ear_l_len),
        PART_EAR_R => shade_ear(ctx, p_cam, &ctx.ear_r_basis, ctx.ear_r_len),
        PART_BODY | PART_NECK => shade_body(ctx, p_cam, part == PART_NECK),
        PART_COLLAR => ctx.pal.collar.unwrap_or(ctx.pal.primary),
        PART_BELL => shade_bell(ctx, p_cam),
        PART_TONGUE => shade_tongue(ctx, p_cam),
        p if is_leg(p) => shade_leg(ctx, p_cam, (p - PART_LEG_FL) as usize),
        p if is_tail(p) => shade_tail(ctx, p_cam, (p - PART_TAIL_BASE) as usize),
        _ => ctx.pal.primary,
    }
}

#[inline]
fn shade_roll_ball(ctx: &ShadeCtx, p_cam: Vec3) -> Rgb {
    let q = ctx.roll_basis.local(p_cam);
    match ctx.coat {
        PetCoat::OrangeCat | PetCoat::TabbyCat => {
            if let Some(st) = ctx.pal.stripe {
                let s = (q.x * 7.5 + 0.35 * (q.y * 6.0).sin()).sin();
                if s > 0.52 {
                    return st;
                }
            }
            if q.z < -0.16 && q.y.abs() < 0.24 {
                return ctx.pal.secondary;
            }
            ctx.pal.primary
        }
        PetCoat::HuskyDog | PetCoat::CorgiDog => {
            if q.z < -0.06 {
                ctx.pal.secondary
            } else {
                ctx.pal.primary
            }
        }
        PetCoat::LaoWuCat => {
            if (q.x - 0.14).powi(2) + (q.z - 0.16).powi(2) < 0.045
                || (q.x + 0.16).powi(2) + (q.y + 0.10).powi(2) + (q.z - 0.10).powi(2) < 0.05
            {
                rgb_u8(24, 24, 28)
            } else {
                ctx.pal.primary
            }
        }
    }
}

#[inline]
fn shade_bell(ctx: &ShadeCtx, p_cam: Vec3) -> Rgb {
    let d = p_cam.sub(ctx.bell_center);
    // Subtle specular glint at top-left of little gold bell
    if d.x < -0.008 && d.y < -0.008 && d.z > 0.02 {
        rgb_u8(255, 246, 198)
    } else if d.y > 0.015 && d.x.abs() < 0.025 {
        rgb_u8(168, 120, 26)
    } else {
        rgb_u8(248, 206, 74)
    }
}

#[inline]
fn shade_tongue(ctx: &ShadeCtx, p_cam: Vec3) -> Rgb {
    let h = ctx.head_basis.local(p_cam);
    if h.y.abs() < 0.011 && h.z < -0.075 {
        rgb_u8(216, 86, 108)
    } else {
        rgb_u8(244, 126, 144)
    }
}

#[inline]
fn shade_ear(ctx: &ShadeCtx, p_cam: Vec3, basis: &Basis3, actual_len: f32) -> Rgb {
    let q = basis.local(p_cam);
    // Local ear frame: ax = outward front (facing face forward), ay = lateral width, az = root->tip
    let along = q.z / actual_len.max(1e-4);
    if along > 0.12 && along < 0.82 && q.x > 0.004 {
        let half_w = ctx.ear_width * (0.94 * (1.0 - along) + 0.24 * along);
        if q.y.abs() < half_w * 0.66 {
            return ctx.pal.ear_inner;
        }
    }
    ctx.pal.ear_outer
}

#[inline]
fn shade_body(ctx: &ShadeCtx, p_cam: Vec3, is_neck: bool) -> Rgb {
    let q = ctx.body_basis.local(p_cam);
    // q.x: distance from hips toward chest (0..spine_len)
    // q.y: lateral (+left, -right)
    // q.z: dorsal (+up toward back, -down toward belly)
    let u = q.x / ctx.spine_len.max(0.05);
    let ay = q.y.abs();

    let mut col = ctx.pal.primary;

    match ctx.coat {
        PetCoat::OrangeCat | PetCoat::TabbyCat => {
            // Soft cream/white lower chest & belly
            let belly_cut = if is_neck {
                -0.02 + 0.06 * (u - 1.0).clamp(0.0, 1.0)
            } else {
                -ctx.prop.waist_r * 0.36 + 0.06 * u.clamp(0.0, 1.2)
            };
            if q.z < belly_cut && ay < ctx.prop.chest_r * 0.78 {
                col = ctx.pal.secondary;
            } else if let Some(st) = ctx.pal.stripe {
                if !is_neck && u > -0.10 && u < 1.12 && q.z > -ctx.prop.waist_r * 0.24 {
                    // Dorsal ridge line for Li Hua Cat
                    if ctx.coat == PetCoat::TabbyCat && ay < 0.048 && q.z > ctx.prop.waist_r * 0.45 {
                        col = st;
                    } else {
                        // Curved 3D tabby ribs wrapping smoothly around the barrel torso
                        let freq = if ctx.coat == PetCoat::TabbyCat { 4.4 } else { 3.8 };
                        let wave_u = u * freq + 0.16 * (q.z * 7.5).sin();
                        let band_dist = (wave_u - wave_u.round()).abs();
                        let width = if ctx.coat == PetCoat::TabbyCat { 0.21 } else { 0.17 };
                        let dorsal_fade = ((q.z + ctx.prop.waist_r * 0.24) / (ctx.prop.waist_r * 0.55))
                            .clamp(0.0, 1.0);
                        if band_dist < width * dorsal_fade {
                            col = st;
                        }
                    }
                }
            }
        }
        PetCoat::HuskyDog => {
            // Sleek slate-grey dorsal cape wrapping smoothly into snow-white chest & belly
            let cape_line = if is_neck {
                0.04 + 0.08 * (ay / ctx.prop.chest_r).min(1.0)
            } else {
                -0.04 + 0.08 * (u - 0.5).max(0.0) + 0.05 * (u * PI).sin()
            };
            if q.z < cape_line || (u > 1.04 && q.z < 0.10) {
                col = ctx.pal.secondary;
            }
        }
        PetCoat::CorgiDog => {
            // Iconic snow-white front chest ruff / bib + white belly + plump white peach-butt!
            let is_front_ruff = (is_neck && q.z < 0.09)
                || (u > 0.86 && q.z < 0.08 + 0.14 * (u - 0.86).clamp(0.0, 0.5));
            let is_belly = q.z < -ctx.prop.waist_r * 0.34;
            // True 3D rear peach-butt patch strictly on posterior rump (u < 0.05) — ZERO side/front bleed!
            let peach_dx = u + 0.16;
            let peach_r2 = (peach_dx * 1.15).powi(2) + (q.y / (ctx.prop.hip_r * 0.88)).powi(2)
                + ((q.z + 0.03) / (ctx.prop.hip_r * 0.82)).powi(2);
            let is_peach_butt = u < 0.04 && q.z < 0.12 && peach_r2 < 0.86;
            if is_front_ruff || is_belly || is_peach_butt {
                col = ctx.pal.secondary;
            }
        }
        PetCoat::LaoWuCat => {
            let cow_black = rgb_u8(24, 24, 28);
            // Iconic shoulder cow patch (upper-back near neck, matching real meme photo!)
            let sh_d2 = ((u - 0.86) * 1.50).powi(2)
                + ((q.y - 0.02) / 0.16).powi(2)
                + ((q.z - ctx.prop.chest_r * 0.72) / 0.17).powi(2);
            // Iconic large rounded black hip/rump cow patch (upper flank/rump!)
            let hip_d2 = ((u - 0.14) * 1.35).powi(2)
                + ((q.y + 0.05) / 0.22).powi(2)
                + ((q.z - ctx.prop.hip_r * 0.56) / 0.21).powi(2);
            if sh_d2 < 0.74 || hip_d2 < 0.90 {
                col = cow_black;
            }
        }
    }

    // Subtle soft ground AO on bottom underside of torso (keeps sticker look clean & lively)
    let ao_t = ((-q.z / ctx.prop.waist_r.max(0.1) - 0.45) / 0.75).clamp(0.0, 1.0);
    if ao_t > 0.0 {
        col = shade_rgb(col, 1.0 - 0.07 * ao_t);
    }
    col
}

#[inline]
fn shade_leg(ctx: &ShadeCtx, p_cam: Vec3, leg_idx: usize) -> Rgb {
    let paw_d = p_cam.sub(ctx.leg_paws[leg_idx]).len();
    let root_d = p_cam.sub(ctx.leg_roots[leg_idx]).len();
    let total = (paw_d + root_d).max(1e-4);
    let frac = root_d / total; // 0 near shoulder/hip, 1 at paw

    let mut col = match ctx.coat {
        PetCoat::HuskyDog => {
            // Huskies have clean snow-white legs with subtle grey thigh/shoulder transition
            if frac > 0.24 {
                ctx.pal.secondary
            } else {
                ctx.pal.primary
            }
        }
        PetCoat::CorgiDog => {
            // Cute white socks on Corgi's short legs
            if frac > 0.46 || paw_d < ctx.prop.leg_r_paw * 1.55 {
                ctx.pal.secondary
            } else {
                ctx.pal.primary
            }
        }
        PetCoat::OrangeCat | PetCoat::TabbyCat => {
            if ctx.pal.has_light_paws && paw_d < ctx.prop.leg_r_paw * 1.38 {
                ctx.pal.secondary
            } else if let Some(st) = ctx.pal.stripe {
                let ring = (frac * 3.8).fract();
                if frac > 0.18 && frac < 0.78 && ring < 0.34 {
                    st
                } else {
                    ctx.pal.primary
                }
            } else {
                ctx.pal.primary
            }
        }
        PetCoat::LaoWuCat => ctx.pal.primary,
    };

    // Subtle depth separation for far-side legs (depth smaller = farther away)
    if p_cam.z < ctx.waist_z - 0.06 {
        col = shade_rgb(col, 0.93);
    }
    col
}

#[inline]
fn shade_tail(ctx: &ShadeCtx, p_cam: Vec3, seg: usize) -> Rgb {
    if ctx.prop.short_nub_tail {
        return ctx.pal.secondary;
    }
    let f = seg as f32 / (TAIL_SEGS.saturating_sub(1).max(1)) as f32;
    match ctx.coat {
        PetCoat::LaoWuCat => rgb_u8(24, 24, 28),
        PetCoat::HuskyDog => {
            if f > 0.76 {
                return ctx.pal.secondary;
            }
            // Slate-grey upper plume, fluffy white underside
            let i0 = ((f * 5.0) as usize).min(4);
            let local_t = (f * 5.0) - i0 as f32;
            let spine_p = ctx.tail_pts_cam[i0].lerp(ctx.tail_pts_cam[i0 + 1], local_t);
            let dorsal = p_cam.sub(spine_p).dot(ctx.tail_up_cam);
            if dorsal < -0.015 {
                ctx.pal.secondary
            } else {
                ctx.pal.primary
            }
        }
        PetCoat::OrangeCat => {
            if f > 0.84 {
                ctx.pal.secondary
            } else if ((f * 5.2) % 1.0) < 0.38 && f > 0.08 {
                ctx.pal.stripe.unwrap_or(ctx.pal.primary)
            } else {
                ctx.pal.primary
            }
        }
        PetCoat::TabbyCat => {
            let st = ctx.pal.stripe.unwrap_or(ctx.pal.primary);
            if f > 0.84 || (((f * 5.6) % 1.0) < 0.40 && f > 0.08) {
                st
            } else {
                ctx.pal.primary
            }
        }
        PetCoat::CorgiDog => ctx.pal.secondary,
    }
}

#[inline]
fn shade_head(ctx: &ShadeCtx, p_cam: Vec3) -> Rgb {
    let h = ctx.head_basis.local(p_cam);
    // h.x: forward (+nose), h.y: lateral (+left, -right), h.z: up (+forehead)
    let r = ctx.prop.head_r;
    let ay = h.y.abs();

    // 1. Base coat pattern in 3D head local space
    let mut col = ctx.pal.primary;

    match ctx.coat {
        PetCoat::OrangeCat | PetCoat::TabbyCat => {
            // Soft cream/white muzzle & chin pillow
            if h.x > r * 0.46 && h.z < -r * 0.06 {
                let m = (h.y / (r * 0.56)).powi(2) + ((h.z + r * 0.30) / (r * 0.34)).powi(2);
                if m < 1.0 {
                    col = ctx.pal.secondary;
                }
            }
            // Classic 3D forehead "M" tabby markings + crown stripes (wrapping cleanly to back of head!) + cheek stripes
            if let Some(m_col) = ctx.pal.forehead_m {
                if h.x > r * 0.25 && h.z > r * 0.24 && h.z < r * 0.84 {
                    let mid_bar = ay < 0.022 + 0.018 * ((h.z - r * 0.24) / (r * 0.6));
                    let side_offset = 0.072 + 0.095 * ((h.z - r * 0.24) / (r * 0.6));
                    let side_bar = (ay - side_offset).abs() < 0.022;
                    if mid_bar || side_bar {
                        col = m_col;
                    }
                }
                // Crown-to-nape tabby stripes so NE/BACK/NW views look rich and continuous with the back!
                if h.x <= r * 0.25 && h.x > -r * 0.88 && h.z > r * 0.05 {
                    let crown_u = (h.x / r) * 3.2;
                    let center_ridge = ay < 0.026 && h.z > r * 0.35;
                    let side_arc = (ay - (0.095 + 0.03 * crown_u.sin())).abs() < 0.022 && h.z > r * 0.18;
                    if center_ridge || side_arc {
                        col = m_col;
                    }
                }
                // Iconic tabby cheek whisker stripes (two crisp streaks per cheek!)
                if h.x > r * 0.18 && h.x < r * 0.78 && ay > r * 0.56 && h.z > -r * 0.32 && h.z < r * 0.08 {
                    let c1 = (h.z + 0.02 + 0.14 * (ay - r * 0.56)).abs();
                    let c2 = (h.z + 0.085 + 0.10 * (ay - r * 0.56)).abs();
                    if c1 < 0.017 || c2 < 0.016 {
                        col = m_col;
                    }
                }
            }
        }
        PetCoat::HuskyDog => {
            // Iconic Husky face mask: snow-white muzzle, cheeks & goggles around eyes,
            // dark slate-grey cap & center widow's-peak ("三把火" silhouette) between eyes!
            if h.x > r * 0.05 {
                let in_snout = h.x > r * 0.72 && h.z < r * 0.14;
                let in_lower_cheek = h.x > r * 0.14 && h.z < -r * 0.06 + 0.28 * (h.x - r * 0.14);
                // White goggles curving around each eye
                let eye_goggle = ((ay - r * 0.42) / (r * 0.42)).powi(2)
                    + ((h.z - r * 0.08) / (r * 0.36)).powi(2)
                    < 1.0
                    && h.x > r * 0.34;
                // Dark widow's-peak cap dipping between the two eyes
                let cap_dip = r * 0.06 + 0.95 * (ay / r).powi(2) * r;
                let in_dark_peak = h.z > cap_dip && ay < r * 0.22 && h.z > r * 0.04;
                // White twin "flame" eyebrow flares above the eyes!
                let in_flame = h.x > r * 0.44
                    && ((ay - r * 0.36) / (r * 0.14)).powi(2)
                        + ((h.z - r * 0.42) / (r * 0.13)).powi(2)
                        < 1.0;

                if in_flame || ((in_snout || in_lower_cheek || eye_goggle) && !in_dark_peak) {
                    col = ctx.pal.secondary;
                }
            }
        }
        PetCoat::CorgiDog => {
            // Iconic Corgi snow-white muzzle, lower cheeks, and vertical nose-to-forehead blaze!
            if h.x > r * 0.10 {
                let in_snout = h.x > r * 0.70 && h.z < r * 0.12;
                let in_lower_cheek = h.x > r * 0.20 && h.z < -r * 0.14 + 0.18 * (h.x - r * 0.20);
                // Tapered vertical white forehead blaze
                let blaze_w = (0.062 - 0.045 * ((h.z - 0.0) / (r * 0.72)).clamp(0.0, 1.0)).max(0.018);
                let in_blaze = h.x > r * 0.46 && h.z > -r * 0.10 && h.z < r * 0.64 && ay < blaze_w;
                // Cute light eyebrow dots above eyes
                let in_brow = h.x > r * 0.50
                    && ((ay - r * 0.43) / (r * 0.11)).powi(2)
                        + ((h.z - r * 0.37) / (r * 0.075)).powi(2)
                        < 1.0;
                if in_snout || in_lower_cheek || in_blaze || in_brow {
                    col = ctx.pal.secondary;
                }
            }
        }
        PetCoat::LaoWuCat => {
            // Iconic Lao Wu Cat symmetrical black "middle-part bangs" (中分黑刘海!)
            // Crisp white V-part opening right down the forehead center, black bangs sweeping over temples!
            let bang_col = rgb_u8(24, 24, 28);
            let part_half_w = if h.x > -0.02 {
                0.055 + 0.29 * ((r * 0.90 - h.z) / (r * 1.05)).clamp(0.0, 1.0).powf(1.25)
            } else {
                0.045
            };
            let lower_edge = r * 0.18 + 0.24 * (h.x / r).max(0.0) - 0.30 * (ay / r);
            if h.z > lower_edge && ay > part_half_w && h.x > -r * 0.58 {
                col = bang_col;
            }
        }
    }

    // 2. Nose (3D surface on front snout tip)
    if h.x > ctx.snout_tip_x - 0.11 {
        let ny = h.y;
        let nz = h.z - (ctx.snout_z + 0.025);
        if ctx.species == PetSpecies::Dog {
            let nr = (ny / 0.072).powi(2) + (nz / 0.056).powi(2);
            if nr < 1.0 {
                // Glossy wet dog nose highlight
                if ((ny + 0.020) / 0.022).powi(2) + ((nz - 0.016) / 0.015).powi(2) < 1.0 {
                    return rgb_u8(232, 238, 246);
                }
                return ctx.pal.nose;
            }
        } else {
            // Cute small inverted-triangle pink cat nose
            if nz > -0.028 && nz < 0.022 {
                let half_w = 0.038 * ((nz + 0.030) / 0.052).clamp(0.0, 1.0);
                if ny.abs() < half_w {
                    return ctx.pal.nose;
                }
            }
        }
    }

    // 3. Open Mouth (Meow / Woof / Panting)
    if ctx.mouth_open > 0.12 && h.x > ctx.snout_tip_x - 0.14 {
        let mo = ctx.mouth_open.clamp(0.0, 1.0);
        let my = h.y / (0.054 * mo).max(0.01);
        let mz = (h.z - (ctx.snout_z - 0.052)) / (0.062 * mo).max(0.01);
        if my * my + mz * mz < 1.0 {
            return if mz < -0.22 {
                rgb_u8(242, 132, 146)
            } else {
                rgb_u8(168, 42, 58)
            };
        }
    }

    // 4. Eyes evaluated in each eye's true 3D tangent plane on the skull (strictly excluded from dog snout!)
    let max_eye_x = if ctx.species == PetSpecies::Dog { r * 1.02 } else { r * 1.12 };
    if h.x > r * 0.38 && h.x < max_eye_x {
        let side = if h.y >= 0.0 { 1.0_f32 } else { -1.0_f32 };
        // Place dog eyes slightly higher & back on the brow ridge above the snout; cats lower & rounder
        let (ec, e_fwd) = if ctx.species == PetSpecies::Dog {
            (
                Vec3::new(r * 0.78, side * r * 0.49, r * 0.13),
                Vec3::new(0.84, side * 0.50, 0.14).norm(),
            )
        } else {
            (
                Vec3::new(r * 0.85, side * r * 0.43, r * 0.05),
                Vec3::new(0.88, side * 0.44, 0.05).norm(),
            )
        };
        // Tangent orthonormal basis on the skull surface at eye center
        let e_lat = e_fwd.cross(Vec3::new(0.0, 0.0, 1.0)).norm(); // horizontal along eye
        let e_up = e_lat.cross(e_fwd).norm();

        let d = h.sub(ec);
        let en = d.dot(e_fwd);
        // Restrict to the actual skull surface around the socket (prevents projecting onto protruding snout!)
        if en > -0.10 && en < 0.12 {
            let eu = d.dot(e_lat);
            let ev = d.dot(e_up);

            let eye_r = if ctx.species == PetSpecies::Cat {
                0.094
            } else if ctx.coat == PetCoat::HuskyDog {
                0.076
            } else {
                0.070
            };

            if eu.abs() < eye_r * 1.38 && ev.abs() < eye_r * 1.38 {
                if let Some(eye_col) = shade_eye(ctx, eu, ev, eye_r, side) {
                    return eye_col;
                }
            }
        }
    }

    // Subtle soft shading on chin underside
    let under = ((-h.z / r - 0.55) / 0.55).clamp(0.0, 1.0);
    if under > 0.0 {
        col = shade_rgb(col, 1.0 - 0.06 * under);
    }
    col
}

#[inline]
fn shade_eye(ctx: &ShadeCtx, eu: f32, ev: f32, eye_r: f32, side: f32) -> Option<Rgb> {
    let dark_ink = rgb_u8(24, 22, 26);

    match ctx.eyes {
        EyeStyle::Wide => {
            // Dizzy spiral eye!
            let dist = (eu * eu + ev * ev).sqrt();
            if dist < eye_r * 1.05 {
                let ang = ev.atan2(eu);
                let spiral = (dist / eye_r * 15.0 - ang * side).cos();
                return Some(if spiral > 0.05 {
                    dark_ink
                } else {
                    rgb_u8(250, 248, 244)
                });
            }
            None
        }
        EyeStyle::Happy => {
            let x = eu / eye_r;
            if x.abs() < 0.96 {
                let curve = eye_r * (0.28 - 0.55 * x * x);
                if (ev - curve).abs() < eye_r * 0.22 {
                    return Some(dark_ink);
                }
            }
            None
        }
        EyeStyle::Closed => {
            let x = eu / eye_r;
            if x.abs() < 0.96 {
                let curve = eye_r * (-0.22 + 0.44 * x * x);
                if (ev - curve).abs() < eye_r * 0.21 {
                    return Some(dark_ink);
                }
            }
            None
        }
        EyeStyle::Squint => {
            let x = eu / eye_r;
            if x.abs() < 0.92 {
                let curve = eye_r * (0.14 - 0.28 * x * x);
                if (ev - curve).abs() < eye_r * 0.20 {
                    return Some(dark_ink);
                }
            }
            None
        }
        EyeStyle::Normal | EyeStyle::Dilated | EyeStyle::Focused => {
            let is_dilated = ctx.eyes == EyeStyle::Dilated;
            let is_focused = ctx.eyes == EyeStyle::Focused;
            let is_deadpan = ctx.pal.laowu_markings && ctx.eyes == EyeStyle::Normal;

            let rx = eye_r * if is_dilated { 1.12 } else { 1.0 };
            let ry = eye_r
                * if is_dilated {
                    1.12
                } else if is_focused {
                    0.86
                } else if is_deadpan {
                    0.74
                } else {
                    1.0
                };

            // Upper eyelid slant for Lao Wu deadpan or Dog focused hunting gaze
            let lid_slope = if is_focused {
                -0.28 * side
            } else if is_deadpan {
                -0.18 * side
            } else {
                0.0
            };
            let lid_y = if is_deadpan {
                ry * 0.44 + lid_slope * eu
            } else if is_focused {
                ry * 0.48 + lid_slope * eu
            } else {
                ry * 2.0
            };

            // Crisp top eyelid bar
            if (is_deadpan || is_focused) && eu.abs() < rx * 1.16 && (ev - lid_y).abs() < eye_r * 0.18 {
                return Some(dark_ink);
            }
            if (is_deadpan || is_focused) && ev > lid_y {
                return None;
            }

            let nx = eu / rx;
            let ny = ev / ry;
            let r2 = nx * nx + ny * ny;

            // Eyeliner rim for Husky, Li Hua Cat, Lao Wu Cat, or dilated cat ambush
            let has_liner =
                ctx.coat == PetCoat::HuskyDog || ctx.coat == PetCoat::TabbyCat || ctx.pal.laowu_markings || is_dilated;
            let outer_r2 = if has_liner { 1.32 } else { 1.04 };
            if r2 > outer_r2 {
                return None;
            }
            if r2 > 1.0 {
                return Some(dark_ink);
            }

            // Specular highlight glint(s)
            let gx = (eu + rx * 0.28 * side) / (rx * 0.30);
            let gy = (ev - ry * 0.28) / (ry * 0.30);
            if gx * gx + gy * gy < 1.0 {
                return Some(rgb_u8(255, 255, 255));
            }
            if is_dilated {
                let gx2 = (eu - rx * 0.24 * side) / (rx * 0.16);
                let gy2 = (ev + ry * 0.24) / (ry * 0.16);
                if gx2 * gx2 + gy2 * gy2 < 1.0 {
                    return Some(rgb_u8(255, 255, 255));
                }
            }

            // Pupil shape: huge dilated black pupil in cat hunting, subtle vertical slit for cats, round for dogs
            let (prx, pry) = if is_dilated {
                (0.84, 0.84)
            } else if ctx.species == PetSpecies::Cat {
                (0.50, 0.64)
            } else if ctx.coat == PetCoat::HuskyDog {
                if is_focused { (0.46, 0.46) } else { (0.54, 0.54) }
            } else {
                (0.76, 0.76)
            };

            let p2 = (nx / prx).powi(2) + (ny / pry).powi(2);
            if p2 < 1.0 {
                Some(ctx.pal.eye_pupil)
            } else {
                Some(ctx.pal.eye_iris)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Build all 3D ellipsoids from the skeletal Pose
// ---------------------------------------------------------------------------
fn build_pet_ellipsoids(
    prims: &mut Vec<Ellipsoid>,
    coat: PetCoat,
    pose: &Pose,
    cs: &CamSpace,
    pivot: Vec3,
) -> ShadeCtx {
    prims.clear();
    let pal = coat.palette();
    let prop = coat.proportions();
    let species = coat.species();

    let body_pt = |v: Vec3| cs.to_cam(xform_body_point(v, pivot, pose));
    let body_dir = |d: Vec3| cs.to_cam(xform_body_dir(d, pose)).norm();
    let head_pt = |local: Vec3| cs.to_cam(head_local_to_body(local, pose, pivot));
    let head_dir = |d: Vec3| cs.to_cam(head_dir_to_body(d, pose)).norm();

    let hips_c = body_pt(pose.hips);
    let waist_c = body_pt(pose.waist);
    let chest_c = body_pt(pose.chest);
    let neck_c = body_pt(pose.neck);
    let head_c = body_pt(pose.head);

    // Body orthonormal basis in camera space (Gram-Schmidt preserves true +X/+Y/+Z signs!)
    let spine_vec = chest_c.sub(hips_c);
    let spine_len = spine_vec.len().max(0.08);
    let body_ax = spine_vec.scale(1.0 / spine_len);
    let raw_left = body_dir(Vec3::new(0.0, 1.0, 0.0));
    let raw_up = body_dir(Vec3::new(0.0, 0.0, 1.0));
    let body_ay = raw_left.sub(body_ax.scale(raw_left.dot(body_ax))).norm();
    let body_az = raw_up
        .sub(body_ax.scale(raw_up.dot(body_ax)))
        .sub(body_ay.scale(raw_up.dot(body_ay)))
        .norm();
    let body_basis = Basis3 {
        origin: hips_c,
        ax: body_ax,
        ay: body_ay,
        az: body_az,
    };

    // Head orthonormal basis in camera space (direct orthogonal transform preserves true +Z up!)
    let h_ax = head_dir(Vec3::new(1.0, 0.0, 0.0));
    let h_ay = head_dir(Vec3::new(0.0, 1.0, 0.0));
    let h_az = head_dir(Vec3::new(0.0, 0.0, 1.0));
    let head_basis = Basis3 {
        origin: head_c,
        ax: h_ax,
        ay: h_ay,
        az: h_az,
    };

    let leg_paws = [
        body_pt(pose.legs[0].paw),
        body_pt(pose.legs[1].paw),
        body_pt(pose.legs[2].paw),
        body_pt(pose.legs[3].paw),
    ];
    let leg_roots = [
        body_pt(pose.legs[0].root),
        body_pt(pose.legs[1].root),
        body_pt(pose.legs[2].root),
        body_pt(pose.legs[3].root),
    ];
    let tail_pts_cam = [
        body_pt(pose.tail[0]),
        body_pt(pose.tail[1]),
        body_pt(pose.tail[2]),
        body_pt(pose.tail[3]),
        body_pt(pose.tail[4]),
        body_pt(pose.tail[5]),
    ];

    let snout_tip_x = prop.snout_len + 0.16;
    let snout_z = -0.055;

    // Ear bases placeholder (updated below)
    let mut ear_l_basis = head_basis;
    let mut ear_r_basis = head_basis;
    let mut ear_l_len = prop.ear_len + 0.08;
    let mut ear_r_len = prop.ear_len + 0.08;
    let mut bell_center = chest_c;

    // Roll ball basis
    let (rs, rc) = pose.roll_spin_angle.sin_cos();
    let r_ax = body_ax.scale(rc).add(body_az.scale(rs)).norm();
    let r_az = body_az.scale(rc).sub(body_ax.scale(rs)).norm();
    let roll_basis = Basis3 {
        origin: waist_c,
        ax: r_ax,
        ay: body_ay,
        az: r_az,
    };

    if pose.roll_ball_amount > 0.5 {
        // Curled fuzzy 3D rolling ball with tucked spinning ears & tail bump
        prims.push(Ellipsoid::sphere(waist_c, 0.42, PART_ROLL));
        let ear_ang = pose.roll_spin_angle;
        for (idx, side) in [1.0_f32, -1.0_f32].iter().enumerate() {
            let e_pos = cs.to_cam(Vec3::new(
                ear_ang.cos() * 0.37,
                *side * 0.15,
                0.35 + ear_ang.sin() * 0.37,
            ));
            prims.push(Ellipsoid::sphere(
                e_pos,
                0.135,
                if idx == 0 { PART_EAR_L } else { PART_EAR_R },
            ));
        }
        let tail_ang = pose.roll_spin_angle + PI;
        let t_pos = cs.to_cam(Vec3::new(
            tail_ang.cos() * 0.39,
            0.0,
            0.35 + tail_ang.sin() * 0.39,
        ));
        prims.push(Ellipsoid::sphere(t_pos, 0.125, PART_TAIL_BASE + 22));
    } else {
        // 1. Torso spine (16 smooth overlapping spheres along hips -> waist -> chest)
        let torso_steps = 16;
        for i in 0..=torso_steps {
            let t = i as f32 / torso_steps as f32;
            let p = quad_bezier(hips_c, waist_c, chest_c, t);
            // Smooth hip -> waist -> chest radius profile
            let r = if t < 0.5 {
                let u = t * 2.0;
                prop.hip_r * (1.0 - u) + prop.waist_r * u
            } else {
                let u = (t - 0.5) * 2.0;
                prop.waist_r * (1.0 - u) + prop.chest_r * u
            };
            prims.push(Ellipsoid::sphere(p, r, PART_BODY));
        }

        // Plump chest ruff volume for Corgi & Husky (positioned cleanly below the collar line)
        if pal.corgi_blaze || pal.husky_mask {
            let ruff_c = chest_c
                .add(body_ax.scale(0.11))
                .add(body_az.scale(-0.07));
            prims.push(Ellipsoid::oriented(
                ruff_c,
                body_ax,
                body_ay,
                body_az,
                prop.chest_r * 0.64,
                prop.chest_r * 0.78,
                prop.chest_r * 0.68,
                PART_BODY,
            ));
        }

        // 2. Smooth neck bridge (chest -> neck -> head base)
        let neck_steps = 7;
        for i in 1..=neck_steps {
            let t = i as f32 / neck_steps as f32;
            let p = quad_bezier(chest_c, neck_c, head_c, t * 0.86);
            let r = prop.chest_r * 0.84 * (1.0 - t) + prop.head_r * 0.62 * t;
            prims.push(Ellipsoid::sphere(p, r, PART_NECK));
        }

        // 3. 3D Wrap-Around Collar + Gold Bell (for Dogs — prominent true 3D ring, zero back-bleed!)
        if pal.collar.is_some() {
            let col_center = chest_c.lerp(neck_c, 0.64);
            let col_axis = neck_c.sub(chest_c).norm();
            let col_fwd = body_ax.sub(col_axis.scale(body_ax.dot(col_axis))).norm();
            let col_left = body_ay
                .sub(col_axis.scale(body_ay.dot(col_axis)))
                .sub(col_fwd.scale(body_ay.dot(col_fwd)))
                .norm();
            let col_ring_r = prop.chest_r * 0.90;
            let tube_r = 0.068;
            let ring_segs = 16;
            for i in 0..ring_segs {
                let ang = i as f32 / ring_segs as f32 * 2.0 * PI;
                let off = col_fwd
                    .scale(ang.cos() * col_ring_r)
                    .add(col_left.scale(ang.sin() * col_ring_r));
                prims.push(Ellipsoid::sphere(col_center.add(off), tube_r, PART_COLLAR));
            }
            // Gold bell hanging cleanly at front-bottom of collar
            bell_center = col_center
                .add(col_fwd.scale(col_ring_r + 0.045))
                .add(body_az.scale(-0.08));
            prims.push(Ellipsoid::sphere(bell_center, 0.060, PART_BELL));
        }

        // 4. Four Articulated Legs (each gets its own PartId for crisp depth creases!)
        let leg_parts = [PART_LEG_FL, PART_LEG_FR, PART_LEG_BL, PART_LEG_BR];
        for (idx, leg) in pose.legs.iter().enumerate() {
            let r_c = body_pt(leg.root);
            let m_c = body_pt(leg.mid);
            let p_c = body_pt(leg.paw);
            let part = leg_parts[idx];
            let segs = 11;
            for i in 0..=segs {
                let t = i as f32 / segs as f32;
                let pos = quad_bezier(r_c, m_c, p_c, t);
                let rad = prop.leg_r_top * (1.0 - t) + prop.leg_r_paw * t;
                prims.push(Ellipsoid::sphere(pos, rad, part));
            }
            // Cute slightly forward-plumped paw pad ellipsoid
            let paw_c = p_c.add(body_ax.scale(0.03));
            prims.push(Ellipsoid::oriented(
                paw_c,
                body_ax,
                body_ay,
                body_az,
                prop.leg_r_paw * 1.18,
                prop.leg_r_paw * 1.02,
                prop.leg_r_paw * 0.92,
                part,
            ));
        }

        // 5. Expressive 3D Tail (25 smooth segments or Corgi peach nub)
        if prop.short_nub_tail {
            let pa = tail_pts_cam[0];
            let pb = tail_pts_cam[4];
            for i in 0..=4 {
                let t = i as f32 / 4.0;
                let pos = pa.lerp(pb, t);
                let rad = prop.tail_r_base * (1.0 - t) + prop.tail_r_tip * t;
                prims.push(Ellipsoid::sphere(pos, rad, PART_TAIL_BASE + i as u8));
            }
        } else {
            // Sample smoothly along the 6-point tail spline using Catmull-Rom / piecewise quadratic
            for i in 0..TAIL_SEGS {
                let u = i as f32 / (TAIL_SEGS - 1) as f32;
                let scaled = u * 5.0;
                let seg = (scaled.floor() as usize).min(4);
                let lt = scaled - seg as f32;
                let p0 = tail_pts_cam[seg.saturating_sub(1)];
                let p1 = tail_pts_cam[seg];
                let p2 = tail_pts_cam[(seg + 1).min(5)];
                let p3 = tail_pts_cam[(seg + 2).min(5)];
                let pos = catmull_rom(p0, p1, p2, p3, lt);
                let rad = prop.tail_r_base * (1.0 - u) + prop.tail_r_tip * u;
                prims.push(Ellipsoid::sphere(pos, rad, PART_TAIL_BASE + i as u8));
            }
        }

        // 6. Head Skull + Soft Cheeks + Species Snout (all PART_HEAD for seamless face shading!)
        prims.push(Ellipsoid::oriented(
            head_c,
            h_ax,
            h_ay,
            h_az,
            prop.head_r * 0.98,
            prop.head_r * 1.06,
            prop.head_r * 0.95,
            PART_HEAD,
        ));
        // Subtle fluffy lower cheek cushions
        for side in [-1.0_f32, 1.0_f32] {
            let ck = head_pt(Vec3::new(0.06, side * prop.head_r * 0.36, -prop.head_r * 0.16));
            prims.push(Ellipsoid::sphere(ck, prop.head_r * 0.66, PART_HEAD));
        }

        // Snout / Muzzle volume
        if species == PetSpecies::Dog {
            let snout_steps = 5;
            let s_a = head_pt(Vec3::new(prop.head_r * 0.34, 0.0, snout_z + 0.01));
            let s_b = head_pt(Vec3::new(snout_tip_x, 0.0, snout_z));
            for i in 0..=snout_steps {
                let t = i as f32 / snout_steps as f32;
                let pos = s_a.lerp(s_b, t);
                let rad = prop.snout_r * (1.06 - 0.24 * t);
                prims.push(Ellipsoid::oriented(
                    pos,
                    h_ax,
                    h_ay,
                    h_az,
                    rad * 1.05,
                    rad * 1.02,
                    rad * 0.88,
                    PART_HEAD,
                ));
            }
        } else {
            // Subtle cute feline muzzle pillow
            let muzzle_c = head_pt(Vec3::new(prop.head_r * 0.64, 0.0, -0.055));
            prims.push(Ellipsoid::oriented(
                muzzle_c,
                h_ax,
                h_ay,
                h_az,
                prop.snout_r * 0.90,
                prop.snout_r * 1.12,
                prop.snout_r * 0.78,
                PART_HEAD,
            ));
        }

        // Happy panting pink dog tongue (independent PART_TONGUE!)
        if pose.tongue_out > 0.15 {
            let to = pose.tongue_out.clamp(0.0, 1.0);
            let t_a = head_pt(Vec3::new(snout_tip_x - 0.03, 0.0, snout_z - 0.045));
            let t_b = head_pt(Vec3::new(
                snout_tip_x + 0.01,
                0.0,
                snout_z - 0.115 - 0.065 * to,
            ));
            for i in 0..=3 {
                let t = i as f32 / 3.0;
                let pos = t_a.lerp(t_b, t);
                let rad = (0.040 - 0.006 * t) * to;
                prims.push(Ellipsoid::oriented(
                    pos,
                    h_ax,
                    h_ay,
                    h_az,
                    rad * 0.75,
                    rad * 1.05,
                    rad * 1.0,
                    PART_TONGUE,
                ));
            }
        }

        // 7. Volumetric 3D Sculpted Ears (12 tapered oriented ellipsoids per ear -> plump at ALL 360°!)
        for (idx, side) in [1.0_f32, -1.0_f32].iter().enumerate() {
            let side = *side;
            let part = if idx == 0 { PART_EAR_L } else { PART_EAR_R };
            let twitch = if side > 0.0 { pose.ear_twitch * 0.18 } else { 0.0 };
            let airplane_drop = if pal.laowu_markings { 0.16 } else { 0.0 };

            let root_local = Vec3::new(-0.01, side * prop.head_r * 0.54, prop.head_r * 0.62);
            let tip_local = Vec3::new(
                0.02 - pose.ear_droop * 0.10,
                side * (prop.head_r * prop.ear_spread + twitch * 0.22),
                prop.head_r * 0.84 + prop.ear_len - pose.ear_droop * 0.10 - airplane_drop,
            );
            let root_c = head_pt(root_local);
            let tip_c = head_pt(tip_local);
            let ear_vec = tip_c.sub(root_c);
            let e_len = ear_vec.len().max(0.05);
            let e_az = ear_vec.scale(1.0 / e_len);
            // Gram-Schmidt preserves true ear-front (+h_ax) and lateral (+h_ay) directions!
            let e_ax = h_ax.sub(e_az.scale(h_ax.dot(e_az))).norm();
            let e_ay = h_ay
                .sub(e_az.scale(h_ay.dot(e_az)))
                .sub(e_ax.scale(h_ay.dot(e_ax)))
                .norm();
            let basis = Basis3 {
                origin: root_c,
                ax: e_ax,
                ay: e_ay,
                az: e_az,
            };
            if idx == 0 {
                ear_l_basis = basis;
                ear_l_len = e_len;
            } else {
                ear_r_basis = basis;
                ear_r_len = e_len;
            }

            let tip_r_mul = if coat == PetCoat::CorgiDog { 0.36 } else { 0.20 };
            let ear_steps = 11;
            for j in 0..=ear_steps {
                let f = j as f32 / ear_steps as f32;
                let pos = root_c.lerp(tip_c, f);
                let w_lat = prop.ear_width * (0.94 * (1.0 - f) + tip_r_mul * f).max(0.024);
                let w_thick = prop.ear_width * (0.58 * (1.0 - f) + tip_r_mul * 0.72 * f).max(0.018);
                let w_len = e_len * 0.14;
                prims.push(Ellipsoid::oriented(
                    pos, e_ax, e_ay, e_az, w_thick, w_lat, w_len, part,
                ));
            }
        }
    }

    ShadeCtx {
        coat,
        species,
        pal,
        prop,
        seam: ShadeCtx::seam_color(coat, &pal),
        eyes: pose.eyes,
        mouth_open: pose.mouth_open,
        head_basis,
        body_basis,
        spine_len,
        ear_l_basis,
        ear_r_basis,
        ear_l_len,
        ear_r_len,
        ear_width: prop.ear_width,
        leg_paws,
        leg_roots,
        tail_up_cam: body_az,
        tail_pts_cam,
        waist_z: waist_c.z,
        snout_tip_x,
        snout_z,
        roll_basis,
        bell_center,
    }
}

#[inline]
fn catmull_rom(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32) -> Vec3 {
    let t2 = t * t;
    let t3 = t2 * t;
    let a = p1.scale(2.0);
    let b = p2.sub(p0).scale(t);
    let c = p0
        .scale(2.0)
        .sub(p1.scale(5.0))
        .add(p2.scale(4.0))
        .sub(p3)
        .scale(t2);
    let d = p0
        .scale(-1.0)
        .add(p1.scale(3.0))
        .sub(p2.scale(3.0))
        .add(p3)
        .scale(t3);
    a.add(b).add(c).add(d).scale(0.5)
}

// ---------------------------------------------------------------------------
// Crease rules: where should depth-discontinuity inner outlines appear?
// ---------------------------------------------------------------------------
#[inline]
fn should_crease(a: u8, b: u8, dz: f32, thresh: f32) -> bool {
    if b == PART_NONE || a == b || dz <= thresh {
        return false;
    }
    // Keep neck smoothly blended into torso, and keep adjacent tail segments seamless
    if (a == PART_NECK && b == PART_BODY) || (a == PART_BODY && b == PART_NECK) {
        return false;
    }
    if is_tail(a) && is_tail(b) {
        return false;
    }
    // Don't draw heavy crease along ear roots melting into skull (unless ear clearly projects forward)
    if (is_ear(a) && b == PART_HEAD) || (a == PART_HEAD && is_ear(b)) {
        return dz > thresh * 2.2;
    }
    true
}

/// Renders the entire 3D pet body + merged sticker outline into `dst`.
pub fn render_pet_zbuffer(
    dst: &mut Pixmap,
    coat: PetCoat,
    pose: &Pose,
    cam: &Camera,
    pivot: Vec3,
    opts: RenderOptions,
) {
    let dst_w = dst.width() as i32;
    let dst_h = dst.height() as i32;
    if dst_w <= 0 || dst_h <= 0 || opts.scale <= 0.5 {
        return;
    }

    let cs = CamSpace::from_camera(cam);
    // 3x supersampling on tiny tray icons for razor-sharp edges; 2x SSAA on desktop/previews for 60fps
    let ss: i32 = if opts.scale < 24.0 { 3 } else { 2 };

    ZBUF.with(|cell| {
        let mut zb = cell.borrow_mut();

        // 1. Collect all 3D ellipsoids & precompute shader frames
        let ctx = build_pet_ellipsoids(&mut zb.prims, coat, pose, &cs, pivot);
        if zb.prims.is_empty() {
            return;
        }

        // 2. Compute tight screen-space bounding box of all ellipsoids + outline margin
        let rim_extra = if ctx.pal.outline_rim.is_some() { 1.35 } else { 0.0 };
        let outline_px = opts.outline_px.max(1.0);
        let pad_px = (outline_px + rim_extra).ceil() as i32 + 3;

        let mut sx_min = f32::INFINITY;
        let mut sy_min = f32::INFINITY;
        let mut sx_max = f32::NEG_INFINITY;
        let mut sy_max = f32::NEG_INFINITY;
        for e in &zb.prims {
            let (cx, cy) = cs.screen_xy(e.center);
            let rx = e.rx_cam * cs.scale;
            let ry = e.ry_cam * cs.scale;
            if cx - rx < sx_min { sx_min = cx - rx; }
            if cx + rx > sx_max { sx_max = cx + rx; }
            if cy - ry < sy_min { sy_min = cy - ry; }
            if cy + ry > sy_max { sy_max = cy + ry; }
        }

        let rx0 = (sx_min.floor() as i32 - pad_px).max(0);
        let ry0 = (sy_min.floor() as i32 - pad_px).max(0);
        let rx1 = (sx_max.ceil() as i32 + pad_px).min(dst_w - 1);
        let ry1 = (sy_max.ceil() as i32 + pad_px).min(dst_h - 1);
        if rx1 < rx0 || ry1 < ry0 {
            return;
        }

        let rw = rx1 - rx0 + 1;
        let rh = ry1 - ry0 + 1;
        let bw = (rw * ss) as usize;
        let bh = (rh * ss) as usize;
        let total = bw * bh;
        zb.prepare(total);

        let inv_ss_scale = 1.0 / (cs.scale * ss as f32);
        let base_u = (rx0 as f32 - cs.origin_x) / cs.scale + 0.5 * inv_ss_scale;
        let base_v = (ry0 as f32 - cs.origin_y) / cs.scale + 0.5 * inv_ss_scale;
        let ss_scale = cs.scale * ss as f32;

        // 3. Rasterize every oriented 3D ellipsoid into the supersampled Z-Buffer
        let mut px_min = bw as i32;
        let mut py_min = bh as i32;
        let mut px_max = -1_i32;
        let mut py_max = -1_i32;

        let bwi = bw as i32;
        let bhi = bh as i32;

        let ZScratch {
            depth,
            parts,
            rgba,
            prims,
            rim_lut,
        } = &mut *zb;

        for e in prims.iter() {
            let cx = (e.center.x * cs.scale + cs.origin_x - rx0 as f32) * ss as f32 - 0.5;
            let cy = (e.center.y * cs.scale + cs.origin_y - ry0 as f32) * ss as f32 - 0.5;
            let half_x = e.rx_cam * ss_scale + 1.0;
            let half_y = e.ry_cam * ss_scale + 1.0;

            let x0 = ((cx - half_x).floor() as i32).max(0);
            let x1 = ((cx + half_x).ceil() as i32).min(bwi - 1);
            let y0 = ((cy - half_y).floor() as i32).max(0);
            let y1 = ((cy + half_y).ceil() as i32).min(bhi - 1);
            if x1 < x0 || y1 < y0 {
                continue;
            }
            if x0 < px_min { px_min = x0; }
            if x1 > px_max { px_max = x1; }
            if y0 < py_min { py_min = y0; }
            if y1 > py_max { py_max = y1; }

            let qxx = e.qxx;
            let qyy = e.qyy;
            let qxy = e.qxy;
            let zx = e.zx;
            let zy = e.zy;
            let inv_zz = e.inv_zz;
            let cz = e.center.z;
            let part = e.part;

            for y in y0..=y1 {
                let dy = (y as f32 - cy) * inv_ss_scale;
                let line = 1.0 - qyy * dy * dy;
                let skew = qxy * dy;
                let z_row = cz + zy * dy;
                let row = y as usize * bw;
                let mut dx = (x0 as f32 - cx) * inv_ss_scale;
                for x in x0..=x1 {
                    let inside = line - dx * (qxx * dx + skew);
                    if inside > 0.0 {
                        let z = z_row + zx * dx + (inside * inv_zz).sqrt();
                        let idx = row + x as usize;
                        if parts[idx] == PART_NONE || z > depth[idx] {
                            parts[idx] = part;
                            depth[idx] = z;
                        }
                    }
                    dx += inv_ss_scale;
                }
            }
        }

        if px_max < px_min || py_max < py_min {
            return;
        }

        // 4. Fast scanline-run circular sticker outline dilation (with optional grey outer rim)
        let mut draw_outline_pass = |rad_px: f32, color: Rgb| {
            let r_ss = (rad_px * ss as f32).round() as i32;
            if r_ss <= 0 {
                return;
            }
            rim_lut.clear();
            let r2 = r_ss * r_ss;
            for j in 0..=r_ss {
                rim_lut.push(((r2 - j * j) as f32).sqrt().round() as i32);
            }
            let packed = pack_rgb(color);
            for y in py_min..=py_max {
                let row = y as usize * bw;
                let mut x = px_min;
                while x <= px_max {
                    if parts[row + x as usize] == PART_NONE {
                        x += 1;
                        continue;
                    }
                    let lo = x;
                    while x <= px_max && parts[row + x as usize] != PART_NONE {
                        x += 1;
                    }
                    let hi = x;
                    for dy in -r_ss..=r_ss {
                        let ty = y + dy;
                        if ty < 0 || ty >= bhi {
                            continue;
                        }
                        let d = rim_lut[dy.abs() as usize];
                        let sx0 = (lo - d).max(0) as usize;
                        let sx1 = (hi + d).min(bwi) as usize;
                        let trow = ty as usize * bw;
                        rgba[trow + sx0..trow + sx1].fill(packed);
                    }
                }
            }
        };

        if let Some(rim_c) = ctx.pal.outline_rim {
            draw_outline_pass(outline_px + rim_extra, rim_c);
        }
        draw_outline_pass(outline_px, Rgb::new(255, 255, 255));

        // 5. Per-pixel 3D surface shading + depth-discontinuity inner crease lines!
        let crease_step = (ss - 1).max(1) as usize;
        let crease_thresh = 0.070;
        let seam_col = ctx.seam;

        for y in py_min..=py_max {
            let yu = y as usize;
            let row = yu * bw;
            let v = base_v + y as f32 * inv_ss_scale;
            let mut u = base_u + px_min as f32 * inv_ss_scale;
            for x in px_min..=px_max {
                let xu = x as usize;
                let idx = row + xu;
                let part = parts[idx];
                if part != PART_NONE {
                    let z = depth[idx];
                    let p_cam = Vec3::new(u, v, z);
                    let mut col = shade_pixel(&ctx, p_cam, part);

                    // Check 4-neighborhood for true 3D depth separation -> soft crisp inner crease!
                    let mut max_dz = 0.0_f32;
                    if xu >= crease_step {
                        let ni = idx - crease_step;
                        let dz = z - depth[ni];
                        if should_crease(part, parts[ni], dz, crease_thresh) && dz > max_dz {
                            max_dz = dz;
                        }
                    }
                    if xu + crease_step < bw {
                        let ni = idx + crease_step;
                        let dz = z - depth[ni];
                        if should_crease(part, parts[ni], dz, crease_thresh) && dz > max_dz {
                            max_dz = dz;
                        }
                    }
                    if yu >= crease_step {
                        let ni = idx - crease_step * bw;
                        let dz = z - depth[ni];
                        if should_crease(part, parts[ni], dz, crease_thresh) && dz > max_dz {
                            max_dz = dz;
                        }
                    }
                    if yu + crease_step < bh {
                        let ni = idx + crease_step * bw;
                        let dz = z - depth[ni];
                        if should_crease(part, parts[ni], dz, crease_thresh) && dz > max_dz {
                            max_dz = dz;
                        }
                    }

                    if max_dz > crease_thresh {
                        let blend = ((max_dz - crease_thresh) / 0.13).clamp(0.36, 0.82);
                        col = lerp_rgb(col, seam_col, blend);
                    }

                    rgba[idx] = pack_rgb(col);
                }
                u += inv_ss_scale;
            }
        }

        // 6. Box-filter downsample (ss x ss -> 1px) & premultiplied alpha-over blend onto `dst`
        let ddata = dst.data_mut();
        let dst_stride = dst_w as usize;
        let ss_u = ss as usize;
        let ss_area = (ss * ss) as u32;

        for dy in 0..(rh as usize) {
            let sy_base = dy * ss_u;
            let dst_row = (ry0 as usize + dy) * dst_stride;
            for dx in 0..(rw as usize) {
                let sx_base = dx * ss_u;
                let mut sr: u32 = 0;
                let mut sg: u32 = 0;
                let mut sb: u32 = 0;
                let mut sa: u32 = 0;

                for oy in 0..ss_u {
                    let srow = (sy_base + oy) * bw + sx_base;
                    for ox in 0..ss_u {
                        let c = rgba[srow + ox];
                        let a = c >> 24;
                        if a != 0 {
                            sr += c & 0xFF;
                            sg += (c >> 8) & 0xFF;
                            sb += (c >> 16) & 0xFF;
                            sa += a;
                        }
                    }
                }

                if sa == 0 {
                    continue;
                }

                // Premultiplied source RGBA (each subpixel was either 0 or opaque 255)
                let pr = (sr / ss_area) as u32;
                let pg = (sg / ss_area) as u32;
                let pb = (sb / ss_area) as u32;
                let pa = (sa / ss_area) as u32;

                let di = (dst_row + rx0 as usize + dx) * 4;
                if pa >= 255 {
                    ddata[di] = pr as u8;
                    ddata[di + 1] = pg as u8;
                    ddata[di + 2] = pb as u8;
                    ddata[di + 3] = 255;
                } else {
                    let inv_a = 255 - pa;
                    ddata[di] = (pr + (ddata[di] as u32 * inv_a + 127) / 255).min(255) as u8;
                    ddata[di + 1] = (pg + (ddata[di + 1] as u32 * inv_a + 127) / 255).min(255) as u8;
                    ddata[di + 2] = (pb + (ddata[di + 2] as u32 * inv_a + 127) / 255).min(255) as u8;
                    ddata[di + 3] = (pa + (ddata[di + 3] as u32 * inv_a + 127) / 255).min(255) as u8;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{evaluate_pose, AnimClip};

    #[test]
    fn basis_preserves_world_up_and_renders_all_coats_nonzero() {
        let cam = Camera::new(-PI * 0.5, 48.0, 120.0, 140.0);
        let cs = CamSpace::from_camera(&cam);
        let pose = evaluate_pose(PetCoat::LaoWuCat, AnimClip::Idle, 0.0);
        let pivot = Vec3::new(0.0, 0.0, 0.32);

        let mut prims = Vec::new();
        let ctx = build_pet_ellipsoids(&mut prims, PetCoat::LaoWuCat, &pose, &cs, pivot);

        // Verify head_basis +Z maps to positive world +Z (never flipped upside down!)
        let world_up_cam = cs.to_cam(Vec3::new(0.0, 0.0, 1.0)).norm();
        assert!(
            ctx.head_basis.az.dot(world_up_cam) > 0.85,
            "head_basis.az must align with world +Z, got dot={}",
            ctx.head_basis.az.dot(world_up_cam)
        );
        assert!(
            ctx.body_basis.az.dot(world_up_cam) > 0.70,
            "body_basis.az must align with world +Z, got dot={}",
            ctx.body_basis.az.dot(world_up_cam)
        );

        // Verify all 5 coats render rich non-empty pixels across front, side, and back views
        for coat in PetCoat::ALL {
            for yaw in [-PI * 0.5, 0.0, PI * 0.5] {
                let mut pm = Pixmap::new(240, 240).unwrap();
                let pose = evaluate_pose(coat, AnimClip::Walk, 0.35);
                let c = Camera::new(yaw, 48.0, 120.0, 150.0);
                render_pet_zbuffer(&mut pm, coat, &pose, &c, pivot, RenderOptions::default());
                let opaque = pm.data().chunks_exact(4).filter(|px| px[3] > 200).count();
                assert!(
                    opaque > 800,
                    "coat {:?} at yaw {:.2} rendered too few pixels: {}",
                    coat,
                    yaw,
                    opaque
                );
            }
        }
    }
}
