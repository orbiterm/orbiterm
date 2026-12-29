//! Cameras, rays, picking helpers and OrbitControls' maths.
use glam::{Mat4, Quat, Vec2, Vec3};

#[derive(Clone, Copy, Debug)]
pub enum Projection {
    /// Vertical field of view in degrees.
    Perspective { fov_deg: f32, aspect: f32, near: f32, far: f32 },
    Orthographic { left: f32, right: f32, top: f32, bottom: f32, near: f32, far: f32 },
}

#[derive(Clone, Debug)]
pub struct Camera {
    pub projection: Projection,
    pub position: Vec3,
    pub rotation: Quat,
    /// Zoom as three's `camera.zoom` (divides the field of view / ortho extent).
    pub zoom: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: Vec3,
    pub dir: Vec3,
}

impl Camera {
    pub fn perspective(fov_deg: f32, aspect: f32, near: f32, far: f32) -> Camera {
        Camera { projection: Projection::Perspective { fov_deg, aspect, near, far }, position: Vec3::ZERO, rotation: Quat::IDENTITY, zoom: 1.0 }
    }
    pub fn orthographic(left: f32, right: f32, top: f32, bottom: f32, near: f32, far: f32) -> Camera {
        Camera { projection: Projection::Orthographic { left, right, top, bottom, near, far }, position: Vec3::ZERO, rotation: Quat::IDENTITY, zoom: 1.0 }
    }
    pub fn set_aspect(&mut self, aspect: f32) {
        if let Projection::Perspective { aspect: a, .. } = &mut self.projection {
            *a = aspect;
        }
    }
    /// Place at `eye` looking at `target` (three's `lookAt`).
    pub fn look_at(&mut self, eye: Vec3, target: Vec3, up: Vec3) {
        self.position = eye;
        self.rotation = Quat::from_mat4(&Mat4::look_at_rh(eye, target, up).inverse()).normalize();
    }
    /// World to camera.
    pub fn view(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.rotation, self.position).inverse()
    }
    /// Camera to clip, depth 0..1 (wgpu).
    pub fn projection_matrix(&self) -> Mat4 {
        match self.projection {
            Projection::Perspective { fov_deg, aspect, near, far } => {
                let half = (fov_deg.to_radians() * 0.5).tan() / self.zoom;
                Mat4::perspective_rh(2.0 * half.atan(), aspect, near, far)
            }
            Projection::Orthographic { left, right, top, bottom, near, far } => {
                let dx = (right - left) / (2.0 * self.zoom);
                let dy = (top - bottom) / (2.0 * self.zoom);
                let cx = (right + left) / 2.0;
                let cy = (top + bottom) / 2.0;
                Mat4::orthographic_rh(cx - dx, cx + dx, cy - dy, cy + dy, near, far)
            }
        }
    }
    pub fn is_orthographic(&self) -> bool {
        matches!(self.projection, Projection::Orthographic { .. })
    }
    /// Direction the camera looks along.
    pub fn forward(&self) -> Vec3 {
        self.rotation * Vec3::NEG_Z
    }
    pub fn view_projection(&self) -> Mat4 {
        self.projection_matrix() * self.view()
    }
    /// World point to NDC (x, y in -1..1, y up, z 0..1).
    pub fn project(&self, p: Vec3) -> Vec3 {
        self.view_projection().project_point3(p)
    }
    pub fn unproject(&self, ndc: Vec3) -> Vec3 {
        self.view_projection().inverse().project_point3(ndc)
    }
    /// The ray through NDC point `ndc` (x, y in -1..1).
    pub fn ray(&self, ndc: Vec2) -> Ray {
        if self.is_orthographic() {
            Ray { origin: self.unproject(ndc.extend(0.0)), dir: self.forward() }
        } else {
            let far = self.unproject(ndc.extend(1.0));
            Ray { origin: self.position, dir: (far - self.position).normalize() }
        }
    }
    /// Pixels to NDC for a viewport of `size`.
    pub fn ndc(px: Vec2, size: Vec2) -> Vec2 {
        Vec2::new(px.x / size.x * 2.0 - 1.0, -(px.y / size.y) * 2.0 + 1.0)
    }
}

