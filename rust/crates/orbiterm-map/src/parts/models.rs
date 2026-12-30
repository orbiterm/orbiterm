//! The models on the map: tool stations, the blue box, the roadster and the car studio's reflections.
//! `ModelKit` holds the shared geometry and materials (the JS module's caches): drop it with the map to give them back.
use orbiterm_gpu::scene::{
    Color, Environment, Geometry, Material, Node, NodeId, Scene, Side, box_geometry, cylinder, edges, merge,
    octahedron, plane, sphere, torus,
};
use orbiterm_gpu::{Mat4, Quat, Vec3};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI};

pub const CAR_LENGTH: f32 = 29.5;

// ---------- geometry helpers ----------

/// three's `geometry.applyMatrix4` for a rotation and a translation: positions and normals.
fn xform(g: &Geometry, m: Mat4) -> Geometry {
    if let Some(mut a) = g.attribute("position") {
        for c in a.data.chunks_exact_mut(3) {
            let p = m.transform_point3(Vec3::new(c[0], c[1], c[2]));
            c.copy_from_slice(&p.to_array());
        }
        g.set_attribute("position", 3, a.data, false);
    }
    if let Some(mut a) = g.attribute("normal") {
        for c in a.data.chunks_exact_mut(3) {
            let p = m.transform_vector3(Vec3::new(c[0], c[1], c[2])).normalize_or_zero();
            c.copy_from_slice(&p.to_array());
        }
        g.set_attribute("normal", 3, a.data, false);
    }
    g.clone()
}
fn rot_x(g: Geometry, a: f32) -> Geometry {
    xform(&g, Mat4::from_rotation_x(a))
}
fn rot_z(g: Geometry, a: f32) -> Geometry {
    xform(&g, Mat4::from_rotation_z(a))
}

/// One cross-section of a lofted shape: a ring of [x, y] points at a z.
#[derive(Clone)]
struct Section {
    z: f32,
    pts: Vec<[f32; 2]>,
}

/// A shape lofted through cross-sections (each a ring of [x, y] points at a z). `keep(k, i)` picks which panels
/// (between sections k and k+1, ring edge i) to build, so one outline can be split between two materials; caps close
/// both ends. Smooth panels, crisp creases (three's `toCreasedNormals(g, 0.6)`).
fn loft(sections: &[Section], keep: &dyn Fn(usize, usize) -> bool, caps: bool) -> Geometry {
    let n = sections[0].pts.len();
    let v = |s: &Section, i: usize| Vec3::new(s.pts[i % n][0], s.pts[i % n][1], s.z);
    let mut pos: Vec<Vec3> = Vec::new();
    for k in 0..sections.len() - 1 {
        for i in 0..n {
            if !keep(k, i) {
                continue;
            }
            let a = v(&sections[k], i);
            let b = v(&sections[k], i + 1);
            let c = v(&sections[k + 1], i + 1);
            let d = v(&sections[k + 1], i);
            pos.extend_from_slice(&[a, d, b, b, d, c]);
        }
    }
    if caps {
        for sec in [&sections[0], &sections[sections.len() - 1]] {
            let cy = sec.pts.iter().map(|p| p[1]).sum::<f32>() / n as f32;
            for i in 0..n {
                pos.extend_from_slice(&[Vec3::new(0.0, cy, sec.z), v(sec, i), v(sec, i + 1)]);
            }
        }
    }
    creased(&pos, 0.6)
}

