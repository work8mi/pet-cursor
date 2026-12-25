use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    #[inline]
    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    #[inline]
    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }

    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    #[allow(dead_code)]
    #[inline]
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    #[inline]
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }

    #[inline]
    pub fn norm(self) -> Self {
        let l = self.len();
        if l > 1e-6 {
            self.scale(1.0 / l)
        } else {
            Self::new(1.0, 0.0, 0.0)
        }
    }

    #[inline]
    pub fn lerp(self, o: Self, t: f32) -> Self {
        Self::new(
            self.x + (o.x - self.x) * t,
            self.y + (o.y - self.y) * t,
            self.z + (o.z - self.z) * t,
        )
    }

    /// Rotate around local X axis (roll)
    #[inline]
    pub fn rot_x(self, rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self::new(self.x, self.y * c - self.z * s, self.y * s + self.z * c)
    }

    /// Rotate around local Y axis (pitch: positive pitches nose down)
    #[inline]
    pub fn rot_y(self, rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self::new(self.x * c + self.z * s, self.y, -self.x * s + self.z * c)
    }

    /// Rotate around local Z axis (yaw)
    #[inline]
    pub fn rot_z(self, rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self::new(self.x * c - self.y * s, self.x * s + self.y * c, self.z)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Projected {
    pub x: f32,
    pub y: f32,
    /// Smaller depth = closer to camera
    #[allow(dead_code)]
    pub depth: f32,
}

/// Isometric-like 3/4 camera looking from negative-Y, positive-Z toward origin.
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub scale: f32,
    pub origin_x: f32,
    pub origin_y: f32,
}

impl Camera {
    pub fn new(yaw: f32, scale: f32, origin_x: f32, origin_y: f32) -> Self {
        Self {
            yaw,
            pitch: 28.0_f32.to_radians(),
            scale,
            origin_x,
            origin_y,
        }
    }

    #[inline]
    pub fn rotate_world(&self, p: Vec3) -> Vec3 {
        p.rot_z(self.yaw)
    }

    #[inline]
    pub fn project(&self, local: Vec3) -> Projected {
        let w = self.rotate_world(local);
        let (sp, cp) = self.pitch.sin_cos();
        let sx = self.origin_x + w.x * self.scale;
        let sy = self.origin_y - (w.y * sp + w.z * cp) * self.scale;
        let depth = w.y * cp - w.z * sp;
        Projected { x: sx, y: sy, depth }
    }

    #[inline]
    pub fn project_ground(&self, local: Vec3) -> Projected {
        self.project(Vec3::new(local.x, local.y, 0.0))
    }

    /// Camera forward direction in world space (points away from viewer)
    #[allow(dead_code)]
    #[inline]
    pub fn forward_world(&self) -> Vec3 {
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(0.0, cp, -sp)
    }

    /// Visibility cosine (>0 means normal faces the camera)
    #[allow(dead_code)]
    #[inline]
    pub fn facing_camera(&self, local_normal: Vec3) -> f32 {
        let wn = self.rotate_world(local_normal).norm();
        let to_cam = self.forward_world().scale(-1.0);
        wn.dot(to_cam)
    }
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn clamp01(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

#[inline]
pub fn smoothstep(t: f32) -> f32 {
    let t = clamp01(t);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn ping_pong(t: f32) -> f32 {
    let u = clamp01(t);
    if u < 0.5 {
        smoothstep(u * 2.0)
    } else {
        smoothstep((1.0 - u) * 2.0)
    }
}

#[inline]
pub fn wave(t: f32) -> f32 {
    (t * 2.0 * PI).sin()
}