impl Ray {
    /// Distance along the ray to a sphere, if hit.
    pub fn sphere(&self, centre: Vec3, radius: f32) -> Option<f32> {
        let oc = centre - self.origin;
        let tca = oc.dot(self.dir);
        let d2 = oc.dot(oc) - tca * tca;
        let r2 = radius * radius;
        if d2 > r2 {
            return None;
        }
        let thc = (r2 - d2).sqrt();
        let t0 = tca - thc;
        let t1 = tca + thc;
        if t1 < 0.0 {
            None
        } else if t0 < 0.0 {
            Some(t1)
        } else {
            Some(t0)
        }
    }
    /// Distance to a triangle (both faces), if hit.
    pub fn triangle(&self, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
        let e1 = b - a;
        let e2 = c - a;
        let p = self.dir.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-12 {
            return None;
        }
        let inv = 1.0 / det;
        let t = self.origin - a;
        let u = t.dot(p) * inv;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let q = t.cross(e1);
        let v = self.dir.dot(q) * inv;
        if v < 0.0 || u + v > 1.0 {
            return None;
        }
        let d = e2.dot(q) * inv;
        (d >= 0.0).then_some(d)
    }
    /// Distance to the plane through `point` with `normal`, if hit in front.
    pub fn plane(&self, point: Vec3, normal: Vec3) -> Option<f32> {
        let denom = normal.dot(self.dir);
        if denom.abs() < 1e-12 {
            return None;
        }
        let t = (point - self.origin).dot(normal) / denom;
        (t >= 0.0).then_some(t)
    }
    pub fn at(&self, t: f32) -> Vec3 {
        self.origin + self.dir * t
    }
    pub fn transformed(&self, m: Mat4) -> Ray {
        Ray { origin: m.transform_point3(self.origin), dir: m.transform_vector3(self.dir).normalize() }
    }
}

/// three's OrbitControls as plain state, fed with events (positions in pixels of a viewport).
#[derive(Clone, Debug)]
pub struct OrbitControls {
    pub target: Vec3,
    pub enable_damping: bool,
    pub damping_factor: f32,
    pub rotate_speed: f32,
    pub zoom_speed: f32,
    pub pan_speed: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    pub min_polar: f32,
    pub max_polar: f32,
    pub min_azimuth: f32,
    pub max_azimuth: f32,
    pub zoom_to_cursor: bool,
    pub screen_space_panning: bool,
    pub auto_rotate: bool,
    pub auto_rotate_speed: f32,
    pub min_zoom: f32,
    pub max_zoom: f32,
    state: ControlsState,
}

#[derive(Clone, Debug)]
struct ControlsState {
    drag: Option<(Drag, Vec2)>,
    theta_delta: f32,
    phi_delta: f32,
    pan_offset: Vec3,
    scale: f32,
    cursor_zoom: bool,
    mouse: Vec2,
    dolly_dir: Vec3,
    last_pos: Vec3,
    last_rot: Quat,
    last_target: Vec3,
}