/// Non-indexed triangles with normals averaged over the faces that share a corner within the crease angle.
#[doc(hidden)]
pub fn creased(pos: &[Vec3], crease_angle: f32) -> Geometry {
    let crease_dot = crease_angle.cos();
    let hash_mul = (1.0 + 1e-10) * 1e2;
    let faces = pos.len() / 3;
    let mut fnorm = Vec::with_capacity(faces);
    for f in 0..faces {
        let (a, b, c) = (pos[f * 3], pos[f * 3 + 1], pos[f * 3 + 2]);
        let n = (c - b).cross(a - b);
        let l = n.length();
        fnorm.push(if l > 0.0 { n / l } else { n });
    }
    let q = |p: Vec3| ((p.x as f64 * hash_mul).trunc() as i64, (p.y as f64 * hash_mul).trunc() as i64, (p.z as f64 * hash_mul).trunc() as i64);
    let mut map: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (i, p) in pos.iter().enumerate() {
        map.entry(q(*p)).or_default().push(i / 3);
    }
    let mut normals = Vec::with_capacity(pos.len());
    for f in 0..faces {
        let n = fnorm[f];
        for k in 0..3 {
            let mut sum = Vec3::ZERO;
            for &o in &map[&q(pos[f * 3 + k])] {
                if n.dot(fnorm[o]) > crease_dot {
                    sum += fnorm[o];
                }
            }
            let l = sum.length();
            normals.push(if l > 0.0 { sum / l } else { sum });
        }
    }
    let g = Geometry::new(orbiterm_gpu::scene::Topology::Triangles);
    g.set_attribute("position", 3, pos.iter().flat_map(|p| p.to_array()).collect(), false);
    g.set_attribute("normal", 3, normals.iter().flat_map(|p| p.to_array()).collect(), false);
    g
}

/// Body cross-section: from the middle of the deck down the right side (shoulder: the fender crest; beltline crease;
/// chine: the widest line; rocker; floor), then mirrored up the left side.
fn hull(z: f32, w: f32, top: f32, shoulder: f32, belt: f32, chine: f32, floor: f32) -> Section {
    let right = [[0.45 * w, top - 0.04], [0.8 * w, shoulder], [0.97 * w, belt], [w, chine], [0.93 * w, floor + 0.55], [0.7 * w, floor]];
    let mut pts = vec![[0.0, top]];
    pts.extend_from_slice(&right);
    pts.push([0.0, floor]);
    pts.extend(right.iter().rev().map(|[x, y]| [-x, *y]));
    Section { z, pts }
}

/// Cabin cross-section: a trapezoid with a chamfered roof. Ring edges: 0 and 4 the sides, 1-3 the top, 5 the floor.
fn cabin(z: f32, base: f32, roof: f32, y0: f32, y1: f32) -> Section {
    Section {
        z,
        pts: vec![[-base, y0], [-roof, y1 - 0.35], [-roof * 0.6, y1], [roof * 0.6, y1], [roof, y1 - 0.35], [base, y0]],
    }
}

// ---------- scene helpers ----------

fn put(scene: &mut Scene, parent: NodeId, geo: &Geometry, mat: &Material, p: Vec3) -> NodeId {
    scene.add_child(parent, Node::mesh(geo.clone(), mat.clone()).at(p))
}

fn lines(scene: &mut Scene, parent: NodeId, geo: &Geometry, mat: &Material) -> NodeId {
    scene.add_child(parent, Node::mesh(geo.clone(), mat.clone()))
}

fn standard(color: Color, metalness: f32, roughness: f32) -> Material {
    Material::standard(color, roughness, metalness)
}

fn clear_line(color: Color, opacity: f32) -> Material {
    let m = Material::line(color);
    {
        let mut d = m.write();
        d.transparent = true;
        d.opacity = opacity;
    }
    m
}

fn faded_basic(color: Color, opacity: f32) -> Material {
    let m = Material::basic(color);
    {
        let mut d = m.write();
        d.transparent = true;
        d.opacity = opacity;
    }
    m
}

/// A thin rod between two points (pillars, light strips).
fn bar(scene: &mut Scene, parent: NodeId, a: Vec3, b: Vec3, r: f32, mat: &Material) -> NodeId {
    let g = cylinder(r, r, a.distance(b), 6, 1, false);
    let mut n = Node::mesh(g, mat.clone()).at((a + b) * 0.5);
    n.rotation = Quat::from_rotation_arc(Vec3::Y, (b - a).normalize());
    scene.add_child(parent, n)
}

fn group_at(scene: &mut Scene, parent: NodeId) -> NodeId {
    scene.add_child(parent, Node::group())
}

// ---------- the kit ----------

