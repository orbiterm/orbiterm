//! The scene of the map: builds what the simulation talks about (planets, rings, stations, cars, boxes) and, each frame,
//! sets every part of it from the `World`.
use crate::parts::batch::{GlowPoints, LineBatch, Ring, RingOpts, ring_band};
use crate::parts::core::{Core, CoreStats};
use crate::parts::icons::{DroneTextures, IconSession, SessionIcon, drone_textures, hex_glow_texture};
use crate::parts::models::{self, ModelKit};
use crate::parts::space::Backdrop;
use crate::parts::textures::glow_texture;
use crate::parts::theme::{Drawn, MapTheme};
use crate::parts::util::{Fonts, hex8, to_rgb8};
use crate::sim::base::{TAU, clip, k};
use crate::sim::nodes::{Drone, Session};
use crate::sim::colors::{CATS, Colors, VIOLET};
use crate::sim::world::World;
use orbiterm_gpu::camera::Camera;
use orbiterm_gpu::glam::{EulerRot, Quat, Vec3};
use orbiterm_gpu::scene::*;
use std::collections::HashMap;

struct StationVis {
    model: models::Station,
    halo: NodeId,
    halo_mat: Material,
}

/// A subagent's picture is still to be set.
const NO_PICTURE: u8 = 255;

struct DroneVis {
    root: NodeId,
    sprite: NodeId,
    mat: Material,
    spin: Ring,
    state: u8,
}

struct SessVis {
    root: NodeId,
    glow: NodeId,
    sprite: NodeId,
    glow_mat: Material,
    sprite_mat: Material,
    halo: Ring,
    orbit: Ring,
    icon: SessionIcon,
    drones: HashMap<String, DroneVis>,
}

struct ShipVis {
    car: models::Roadster,
    flame_mat: Material,
    flames: Vec<NodeId>,
}

pub struct Stage {
    pub scene: Scene,
    pub theme: MapTheme,
    pub camera: Camera,
    pub glow: GlowPoints,
    pub lines: LineBatch,
    pub core: Core,
    fonts: Fonts,
    glow_tex: Texture,
    hex_glow: Texture,
    drone_tex: DroneTextures,
    band: Geometry,
    kit: ModelKit,
    backdrop: Backdrop,
    lights: (NodeId, NodeId, NodeId, NodeId),
    stations: Vec<StationVis>,
    sessions: HashMap<String, SessVis>,
    ships: HashMap<String, ShipVis>,
    boxes: HashMap<String, models::BlueBox>,
    /// What the cars' paint and glass reflect.
    car_env: Environment,
}

/// The dashes' and rings' clock in seconds: it starts over each minute, which is a whole number of steps for each of them.
fn dash_time(now: f64) -> f32 {
    (now / 1000.0 % 60.0) as f32
}

fn additive_sprite(map: Texture, color: Color) -> Material {
    let m = Material::sprite(map);
    {
        let mut d = m.write();
        d.color = color;
        d.transparent = true;
        d.depth_write = false;
        d.blending = Blending::Additive;
    }
    m
}
fn plain_sprite(map: Texture) -> Material {
    let m = Material::sprite(map);
    {
        let mut d = m.write();
        d.transparent = true;
        d.depth_write = false;
        // It has words on it: over a map of cells it is drawn on its own, and stays as bright as it was made.
        d.tone_mapped = false;
    }
    m
}

/// The tool stations on their ring.
fn build_stations(scene: &mut Scene, kit: &mut ModelKit, glow_tex: &Texture, theme: &MapTheme) -> Vec<StationVis> {
    let made = theme.colors.tools.iter().enumerate().map(|(i, hex)| {
        let col = Color::hex(*hex);
        let model = kit.build_station(scene, Scene::ROOT, col);
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 / CATS.len() as f32 * TAU;
        {
            let g = scene.node_mut(model.group);
            g.position = Vec3::new(a.cos() * k::STATION_R, 0.0, a.sin() * k::STATION_R);
            g.rotation = Quat::from_rotation_y(-a);
            // on the disc a station is a badge over it (view/labels.rs)
            g.visible = theme.drawn != Drawn::Dots;
        }
        let halo_mat = additive_sprite(glow_tex.clone(), col.scale(1.4));
        halo_mat.write().opacity = 0.3;
        let mut h = Node::sprite(halo_mat.clone());
        h.scale = Vec3::splat(50.0);
        h.position.y = 11.0;
        let halo = scene.add_child(model.group, h);
        StationVis { model, halo, halo_mat }
    });
    made.collect()
}

