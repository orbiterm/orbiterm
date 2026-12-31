//! The map's camera: where it is, what it sees, the maths of picking, and its flights (home, shake).
use super::base::*;
use orbiterm_gpu::glam::{Mat4, Quat, Vec2, Vec3};

pub const FOV: f32 = 40.0;
pub const NEAR: f32 = 2.0;
pub const FAR: f32 = 12000.0;
pub const MIN_DIST: f32 = 110.0;
pub const MAX_DIST: f32 = 2600.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Ray {
    pub origin: Vec3,
    pub dir: Vec3,
}

impl Ray {
    /// Where the ray meets the plane through `point` with `normal`, if in front.
    pub fn plane(&self, point: Vec3, normal: Vec3) -> Option<Vec3> {
        let d = normal.dot(self.dir);
        if d.abs() < 1e-9 {
            return None;
        }
        let t = normal.dot(point - self.origin) / d;
        (t >= 0.0).then(|| self.origin + self.dir * t)
    }
}

/// Position, aim and the numbers derived from them for the frame.
#[derive(Clone, Debug)]
pub struct Cam {
    pub pos: Vec3,
    pub target: Vec3,
    pub w: f32,
    pub h: f32,
    pub dpr: f32,
    pub right: Vec3,
    pub up: Vec3,
    pub fwd: Vec3,
    pub dist: f32,
    pub focal: f32,
    pub fit: f32,
    view_proj: Mat4,
}

impl Default for Cam {
    fn default() -> Self {
        let mut c = Cam {
            pos: spherical(800.0, k::POLAR, 0.0),
            target: Vec3::ZERO,
            w: 0.0,
            h: 0.0,
            dpr: 1.0,
            right: Vec3::X,
            up: Vec3::Y,
            fwd: Vec3::NEG_Z,
            dist: 1.0,
            focal: 1.0,
            fit: 800.0,
            view_proj: Mat4::IDENTITY,
        };
        c.update();
        c
    }
}

impl Cam {
    pub fn aspect(&self) -> f32 {
        if self.h > 0.0 { self.w / self.h } else { 1.0 }
    }
    /// The basis, the focal length in px and the matrices, from `pos`, `target` and the size.
    pub fn update(&mut self) {
        let mut z = self.pos - self.target;
        if z.length_squared() < 1e-12 {
            z = Vec3::Z;
        }
        let z = z.normalize();
        let mut x = Vec3::Y.cross(z);
        if x.length_squared() < 1e-12 {
            x = Vec3::X;
        }
        let x = x.normalize();
        let y = z.cross(x);
        self.right = x;
        self.up = y;
        self.fwd = -z;
        self.dist = self.pos.distance(self.target);
        self.focal = self.h.max(1.0) / 2.0 / (FOV.to_radians() / 2.0).tan();
        let view = Mat4::from_rotation_translation(self.quat(), self.pos).inverse();
        self.view_proj = Mat4::perspective_rh_gl(FOV.to_radians(), self.aspect(), NEAR, FAR) * view;
    }
    /// The eye moved without turning (a shake): distance and matrices follow, the basis stays.
    pub fn shift(&mut self) {
        self.dist = self.pos.distance(self.target);
        let view = Mat4::from_rotation_translation(self.quat(), self.pos).inverse();
        self.view_proj = Mat4::perspective_rh_gl(FOV.to_radians(), self.aspect(), NEAR, FAR) * view;
    }
    /// The camera's turn, for the scene.
    pub fn quat(&self) -> Quat {
        Quat::from_mat3(&orbiterm_gpu::glam::Mat3::from_cols(self.right, self.up, -self.fwd))
    }
    pub fn view_proj(&self) -> Mat4 {
        self.view_proj
    }
    /// A world point in px of the map's box; `z` is the depth in -1..1 (outside it: not in sight).
    pub fn to_screen(&self, p: Vec3) -> Vec3 {
        let n = self.view_proj.project_point3(p);
        Vec3::new((n.x * 0.5 + 0.5) * self.w, (-n.y * 0.5 + 0.5) * self.h, n.z)
    }
    /// How many pixels a world unit is at `p` (0 behind the eye).
    pub fn px_per_unit(&self, p: Vec3) -> f32 {
        let d = (p - self.pos).dot(self.fwd);
        if d > 1.0 { self.focal / d } else { 0.0 }
    }
    /// The ray through a pixel of the map's box.
    pub fn ray(&self, m: Vec2) -> Ray {
        let ndc = Vec3::new(m.x / self.w * 2.0 - 1.0, -(m.y / self.h) * 2.0 + 1.0, 0.5);
        let p = self.view_proj.inverse().project_point3(ndc);
        Ray { origin: self.pos, dir: (p - self.pos).normalize() }
    }
    /// The point `ndc` looks at in the plane `D` units ahead (for parking).
    pub fn unproject(&self, x: f32, y: f32) -> Vec3 {
        self.view_proj.inverse().project_point3(Vec3::new(x, y, 0.5))
    }
    /// Half the height of the default view, in world units at the core.
    pub fn half_view(&self) -> f32 {
        self.fit * (FOV / 2.0).to_radians().tan()
    }
    /// The nearest default distance that holds the stations and the orbits in view.
    pub fn fit_distance(&self) -> f32 {
        let vf = (FOV / 2.0).to_radians();
        let hf = (vf.tan() * self.aspect()).atan();
        let d_h = (k::STATION_R + 30.0) / (hf.tan() * 0.74);
        let d_v = (k::ATOM_R + 3.0 * k::ATOM_STEP + k::HEX + 30.0) / (vf.tan() * 0.86);
        clamp(d_h.max(d_v), 320.0, 2200.0)
    }
    pub fn view_at(dist: f32, polar: f32, az: f32) -> Vec3 {
        spherical(dist, polar, az)
    }
}