struct StationGeo {
    base: Geometry,
    base_edges: Geometry,
    core: Geometry,
    ring: Geometry,
    ring2: Geometry,
    spire: Geometry,
    tip: Geometry,
}

struct CarGeo {
    body: Geometry,
    body_edges: Geometry,
    glass: Geometry,
    roof: Geometry,
    roof_edges: Geometry,
    tire: Geometry,
    rim: Geometry,
    spokes: Geometry,
    nozzle: Geometry,
    fan: Geometry,
    wing: Geometry,
    fin: Geometry,
    vent: Geometry,
    mirror: Geometry,
    intake: Geometry,
    taillight: Geometry,
}

struct CarMats {
    trim: Material,
    rubber: Material,
    rim: Material,
    spokes: Material,
    head: Material,
    tail: Material,
}

#[derive(Default)]
pub struct ModelKit {
    station: Option<StationGeo>,
    car: Option<CarGeo>,
    car_mats: Option<CarMats>,
}

pub struct Station {
    pub group: NodeId,
    pub core: NodeId,
    pub core_mat: Material,
    pub ring: NodeId,
    pub ring2: NodeId,
}

pub struct BlueBox {
    pub group: NodeId,
    pub blue: Material,
    pub lamp: NodeId,
}

/// One thruster of a car: where its flame starts, whether it is a main engine, whether it is the lift fan.
#[derive(Clone, Copy)]
pub struct Jet {
    pub at: Vec3,
    pub main: bool,
    pub fan: bool,
}

pub struct Roadster {
    pub group: NodeId,
    pub metal: Material,
    pub glass: Material,
    pub jets: Vec<Jet>,
}

impl ModelKit {
    pub fn new() -> ModelKit {
        ModelKit::default()
    }

    fn station_geo(&mut self) -> &StationGeo {
        self.station.get_or_insert_with(|| {
            let base = cylinder(13.0, 15.5, 3.0, 6, 1, false);
            StationGeo {
                base_edges: edges(&base, 1.0),
                base,
                core: octahedron(6.5, 0),
                ring: torus(11.5, 0.8, 6, 48),
                ring2: torus(15.0, 0.35, 4, 64),
                spire: cylinder(0.45, 0.8, 9.0, 6, 1, false),
                tip: sphere(0.75, 8, 6),
            }
        })
    }

    /// Tool station: hexagonal platform, glowing crystal core, two rings and antennas. Added under `parent`.
    pub fn build_station(&mut self, scene: &mut Scene, parent: NodeId, col: Color) -> Station {
        let g = self.station_geo();
        let (base, base_edges, core_g, ring_g, ring2_g, spire, tip) =
            (g.base.clone(), g.base_edges.clone(), g.core.clone(), g.ring.clone(), g.ring2.clone(), g.spire.clone(), g.tip.clone());
        let group = group_at(scene, parent);
        let metal = standard(Color::hex(0x3a302a), 0.72, 0.36);
        {
            let mut d = metal.write();
            d.flat_shading = true;
            d.emissive = col;
            d.emissive_intensity = 0.05;
        }
        put(scene, group, &base, &metal, Vec3::ZERO);
        lines(scene, group, &base_edges, &clear_line(col.scale(1.4), 0.55));
        let core_mat = standard(Color::hex(0x0c0806), 0.2, 0.3);
        {
            let mut d = core_mat.write();
            d.flat_shading = true;
            d.emissive = col;
            d.emissive_intensity = 0.9;
        }
        let core = put(scene, group, &core_g, &core_mat, Vec3::new(0.0, 11.0, 0.0));
        let ring = put(scene, group, &ring_g, &faded_basic(col.scale(1.3), 0.85), Vec3::new(0.0, 11.0, 0.0));
        let ring2 = put(scene, group, &ring2_g, &faded_basic(col, 0.35), Vec3::new(0.0, 11.0, 0.0));
        scene.node_mut(ring2).rotation = Quat::from_rotation_x(FRAC_PI_2);
        let tip_mat = Material::basic(col.scale(2.0));
        for i in 0..3 {
            let a = i as f32 / 3.0 * std::f32::consts::TAU + PI / 6.0;
            put(scene, group, &spire, &metal, Vec3::new(a.cos() * 10.5, 5.5, a.sin() * 10.5));
            put(scene, group, &tip, &tip_mat, Vec3::new(a.cos() * 10.5, 10.4, a.sin() * 10.5));
        }
        Station { group, core, core_mat, ring, ring2 }
    }