/// What is behind the map, and which layer the pictures with words on them are on.
fn background(theme: &MapTheme) -> Option<Color> {
    Some(if theme.drawn.in_cells() { Color::hex(0) } else { theme.bg })
}
fn worded(theme: &MapTheme) -> u8 {
    if theme.drawn.in_cells() { OVER_CELLS } else { 0 }
}

impl Stage {
    pub fn new(theme: MapTheme, fonts: Fonts, renderer: &mut Renderer) -> Stage {
        let mut scene = Scene::new();
        let root = Scene::ROOT;
        let glow_tex = glow_texture();
        let ambient = scene.add(Node::light(Light::ambient(theme.tint_hex(0x8a7766), 0.75)));
        let sun = scene.add(Node::light(Light::point(theme.tint_hex(0xffa04a), 4.2, 0.0, 0.0)));
        let mut rim = Node::light(Light::directional(Color::hex(0x7f9fff), 1.2));
        rim.position = Vec3::new(-400.0, 500.0, -600.0);
        let rim = scene.add(rim);
        let mut key = Node::light(Light::directional(theme.tint_hex(0xffe2c0), 0.55));
        key.position = Vec3::new(300.0, 600.0, 500.0);
        let key = scene.add(key);
        scene.background = background(&theme);
        let backdrop = Backdrop::build(&mut scene, root, glow_tex.clone(), &theme);
        let core = Core::build(&mut scene, root, &fonts, glow_tex.clone(), k::CORE_R, &theme);
        let glow = GlowPoints::new(&mut scene, root, crate::sim::fx::GLOW_CAP, glow_tex.clone());
        let lines = LineBatch::new(&mut scene, root, crate::sim::fx::LINE_CAP);
        let drone_tex = drone_textures(&fonts, &theme);
        let mut kit = ModelKit::new();
        let stations = build_stations(&mut scene, &mut kit, &glow_tex, &theme);
        let mut camera = Camera::perspective(crate::sim::cam::FOV, 1.0, crate::sim::cam::NEAR, crate::sim::cam::FAR);
        camera.zoom = 1.0;
        Stage {
            scene,
            theme,
            camera,
            glow,
            lines,
            core,
            fonts,
            glow_tex,
            hex_glow: hex_glow_texture(),
            drone_tex,
            band: ring_band(),
            kit,
            backdrop,
            lights: (ambient, sun, key, rim),
            stations,
            sessions: HashMap::new(),
            ships: HashMap::new(),
            boxes: HashMap::new(),
            car_env: renderer.environment_from_scene(&mut models::car_studio(), 0.02, 0.1, 100.0),
        }
    }

    /// The theme changed: every colour that came from it is drawn again.
    pub fn paint(&mut self, theme: MapTheme) {
        self.theme = theme;
        let t = &self.theme;
        for (id, hex, int) in [(self.lights.0, 0x8a7766, 0.75), (self.lights.1, 0xffa04a, 4.2), (self.lights.2, 0xffe2c0, 0.55)] {
            if let NodeKind::Light(l) = &mut self.scene.node_mut(id).kind {
                l.color = t.tint_hex(hex);
                l.intensity = int;
            }
        }
        self.scene.background = background(t);
        self.backdrop.paint(t);
        self.core.paint(&mut self.scene, t);
        for st in self.stations.drain(..) {
            self.scene.remove(st.model.group);
        }
        self.stations = build_stations(&mut self.scene, &mut self.kit, &self.glow_tex, t);
        self.drone_tex = drone_textures(&self.fonts, t);
        for v in self.sessions.values_mut() {
            self.scene.node_mut(v.sprite).layer = worded(t);
            for d in v.drones.values_mut() {
                self.scene.node_mut(d.sprite).layer = worded(t);
                d.state = NO_PICTURE;
            }
        }
    }