impl Default for ControlsState {
    fn default() -> Self {
        Self {
            drag: None,
            theta_delta: 0.0,
            phi_delta: 0.0,
            pan_offset: Vec3::ZERO,
            scale: 1.0,
            cursor_zoom: false,
            mouse: Vec2::ZERO,
            dolly_dir: Vec3::ZERO,
            last_pos: Vec3::splat(f32::MAX),
            last_rot: Quat::IDENTITY,
            last_target: Vec3::splat(f32::MAX),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drag {
    Rotate,
    Pan,
    /// Nearer and farther with the pointer's way up and down.
    Dolly,
}

impl OrbitControls {
    pub fn new() -> OrbitControls {
        OrbitControls {
            target: Vec3::ZERO,
            enable_damping: true,
            damping_factor: 0.05,
            rotate_speed: 1.0,
            zoom_speed: 1.0,
            pan_speed: 1.0,
            min_distance: 0.0,
            max_distance: f32::INFINITY,
            min_polar: 0.0,
            max_polar: std::f32::consts::PI,
            min_azimuth: f32::NEG_INFINITY,
            max_azimuth: f32::INFINITY,
            zoom_to_cursor: false,
            screen_space_panning: true,
            auto_rotate: false,
            auto_rotate_speed: 2.0,
            min_zoom: 0.0,
            max_zoom: f32::INFINITY,
            state: ControlsState::default(),
        }
    }
    pub fn drag_start(&mut self, mode: Drag, px: Vec2) {
        self.state.drag = Some((mode, px));
    }
    pub fn drag_move(&mut self, camera: &Camera, px: Vec2, viewport: Vec2) {
        let Some((mode, start)) = self.state.drag else { return };
        match mode {
            Drag::Rotate => {
                let d = (px - start) * self.rotate_speed;
                self.state.theta_delta -= std::f32::consts::TAU * d.x / viewport.y;
                self.state.phi_delta -= std::f32::consts::TAU * d.y / viewport.y;
            }
            Drag::Pan => {
                let d = (px - start) * self.pan_speed;
                self.pan(camera, d, viewport);
            }
            Drag::Dolly => self.dolly(px.y - start.y),
        }
        self.state.drag = Some((mode, px));
    }
    pub fn drag_end(&mut self) {
        self.state.drag = None;
    }
    fn pan(&mut self, camera: &Camera, d: Vec2, viewport: Vec2) {
        let m = Mat4::from_rotation_translation(camera.rotation, camera.position);
        let (left, up) = match camera.projection {
            Projection::Perspective { fov_deg, .. } => {
                let dist = (camera.position - self.target).length() * (fov_deg / 2.0).to_radians().tan();
                (2.0 * d.x * dist / viewport.y, 2.0 * d.y * dist / viewport.y)
            }
            Projection::Orthographic { left, right, top, bottom, .. } => (
                d.x * (right - left) / camera.zoom / viewport.x,
                d.y * (top - bottom) / camera.zoom / viewport.y,
            ),
        };
        self.state.pan_offset += m.x_axis.truncate() * -left;
        let up_vec = if self.screen_space_panning { m.y_axis.truncate() } else { Vec3::Y.cross(m.x_axis.truncate()) };
        self.state.pan_offset += up_vec * up;
    }
    /// Wheel: `delta_y` in the web's units (positive = away).
    pub fn wheel(&mut self, camera: &Camera, delta_y: f32, cursor_px: Vec2, viewport: Vec2) {
        if self.zoom_to_cursor {
            self.state.cursor_zoom = true;
            let mouse = Vec2::new(cursor_px.x / viewport.x * 2.0 - 1.0, -(cursor_px.y / viewport.y) * 2.0 + 1.0);
            self.state.mouse = mouse;
            self.state.dolly_dir = (camera.unproject(mouse.extend(1.0)) - camera.position).normalize_or_zero();
        }
        self.dolly(delta_y);
    }
    fn dolly(&mut self, delta_y: f32) {
        let scale = 0.95f32.powf(self.zoom_speed * (delta_y * 0.01).abs());
        if delta_y < 0.0 {
            self.state.scale *= scale;
        } else if delta_y > 0.0 {
            self.state.scale /= scale;
        }
    }
    /// Advance by `dt` seconds and write the result into `camera`. Returns true while it is still moving.
    pub fn update(&mut self, camera: &mut Camera, dt: f32) -> bool {
        use std::f32::consts::{PI, TAU};
        const EPS: f32 = 0.000001;
        let st = &mut self.state;
        let offset = camera.position - self.target;
        let radius0 = offset.length();
        let (mut theta, mut phi) = if radius0 == 0.0 { (0.0, 0.0) } else { (offset.x.atan2(offset.z), (offset.y / radius0).clamp(-1.0, 1.0).acos()) };
        let mut radius = radius0;
        if self.auto_rotate && st.drag.is_none() {
            st.theta_delta -= TAU / 60.0 * self.auto_rotate_speed * dt;
        }
        let k = if self.enable_damping { self.damping_factor } else { 1.0 };
        theta += st.theta_delta * k;
        phi += st.phi_delta * k;
        let (mut min, mut max) = (self.min_azimuth, self.max_azimuth);
        if min.is_finite() && max.is_finite() {
            if min < -PI { min += TAU } else if min > PI { min -= TAU }
            if max < -PI { max += TAU } else if max > PI { max -= TAU }
            if min <= max {
                theta = theta.clamp(min, max);
            } else if theta > (min + max) / 2.0 {
                theta = theta.max(min);
            } else {
                theta = theta.min(max);
            }
        }
        phi = phi.max(self.min_polar).min(self.max_polar);
        phi = phi.clamp(EPS, PI - EPS);
        self.target += st.pan_offset * k;
        let mut zoom_changed = false;
        let ortho = camera.is_orthographic();
        let cursor_zoom = self.zoom_to_cursor && st.cursor_zoom;
        if cursor_zoom || ortho {
            radius = radius.max(self.min_distance).min(self.max_distance);
        } else {
            let prev = radius;
            radius = (radius * st.scale).max(self.min_distance).min(self.max_distance);
            zoom_changed = prev != radius;
        }
        let sin_phi_r = phi.sin() * radius;
        let off = Vec3::new(sin_phi_r * theta.sin(), phi.cos() * radius, sin_phi_r * theta.cos());
        camera.position = self.target + off;
        camera.look_at(camera.position, self.target, Vec3::Y);
        if self.enable_damping {
            st.theta_delta *= 1.0 - self.damping_factor;
            st.phi_delta *= 1.0 - self.damping_factor;
            st.pan_offset *= 1.0 - self.damping_factor;
        } else {
            st.theta_delta = 0.0;
            st.phi_delta = 0.0;
            st.pan_offset = Vec3::ZERO;
        }
        if cursor_zoom {
            let new_radius;
            match camera.projection {
                Projection::Perspective { .. } => {
                    let prev = off.length();
                    let nr = (prev * st.scale).max(self.min_distance).min(self.max_distance);
                    camera.position += st.dolly_dir * (prev - nr);
                    zoom_changed = prev != nr;
                    new_radius = nr;
                }
                Projection::Orthographic { .. } => {
                    let mouse = st.mouse.extend(0.0);
                    let before = camera.unproject(mouse);
                    let prev_zoom = camera.zoom;
                    camera.zoom = (camera.zoom / st.scale).max(self.min_zoom).min(self.max_zoom);
                    zoom_changed = prev_zoom != camera.zoom;
                    let after = camera.unproject(mouse);
                    camera.position += before - after;
                    new_radius = off.length();
                }
            }
            {
                let nr = new_radius;
                let fwd = camera.rotation * Vec3::NEG_Z;
                if self.screen_space_panning {
                    self.target = camera.position + fwd * nr;
                } else if Vec3::Y.dot(fwd).abs() < (70.0f32).to_radians().cos() {
                    camera.look_at(camera.position, self.target, Vec3::Y);
                } else if let Some(t) = (Ray { origin: camera.position, dir: fwd }).plane(self.target, Vec3::Y) {
                    self.target = camera.position + fwd * t;
                }
            }
        } else if ortho {
            let prev = camera.zoom;
            camera.zoom = (camera.zoom / st.scale).max(self.min_zoom).min(self.max_zoom);
            if prev != camera.zoom {
                zoom_changed = true;
            }
        }
        st.scale = 1.0;
        st.cursor_zoom = false;
        let moved = zoom_changed
            || st.last_pos.distance_squared(camera.position) > EPS
            || 8.0 * (1.0 - st.last_rot.dot(camera.rotation)) > EPS
            || st.last_target.distance_squared(self.target) > EPS;
        if moved {
            st.last_pos = camera.position;
            st.last_rot = camera.rotation;
            st.last_target = self.target;
        }
        moved
    }
}

impl Default for OrbitControls {
    fn default() -> Self {
        Self::new()
    }
}