    /// A runaway process's blue box shaped like an old police telephone box, with no sign or emblem on it. Corner
    /// posts, a plain band under a stepped roof, a lamp on top, and on each side two doors with lit windows over
    /// raised panels. Centred on its middle, +Y up, 40 units tall.
    pub fn build_blue_box(&mut self, scene: &mut Scene, parent: NodeId) -> BlueBox {
        let group = group_at(scene, parent);
        let blue = standard(Color::hex(0x163a7a), 0.15, 0.55);
        {
            let mut d = blue.write();
            d.emissive = Color::hex(0x0a1a40);
            d.emissive_intensity = 1.0;
        }
        let dark = standard(Color::hex(0x0d2350), 0.15, 0.6);
        let pane = Material::basic(Color::hex(0xfff0c8));
        let light = Material::basic(Color::hex(0xffffff));
        let add = |scene: &mut Scene, parent: NodeId, w: f32, h: f32, d: f32, mat: &Material, x: f32, y: f32, z: f32| {
            put(scene, parent, &box_geometry(w, h, d, 1, 1, 1), mat, Vec3::new(x, y, z))
        };
        let (h, w) = (34.0f32, 16.0f32);
        add(scene, group, w - 1.6, h - 4.0, w - 1.6, &blue, 0.0, -2.0, 0.0);
        for (x, z) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            add(scene, group, 2.0, h, 2.0, &dark, x * (w / 2.0 - 1.0), 0.0, z * (w / 2.0 - 1.0));
        }
        add(scene, group, w + 1.0, 1.6, w + 1.0, &dark, 0.0, -h / 2.0 - 0.8, 0.0);
        add(scene, group, w, 2.6, w, &dark, 0.0, h / 2.0 - 2.3, 0.0);
        add(scene, group, w + 0.6, 1.2, w + 0.6, &blue, 0.0, h / 2.0 - 0.4, 0.0);
        add(scene, group, w - 3.0, 1.4, w - 3.0, &blue, 0.0, h / 2.0 + 0.9, 0.0);
        let lamp = add(scene, group, 2.0, 2.6, 2.0, &light, 0.0, h / 2.0 + 3.0, 0.0);
        add(scene, group, 2.8, 0.6, 2.8, &dark, 0.0, h / 2.0 + 4.6, 0.0);
        for f in 0..4 {
            let side = group_at(scene, group);
            scene.node_mut(side).rotation = Quat::from_rotation_y(f as f32 * FRAC_PI_2);
            let z = w / 2.0 - 0.72;
            add(scene, side, 0.5, h - 6.0, 0.4, &dark, 0.0, -2.5, z + 0.1);
            for door in [-1.0f32, 1.0] {
                let cx = door * 3.4;
                for (px, py) in [(-1.15f32, 0.0f32), (1.15, 0.0), (-1.15, -2.0), (1.15, -2.0)] {
                    add(scene, side, 1.9, 1.6, 0.3, &pane, cx + px, h / 2.0 - 6.0 + py, z);
                }
                for py in [4.0f32, -3.5, -11.0] {
                    add(scene, side, 4.8, 6.0, 0.5, &dark, cx, py - 2.0, z);
                }
            }
        }
        BlueBox { group, blue, lamp }
    }

    fn car_geo(&mut self) -> &CarGeo {
        self.car.get_or_insert_with(|| {
            let body = loft(
                &[
                    hull(14.2, 2.4, 1.65, 1.75, 1.7, 1.45, 1.05), // the nose
                    hull(13.6, 4.1, 2.0, 2.2, 2.1, 1.7, 0.9),
                    hull(12.4, 5.3, 2.4, 2.75, 2.6, 2.0, 0.8),
                    hull(10.5, 6.0, 2.75, 3.4, 3.2, 2.25, 0.72),
                    hull(8.4, 6.3, 2.95, 3.95, 3.7, 2.45, 0.7), // front axle: the fenders rise over the wheels
                    hull(5.6, 6.05, 3.3, 3.55, 3.35, 2.35, 0.65), // the cowl, where the windshield starts
                    hull(1.0, 5.95, 3.4, 3.5, 3.3, 2.25, 0.62), // the doors
                    hull(-4.0, 6.2, 3.5, 3.65, 3.45, 2.35, 0.62),
                    hull(-8.4, 6.6, 3.6, 4.05, 3.8, 2.55, 0.68), // rear axle, the widest point
                    hull(-11.6, 6.35, 3.55, 3.75, 3.55, 2.5, 0.85),
                    hull(-13.6, 5.95, 3.35, 3.4, 3.25, 2.35, 1.1),
                    hull(-14.2, 5.7, 3.2, 3.25, 3.1, 2.3, 1.2), // a flat, wide tail
                ],
                &|_, _| true,
                true,
            );
            let greenhouse = [
                cabin(5.8, 4.1, 3.5, 3.3, 3.42), // the windshield's foot, in the cowl
                cabin(1.6, 4.35, 3.3, 3.35, 5.85), // windshield top, the roof starts
                cabin(-2.6, 4.45, 3.35, 3.45, 5.95),
                cabin(-9.6, 4.7, 2.9, 3.6, 3.68), // the rear window comes down to the deck
            ];
            let is_glass = |k: usize, i: usize| {
                i != 5 && (k == 0 || (k == 1 && (i == 0 || i == 4)) || (k == 2 && (1..=3).contains(&i)))
            };
            let glass = loft(&greenhouse, &is_glass, false);
            let roof = loft(&greenhouse, &|k, i| i != 5 && !is_glass(k, i), false);
            let tire = rot_z(cylinder(1.85, 1.85, 1.3, 24, 1, false), FRAC_PI_2);
            let rim = rot_z(cylinder(1.22, 1.22, 1.36, 18, 1, false), FRAC_PI_2);
            // Spokes (five bars across the rim) and a hub, one geometry.
            let mut parts: Vec<Geometry> = (0..5).map(|k| rot_x(box_geometry(1.42, 0.24, 2.25, 1, 1, 1), k as f32 / 5.0 * PI)).collect();
            parts.push(rot_z(cylinder(0.32, 0.32, 1.46, 10, 1, false), FRAC_PI_2));
            let spokes = merge(&parts.iter().map(|g| (g, Mat4::IDENTITY)).collect::<Vec<_>>());
            CarGeo {
                body_edges: edges(&body, 32.0),
                body,
                glass,
                roof_edges: edges(&roof, 25.0),
                roof,
                tire,
                rim,
                spokes,
                nozzle: rot_x(cylinder(0.65, 0.85, 1.2, 12, 1, false), FRAC_PI_2),
                fan: rot_x(torus(1.9, 0.26, 8, 28), FRAC_PI_2),
                wing: box_geometry(9.8, 0.28, 2.3, 1, 1, 1),
                fin: box_geometry(0.28, 1.6, 2.0, 1, 1, 1),
                vent: box_geometry(0.2, 0.32, 1.5, 1, 1, 1),
                mirror: box_geometry(0.9, 0.45, 0.6, 1, 1, 1),
                intake: box_geometry(4.0, 0.3, 0.2, 1, 1, 1),
                taillight: box_geometry(10.6, 0.22, 0.2, 1, 1, 1),
            }
        })
    }

    fn car_mats(&mut self, env: &Environment) -> &CarMats {
        self.car_mats.get_or_insert_with(|| {
            let with_env = |c: u32, metal: f32, rough: f32, k: f32| {
                let m = standard(Color::hex(c), metal, rough);
                {
                    let mut d = m.write();
                    d.env_map = Some(env.clone());
                    d.env_map_intensity = k;
                }
                m
            };
            CarMats {
                trim: with_env(0x0b0c0f, 0.4, 0.5, 0.5),
                rubber: standard(Color::hex(0x0a0a0c), 0.0, 0.9),
                rim: with_env(0x15181d, 0.8, 0.35, 0.8),
                spokes: with_env(0xc0c8d2, 1.0, 0.2, 1.0),
                head: Material::basic(Color::hex(0xe6f6ff)),
                tail: Material::basic(Color::hex(0xff2238)),
            }
        })
    }

    /// A terminal car: a plain terminal is a flying roadster, so it never reads as a Claude session (hexagon). A long,
    /// low body with fenders rising over the wheels, a fastback cabin in gold-tinted glass, light strips at the nose
    /// and a full-width tail light, spoked wheels, a rear wing on fins, and thrusters. Paint and glass reflect `env`
    /// (the car studio). +Z is forward; the wheels stand on y = 0.
    pub fn build_roadster(&mut self, scene: &mut Scene, parent: NodeId, accent: Color, env: &Environment) -> Roadster {
        let g = {
            let g = self.car_geo();
            CarGeo {
                body: g.body.clone(),
                body_edges: g.body_edges.clone(),
                glass: g.glass.clone(),
                roof: g.roof.clone(),
                roof_edges: g.roof_edges.clone(),
                tire: g.tire.clone(),
                rim: g.rim.clone(),
                spokes: g.spokes.clone(),
                nozzle: g.nozzle.clone(),
                fan: g.fan.clone(),
                wing: g.wing.clone(),
                fin: g.fin.clone(),
                vent: g.vent.clone(),
                mirror: g.mirror.clone(),
                intake: g.intake.clone(),
                taillight: g.taillight.clone(),
            }
        };
        let mat = {
            let m = self.car_mats(env);
            CarMats {
                trim: m.trim.clone(),
                rubber: m.rubber.clone(),
                rim: m.rim.clone(),
                spokes: m.spokes.clone(),
                head: m.head.clone(),
                tail: m.tail.clone(),
            }
        };
        let group = group_at(scene, parent);
        // Dark paint under a clear coat; glass like a helmet visor, gold and mirror-like.
        let metal = Material::physical(Color::hex(0x1b1f26), 0.36, 0.55);
        {
            let mut d = metal.write();
            d.clearcoat = 1.0;
            d.clearcoat_roughness = 0.24;
            d.env_map = Some(env.clone());
            d.emissive = accent;
            d.emissive_intensity = 0.02;
            d.side = Side::Double;
        }
        let glass_mat = Material::physical(Color::hex(0x5a3e10), 0.08, 1.0);
        {
            let mut d = glass_mat.write();
            d.env_map = Some(env.clone());
            d.env_map_intensity = 1.2;
            d.emissive = Color::hex(0xc98a28);
            d.emissive_intensity = 0.1;
            d.side = Side::Double;
        }
        let edge = clear_line(accent.scale(1.2), 0.26);
        let fan_mat = faded_basic(accent.scale(1.4), 0.85);
        put(scene, group, &g.body, &metal, Vec3::ZERO);
        lines(scene, group, &g.body_edges, &edge);
        put(scene, group, &g.glass, &glass_mat, Vec3::ZERO);
        put(scene, group, &g.roof, &metal, Vec3::ZERO);
        lines(scene, group, &g.roof_edges, &edge);
        let v = Vec3::new;
        for x in [-1.0f32, 1.0] {
            // Pillars: A between the windshield and the side window, B behind the door.
            bar(scene, group, v(x * 4.1, 3.3, 5.8), v(x * 3.3, 5.5, 1.6), 0.17, &mat.trim);
            bar(scene, group, v(x * 4.4, 3.4, -0.6), v(x * 3.33, 5.55, -0.6), 0.15, &mat.trim);
            put(scene, group, &g.mirror, &metal, v(x * 4.85, 3.85, 4.3));
            // Light strips along the nose's upper edges.
            bar(scene, group, v(x * 2.6, 1.92, 13.95), v(x * 4.95, 2.56, 12.55), 0.13, &mat.head);
        }
        put(scene, group, &g.intake, &mat.trim, v(0.0, 1.35, 14.22));
        put(scene, group, &g.taillight, &mat.tail, v(0.0, 2.95, -14.25));
        // Wheels: tire, dark rim, bright spokes; their outer faces flush with the fenders.
        for (wx, z) in [(5.75f32, 8.4f32), (6.05, -8.4)] {
            for x in [-1.0f32, 1.0] {
                put(scene, group, &g.tire, &mat.rubber, v(x * wx, 1.85, z));
                put(scene, group, &g.rim, &mat.rim, v(x * wx, 1.85, z));
                put(scene, group, &g.spokes, &mat.spokes, v(x * wx, 1.85, z));
            }
        }
        // The rear wing on two fins, in dark carbon.
        let wing = put(scene, group, &g.wing, &mat.trim, v(0.0, 5.0, -12.7));
        scene.node_mut(wing).rotation = Quat::from_rotation_x(-0.1);
        for x in [-1.0f32, 1.0] {
            put(scene, group, &g.fin, &mat.trim, v(x * 3.3, 4.2, -12.5));
        }
        // Thrusters: twin nozzles at the back, vents along the chines, a lift fan under the floor.
        let mut jets = Vec::new();
        for x in [-1.0f32, 1.0] {
            put(scene, group, &g.nozzle, &mat.trim, v(x * 2.7, 2.15, -14.5));
            jets.push(Jet { at: v(x * 2.7, 2.15, -15.5), main: true, fan: false });
            for (vx, y, z) in [(6.02f32, 2.3f32, 4.0f32), (6.27, 2.37, -4.6)] {
                put(scene, group, &g.vent, &mat.trim, v(x * vx, y, z));
                jets.push(Jet { at: v(x * (vx + 0.5), y - 0.25, z), main: false, fan: false });
            }
        }
        put(scene, group, &g.fan, &fan_mat, v(0.0, 0.5, -1.0));
        jets.push(Jet { at: v(0.0, -0.8, -1.0), main: false, fan: true });
        Roadster { group, metal, glass: glass_mat, jets }
    }
}