    fn new_session(&mut self, s: &Session) -> SessVis {
        let root = self.scene.add(Node::group());
        let glow_mat = additive_sprite(self.hex_glow.clone(), s.color);
        let icon = SessionIcon::new();
        let sprite_mat = plain_sprite(icon.texture.clone());
        let mut g = Node::sprite(glow_mat.clone());
        g.scale = Vec3::splat(k::ICON_W);
        g.render_order = 2;
        let glow = self.scene.add_child(root, g);
        let mut halo = Ring::new(&mut self.scene, root, &self.band, RingOpts { glow: 1.2, dashes: 16.0, dash_speed: 0.3, ..Default::default() });
        self.scene.node_mut(halo.node).render_order = 2;
        halo.flush();
        let mut sp = Node::sprite(sprite_mat.clone());
        sp.scale = Vec3::splat(k::ICON_W);
        sp.render_order = 3;
        sp.layer = worded(&self.theme);
        let sprite = self.scene.add_child(root, sp);
        let orbit = Ring::new(&mut self.scene, Scene::ROOT, &self.band, RingOpts { glow: 2.2, floor: 0.38, ..Default::default() });
        self.scene.node_mut(root).visible = false;
        SessVis { root, glow, sprite, glow_mat, sprite_mat, halo, orbit, icon, drones: HashMap::new() }
    }

    fn draw_icon(&mut self, s: &Session, colors: &Colors) {
        let Some(vis) = self.sessions.get_mut(&s.sid) else { return };
        let (ctx, ctx_max) = (s.s.ctx, s.s.ctx_max);
        let pct = if ctx_max > 0.0 { ctx / ctx_max } else { 0.0 };
        vis.icon.draw(
            &self.fonts,
            &IconSession {
                name: clip(&s.s.name, 11),
                label: orbiterm_base::i18n::t(&format!("app.status.{}", s.status)),
                color: to_rgb8(s.color),
                waiting: s.status == "waiting",
                calls: s.status == "waiting" || s.status == "idle",
                ctx,
                ctx_max,
                ctx_color: hex8(colors.context(pct)),
                hue: to_rgb8(s.hue),
            },
            &self.theme,
        );
    }

    /// Sets the scene from the world for this frame. Call before drawing. `words`: look at what the planets have written
    /// on them too, which is not needed each frame.
    pub fn apply(&mut self, w: &World, now: f64, dt: f32, words: bool) {
        let cam = &w.cam;
        self.camera.position = cam.pos;
        self.camera.rotation = cam.quat();
        self.camera.set_aspect(cam.aspect());
        let focal = cam.focal * cam.dpr;
        self.backdrop.update(&mut self.scene, now, dt, cam.dpr, focal);
        self.core.update(now, w.heat);
        self.glow.set_focal(focal);
        self.lines.set_time(dash_time(now));

        // sessions
        let live: Vec<String> = w.sessions.iter().map(|s| s.sid.clone()).collect();
        let gone: Vec<String> = self.sessions.keys().filter(|k| !live.contains(k)).cloned().collect();
        for id in gone {
            self.remove_session(&id);
        }
        for s in &w.sessions {
            let new = !self.sessions.contains_key(&s.sid);
            if new {
                let v = self.new_session(s);
                self.sessions.insert(s.sid.clone(), v);
            }
            if new || words {
                self.draw_icon(s, &w.pal.colors);
            }
            self.apply_session(s, cam, now);
            if let Some(v) = self.sessions.get(&s.sid) {
                // drawn over the rest of the map, so the core can't hide it
                self.scene.node_mut(v.sprite).visible = !(self.theme.drawn.in_cells() && w.hidden_by_core(s.pos));
            }
        }
        // stations
        for (st, vis) in w.stations.iter().zip(&self.stations) {
            let m = &vis.model;
            vis.model.core_mat.write().emissive_intensity = st.core_emissive;
            {
                let n = self.scene.node_mut(m.core);
                n.rotation = Quat::from_rotation_y(st.core_rot_y);
                n.position.y = st.core_y;
            }
            self.scene.node_mut(m.ring).rotation = Quat::from_euler(EulerRot::XYZ, st.ring_rot_x, st.ring_rot_y, 0.0);
            self.scene.node_mut(m.ring2).rotation = Quat::from_rotation_z(st.ring2_rot_z);
            vis.halo_mat.write().opacity = st.halo_opacity;
            self.scene.node_mut(vis.halo).scale = Vec3::splat(st.halo_scale);
        }
        self.apply_ships(w);
        self.apply_boxes(w);

        // the batches
        self.glow.begin();
        for g in &w.fx.glow {
            self.glow.add(g.p, g.col, g.bright, g.size);
        }
        self.glow.end();
        self.lines.begin();
        for v in &w.fx.lines {
            self.lines.vert(v.p, v.col, v.a, v.d);
        }
        self.lines.end();
    }