/// A flight of the camera from one view to another.
#[derive(Clone, Debug)]
pub struct Flight {
    pub t0: f64,
    pub ms: f64,
    pub from_t: Vec3,
    pub to_t: Vec3,
    pub from_p: Vec3,
    pub to_p: Vec3,
}

impl Flight {
    pub fn new(now: f64, ms: f64, cam: &Cam, target: Vec3, pos: Vec3) -> Flight {
        Flight { t0: now, ms, from_t: cam.target, to_t: target, from_p: cam.pos, to_p: pos }
    }
    /// Moves the camera to where the flight is at `now`; true when it has arrived.
    pub fn step(&self, now: f64, cam: &mut Cam) -> bool {
        let u = clamp(((now - self.t0) / self.ms) as f32, 0.0, 1.0);
        let e = ease_in_out(u);
        cam.target = lerp3(self.from_t, self.to_t, e);
        // swing round in spherical coordinates instead of cutting through the scene
        let (ra, pa, ta) = to_spherical(self.from_p - self.from_t);
        let (rb, pb, tb) = to_spherical(self.to_p - self.to_t);
        let mut dt = tb - ta;
        if dt > PI {
            dt -= TAU;
        }
        if dt < -PI {
            dt += TAU;
        }
        cam.pos = spherical(lerp(ra, rb, e), lerp(pa, pb, e), ta + dt * e) + cam.target;
        u >= 1.0
    }
}

/// A jolt: the camera shakes for a moment around where it is.
#[derive(Clone, Debug, Default)]
pub struct Shake {
    pub until: f64,
    pub amp: f32,
    pub ms: f64,
    pub off: Vec3,
}

impl Shake {
    pub fn start(&mut self, now: f64, amp: f32, ms: f64) {
        self.amp = amp;
        self.ms = ms;
        self.until = now + ms;
    }
    /// Last frame's shake comes off before anything moves the camera.
    pub fn remove(&mut self, cam: &mut Cam) {
        cam.pos -= self.off;
        self.off = Vec3::ZERO;
    }
    pub fn apply(&mut self, now: f64, rng: &mut Rng, cam: &mut Cam) {
        if now < self.until {
            let u = ((self.until - now) / self.ms) as f32;
            self.off = Vec3::new(rng.next() - 0.5, rng.next() - 0.5, rng.next() - 0.5) * (2.0 * self.amp * u);
            cam.pos += self.off;
        }
    }
}

/// The pan is kept within 700 units of the core.
pub fn clamp_pan(cam: &mut Cam) {
    let l = cam.target.length();
    if l > 700.0 {
        let d = cam.target * (700.0 / l) - cam.target;
        cam.target += d;
        cam.pos += d;
    }
}

/// The two spots of the view a ray passes over the ground, for the minimap's frame.
pub fn ground_point(cam: &Cam, nx: f32, ny: f32) -> Vec3 {
    let ray = cam.ray(Vec2::new((nx + 1.0) / 2.0 * cam.w, (1.0 - ny) / 2.0 * cam.h));
    let t = if ray.dir.y < -0.02 { -ray.origin.y / ray.dir.y } else { 3000.0 };
    let mut p = ray.origin + ray.dir * t.min(3000.0);
    p.y = 0.0;
    p
}