/// What the cars' paint and glass reflect: a dark studio with soft lights, warm on one side (like the core), cool on
/// the other and white strips overhead, so curves and creases show as highlights instead of one flat tone. Give it to
/// `Renderer::environment_from_scene`.
pub fn car_studio() -> Scene {
    let mut scene = Scene::new();
    scene.background = Some(Color::hex(0x07080a));
    let mut panel = |w: f32, h: f32, color: u32, k: f32, x: f32, y: f32, z: f32| {
        let m = Material::basic(Color::hex(color).scale(k));
        m.write().side = Side::Double;
        let mut n = Node::mesh(plane(w, h, 1, 1), m).at(Vec3::new(x, y, z));
        n.rotation = look_at_quat(Vec3::new(x, y, z), Vec3::ZERO);
        scene.add(n);
    };
    panel(14.0, 6.0, 0xffffff, 2.0, 0.0, 10.0, 0.0); // overhead softbox
    panel(26.0, 0.9, 0xffffff, 3.0, 0.0, 6.0, 11.0); // long strips ahead and behind
    panel(26.0, 0.9, 0xffffff, 3.0, 0.0, 6.0, -11.0);
    panel(9.0, 6.0, 0xffa04a, 2.0, -13.0, 1.0, 0.0); // warm side
    panel(9.0, 6.0, 0x7f9fff, 1.3, 13.0, 1.0, 0.0); // cool side
    scene
}

/// three's `Object3D.lookAt(target)` for something that is not a camera: +Z towards the target, +Y up.
fn look_at_quat(from: Vec3, target: Vec3) -> Quat {
    let z = (target - from).normalize_or_zero();
    let mut x = Vec3::Y.cross(z);
    if x.length_squared() < 1e-12 {
        x = Vec3::X;
    }
    let x = x.normalize();
    let y = z.cross(x);
    Quat::from_mat3(&orbiterm_gpu::Mat3::from_cols(x, y, z))
}