    fn remove_session(&mut self, id: &str) {
        if let Some(v) = self.sessions.remove(id) {
            for d in v.drones.values() {
                self.scene.remove(d.root);
            }
            self.scene.remove(v.root);
            self.scene.remove(v.orbit.node);
        }
    }

    fn apply_session(&mut self, s: &Session, cam: &crate::sim::cam::Cam, now: f64) {
        let Some(v) = self.sessions.get_mut(&s.sid) else { return };
        let l = &s.look_out;
        {
            let n = self.scene.node_mut(v.root);
            n.visible = s.visible;
            n.position = s.pos;
            n.scale = Vec3::splat(s.scale.max(0.001));
        }
        self.scene.node_mut(v.glow).visible = l.glow.is_some();
        v.glow_mat.write().color = l.glow.unwrap_or(s.color);
        v.sprite_mat.write().opacity = l.icon_opacity;
        self.scene.node_mut(v.halo.node).rotation = cam.quat();
        v.halo.set_ring(&mut self.scene, l.halo_radius, l.halo_width, 6.0);
        v.halo.color = l.halo_color;
        v.halo.time = dash_time(now);
        v.halo.dashes = l.halo_dashes;
        v.halo.opacity = l.halo_opacity;
        v.halo.flush();
        // the orbit it goes on
        let on = l.orbit_visible;
        self.scene.node_mut(v.orbit.node).visible = on;
        if on {
            {
                let n = self.scene.node_mut(v.orbit.node);
                n.rotation = s.quat;
                n.position = Vec3::ZERO;
            }
            v.orbit.set_ring(&mut self.scene, l.orbit_radius, 0.9, 12.0);
            v.orbit.color = s.hue;
            v.orbit.opacity = l.orbit_opacity;
            v.orbit.head = l.orbit_head;
            v.orbit.tail = 1.7;
            v.orbit.flush();
        }
        // subagents
        let ids: Vec<String> = s.drones.iter().map(|d| d.ag.id.clone()).collect();
        let stale: Vec<String> = v.drones.keys().filter(|k| !ids.contains(k)).cloned().collect();
        for id in stale {
            if let Some(d) = v.drones.remove(&id) {
                self.scene.remove(d.root);
            }
        }
        for d in &s.drones {
            if !v.drones.contains_key(&d.ag.id) {
                let root = self.scene.add(Node::group());
                let mat = plain_sprite(self.drone_tex.running.clone());
                let mut sp = Node::sprite(mat.clone());
                sp.scale = Vec3::splat(128.0 / 40.0 * k::DRONE_HEX);
                sp.render_order = 3;
                sp.layer = worded(&self.theme);
                let sprite = self.scene.add_child(root, sp);
                let mut spin = Ring::new(&mut self.scene, root, &self.band, RingOpts { glow: 0.8, dashes: 1.0, dash_speed: 0.55, ..Default::default() });
                self.scene.node_mut(spin.node).render_order = 2;
                spin.set_ring(&mut self.scene, k::DRONE_HEX * 1.38, 1.3, 4.0);
                v.drones.insert(d.ag.id.clone(), DroneVis { root, sprite, mat, spin, state: NO_PICTURE });
            }
            let dv = v.drones.get_mut(&d.ag.id).unwrap();
            apply_drone(&mut self.scene, dv, d, &self.drone_tex, cam, now);
        }
    }

    fn apply_ships(&mut self, w: &World) {
        let live: Vec<&str> = w.ships.iter().map(|s| s.id.as_str()).collect();
        let gone: Vec<String> = self.ships.keys().filter(|k| !live.contains(&k.as_str())).cloned().collect();
        for id in gone {
            if let Some(v) = self.ships.remove(&id) {
                self.scene.remove(v.car.group);
            }
        }
        for s in &w.ships {
            if !self.ships.contains_key(&s.id) {
                let tint = Color::hex(if s.t.left { crate::sim::nodes::LEFT_CAR } else { crate::sim::nodes::ICE });
                let car = self.kit.build_roadster(&mut self.scene, Scene::ROOT, tint, &self.car_env);
                self.scene.node_mut(car.group).scale = Vec3::splat(0.01);
                let flame_mat = additive_sprite(self.glow_tex.clone(), tint.scale(1.6));
                flame_mat.write().opacity = 0.0;
                let flames = car.jets.iter().map(|j| {
                    let mut n = Node::sprite(flame_mat.clone());
                    n.position = j.at;
                    self.scene.add_child(car.group, n)
                });
                let flames: Vec<NodeId> = flames.collect();
                self.ships.insert(s.id.clone(), ShipVis { car, flame_mat, flames });
            }
            let v = &self.ships[&s.id];
            {
                let n = self.scene.node_mut(v.car.group);
                n.position = s.pos;
                n.rotation = s.quat;
                n.scale = Vec3::splat(s.size);
            }
            v.flame_mat.write().opacity = s.thrust;
            for (f, j) in v.flames.iter().zip(&v.car.jets) {
                let (base, gain) = if j.main { (4.0, 7.0) } else if j.fan { (3.0, 5.0) } else { (1.0, 1.4) };
                self.scene.node_mut(*f).scale = Vec3::splat(base + s.thrust * gain);
            }
            v.car.glass.write().emissive_intensity = if s.t.running && s.dying == 0.0 { 0.16 } else { 0.06 };
        }
    }

    fn apply_boxes(&mut self, w: &World) {
        let live: Vec<&str> = w.boxes.iter().map(|b| b.k.as_str()).collect();
        let gone: Vec<String> = self.boxes.keys().filter(|k| !live.contains(&k.as_str())).cloned().collect();
        for id in gone {
            if let Some(v) = self.boxes.remove(&id) {
                self.scene.remove(v.group);
            }
        }
        for b in &w.boxes {
            if !self.boxes.contains_key(&b.k) {
                let model = self.kit.build_blue_box(&mut self.scene, Scene::ROOT);
                self.boxes.insert(b.k.clone(), model);
            }
            let v = &self.boxes[&b.k];
            {
                let n = self.scene.node_mut(v.group);
                n.position = b.pos;
                n.rotation = Quat::from_euler(EulerRot::XYZ, b.rot.x, b.rot.y, b.rot.z);
                n.scale = Vec3::splat((b.grow * 1.4).max(0.01));
            }
            v.blue.write().emissive = Color::linear(b.blue[0], b.blue[1], b.blue[2]);
            self.scene.node_mut(v.lamp).visible = b.lamp;
        }
    }

    /// The gauge's figures, drawn again (a few times a second).
    pub fn core_stats(&mut self, stats: &CoreStats, by_cat: &[(crate::parts::util::Rgb8, f32)], num: f32) {
        self.core.draw(stats, by_cat, num);
    }
}

fn apply_drone(scene: &mut Scene, dv: &mut DroneVis, d: &Drone, tex: &DroneTextures, cam: &crate::sim::cam::Cam, now: f64) {
    {
        let n = scene.node_mut(dv.root);
        n.visible = d.visible;
        n.position = d.pos;
        n.scale = Vec3::splat(d.scale);
    }
    if dv.state != d.state {
        dv.state = d.state;
        let t = match d.state {
            0 => &tex.running,
            1 => &tex.parked,
            _ => &tex.done,
        };
        dv.mat.write().map = Some(t.clone().into());
        dv.mat.touch();
    }
    dv.mat.write().opacity = d.opacity;
    scene.node_mut(dv.spin.node).rotation = cam.quat();
    dv.spin.color = Color::hex(VIOLET).scale(1.6);
    dv.spin.opacity = if d.ag.running { 0.85 } else { 0.0 };
    dv.spin.time = dash_time(now);
    dv.spin.flush();
}
