//! Her on the kit's canvas: the model's nodes mirrored into a scene, MToon materials, an orthographic camera in page pixels.

use crate::figure::Figure;
use crate::vrm::{MToon, TexRef};
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use orbiterm_gpu::camera::Camera;
use orbiterm_gpu::scene::*;
use orbiterm_gpu::{Gpu, Screen, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

const MTOON_WGSL: &str = include_str!("mtoon.wgsl");

/// The uniform block of `mtoon.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    color: [f32; 4],
    shade: [f32; 4],
    misc: [f32; 4],
    emissive: [f32; 4],
    matcap: [f32; 4],
    rim: [f32; 4],
    outline: [f32; 4],
    has_a: [f32; 4],
    has_b: [f32; 4],
    xf: [[f32; 4]; 16],
}

struct PrimNode {
    prim: usize,
    node: NodeId,
}

pub struct Draw {
    pub gpu: Arc<Gpu>,
    pub screen: Screen,
    renderer: Renderer,
    scene: Scene,
    camera: Camera,
    /// The kit node of each node of the model's tree.
    mirror: Vec<NodeId>,
    prims: Vec<PrimNode>,
    settings: Settings,
    page: (f32, f32),
    scale: f32,
    mpp: f32,
    /// What the morph weights were at the last draw, per primitive.
    last_weights: Vec<Vec<f32>>,
    /// How many morph targets each primitive has.
    morph_counts: Vec<usize>,
    /// Her geometries, until their data is on the GPU and the CPU copy is let go.
    geometries: Vec<Geometry>,
    /// The whole page in device pixels.
    dev: (u32, u32),
    /// The size of the picture she is drawn into (device pixels): a step of `STEP`, only ever growing.
    boxed: (u32, u32),
    /// Where the last whole frame sits on the page, in page pixels (x, y, w, h).
    shown: (f32, f32, f32, f32),
    /// False draws the whole page, as before (the proof that the box changes nothing).
    crop: bool,
}

/// The box around her grows in steps of this many device pixels, so the picture is not remade as she moves.
const STEP: u32 = 128;
/// Room, in page pixels, around her joints for hair, fingers, the outline and what a pose swings out.
const ROOM: f32 = 56.0;

fn flags_and_has(m: &MToon, outline: bool) -> (f32, [f32; 8]) {
    let mut f = 0;
    if outline {
        f |= 1;
    }
    if !m.blend {
        f |= 2;
    }
    if m.double_sided {
        f |= 8;
    }
    let slots = slot_refs(m);
    let mut has = [0.0; 8];
    for (i, s) in slots.iter().enumerate() {
        has[i] = s.is_some() as u8 as f32;
    }
    (f as f32, has)
}

/// Texture slots in the shader's order: map, shade multiply, normal, emissive, matcap, shading shift, rim multiply, outline width.
fn slot_refs(m: &MToon) -> [Option<TexRef>; 8] {
    [m.map, m.shade_map, m.normal, m.emissive_map, m.matcap, m.shift_map, m.rim_map, m.outline_map]
}

/// Which slots hold colours (sRGB) rather than data.
const SRGB_SLOT: [bool; 8] = [true, true, false, true, true, false, true, false];

impl Draw {
    /// `scale` is device pixels per page pixel. Takes the pictures out of the model.
    pub fn new(fig: &mut Figure, scale: f32) -> Result<Draw> {
        let gpu = Gpu::get()?;
        let page = fig.page();
        let mpp = fig.meters_per_px();
        let dev = ((page.0 * scale).ceil() as u32, (page.1 * scale).ceil() as u32);
        let screen = Screen::new(&gpu, STEP, STEP)?;
        let renderer = Renderer::new(&gpu)?;
        let mut scene = Scene::new();

        // Lights as the page has them.
        scene.add(Node::light(Light::ambient(Color::WHITE, 0.7)));
        scene.add(Node::light(Light::directional(Color::WHITE, 1.5)).at(Vec3::new(1.0, 2.0, 2.0)));

        // Mirror every node of the model's tree.
        let tree = &fig.model.tree;
        let mut mirror = vec![Scene::ROOT; tree.nodes.len()];
        let mut stack = vec![(0usize, Scene::ROOT)];
        while let Some((i, parent)) = stack.pop() {
            let n = &tree.nodes[i];
            let mut node = Node::group();
            node.name = n.name.clone();
            node.position = n.pos;
            node.rotation = n.rot;
            node.scale = n.scale;
            let id = scene.add_child(parent, node);
            mirror[i] = id;
            for c in &n.children {
                stack.push((*c, id));
            }
        }

        // Pictures, once per (picture, colour or data).
        let images = std::mem::take(&mut fig.model.images);
        let mut textures: HashMap<(usize, bool), Texture> = HashMap::new();
        let dummy = Texture::from_rgba8(1, 1, vec![255; 4], TextureOptions { srgb: false, mips: false, wrap_s: Wrap::Repeat, wrap_t: Wrap::Repeat, ..Default::default() });
        let mut texture_of = |image: usize, srgb: bool| -> Option<Texture> {
            if let Some(t) = textures.get(&(image, srgb)) {
                return Some(t.clone());
            }
            let bytes = images.get(image)?.as_ref()?;
            let opts = TextureOptions { srgb, mips: false, wrap_s: Wrap::Repeat, wrap_t: Wrap::Repeat, mag: Filter::Linear, min: Filter::Linear, ..Default::default() };
            // Decoded here, one picture at a time, so the whole set is never in memory as pixels together.
            let t = Texture::decode(bytes, opts).ok()?;
            textures.insert((image, srgb), t.clone());
            Some(t)
        };

        // The vertex data moves into the kit's geometry: nothing here reads it again, so there is one copy, not two.
        type Vertices = (Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>, Vec<u32>, Vec<(Vec<f32>, Vec<f32>)>);
        let mut vertices: Vec<Vertices> = fig
            .model
            .prims
            .iter_mut()
            .map(|p| (std::mem::take(&mut p.positions), std::mem::take(&mut p.normals), std::mem::take(&mut p.uvs), std::mem::take(&mut p.joints), std::mem::take(&mut p.weights), std::mem::take(&mut p.indices), std::mem::take(&mut p.morphs)))
            .collect();
        let morph_counts: Vec<usize> = vertices.iter().map(|v| v.6.len()).collect();
        let model = &fig.model;
        let attributes = vec![("position".to_owned(), 3), ("normal".to_owned(), 3), ("uv".to_owned(), 2), ("skin_index".to_owned(), 4), ("skin_weight".to_owned(), 4)];
        let shader = CustomShader { wgsl: MTOON_WGSL.into(), attributes, topology: Topology::Triangles };
        let mut materials: HashMap<(usize, bool), Material> = HashMap::new();
        let mut prims = Vec::new();
        let mut geometries = Vec::new();
        for (pi, p) in model.prims.iter().enumerate() {
            let (positions, normals, uvs, joints, weights, indices, morphs) = std::mem::take(&mut vertices[pi]);
            let geometry = Geometry::new(Topology::Triangles);
            geometry.set_attribute("position", 3, positions, false);
            geometry.set_attribute("normal", 3, normals, false);
            geometry.set_attribute("uv", 2, uvs, false);
            geometry.set_attribute("skin_index", 4, joints, false);
            geometry.set_attribute("skin_weight", 4, weights, false);
            geometry.set_indices(Some(indices));
            geometry.set_morph_targets(morphs.into_iter().enumerate().map(|(i, (position, normal))| MorphTarget { name: format!("m{i}"), position, normal }).collect());
            geometries.push(geometry.clone());
            let skin = &model.skins[p.skin];
            let skeleton = Skeleton { joints: skin.joints.iter().map(|j| mirror[*j]).collect(), inverse_bind: skin.inverse_bind.clone(), bind_matrix: model.tree.nodes[p.node].world };
            let m = &model.materials[p.material];
            for outline in [false, true] {
                if outline && !(m.outline_mode != "none" && m.outline_width > 0.0) {
                    continue;
                }
                let material = materials
                    .entry((p.material, outline))
                    .or_insert_with(|| {
                        let mat = Material::custom(shader.clone());
                        let (flags, has) = flags_and_has(m, outline);
                        let mut xf = [[0.0f32; 4]; 16];
                        for (i, s) in slot_refs(m).iter().enumerate() {
                            if let Some(s) = s {
                                xf[i * 2] = [s.xf[0], s.xf[1], s.xf[2], 0.0];
                                xf[i * 2 + 1] = [s.xf[3], s.xf[4], s.xf[5], 0.0];
                            }
                        }
                        let u = Uniforms {
                            color: [m.color[0], m.color[1], m.color[2], m.opacity],
                            shade: [m.shade_color[0], m.shade_color[1], m.shade_color[2], m.shift],
                            misc: [m.toony, m.rim_fresnel_power, m.rim_lift, m.alpha_cutoff],
                            emissive: [m.emissive[0], m.emissive[1], m.emissive[2], m.normal_scale],
                            matcap: [m.matcap_factor[0], m.matcap_factor[1], m.matcap_factor[2], m.outline_mix],
                            rim: [m.rim_color[0], m.rim_color[1], m.rim_color[2], m.outline_width],
                            outline: [m.outline_color[0], m.outline_color[1], m.outline_color[2], flags],
                            has_a: [has[0], has[1], has[2], has[3]],
                            has_b: [has[4], has[5], has[6], has[7]],
                            xf,
                        };
                        mat.set_uniforms(&u);
                        {
                            let mut d = mat.write();
                            d.side = if outline { Side::Back } else if m.double_sided { Side::Double } else { Side::Front };
                            d.blending = if m.blend { Blending::Normal } else { Blending::None };
                            d.transparent = m.blend;
                            d.depth_write = !m.blend || m.z_write;
                            d.depth_test = true;
                            d.fog = false;
                            d.textures = slot_refs(m)
                                .iter()
                                .enumerate()
                                .map(|(i, s)| TextureSlot::from(s.and_then(|s| texture_of(s.image, SRGB_SLOT[i])).unwrap_or_else(|| dummy.clone())))
                                .collect();
                        }
                        mat.touch();
                        mat
                    })
                    .clone();
                let mut drawable = Drawable::new(geometry.clone(), material);
                drawable.skin = Some(skeleton.clone());
                drawable.morph_weights = vec![0.0; morph_counts[pi]];
                drawable.frustum_culled = false;
                let mut node = Node::drawable(drawable);
                node.render_order = m.render_order;
                let id = scene.add_child(mirror[p.node], node);
                prims.push(PrimNode { prim: pi, node: id });
            }
        }

        let mut camera = Camera::orthographic(0.0, page.0 * mpp, 0.0, -page.1 * mpp, 0.1, 100.0);
        camera.position = Vec3::new(0.0, 0.0, 10.0);
        let settings = Settings { tone_mapping: ToneMapping::None, exposure: 1.0, srgb_output: true, clear: Some(([0.0; 3], 0.0)), pixel_ratio: scale, msaa: 4, ..Default::default() };
        let n = model.prims.len();
        Ok(Draw { gpu, screen, renderer, scene, camera, mirror, prims, settings, page, scale, mpp, last_weights: vec![Vec::new(); n], morph_counts, geometries, dev, boxed: (0, 0), shown: (0.0, 0.0, page.0, page.1), crop: true })
    }

    /// The page got another size (px) or the screen another scale.
    pub fn resize(&mut self, w: f32, h: f32, scale: f32) -> Result<()> {
        self.page = (w, h);
        self.scale = scale;
        self.dev = ((w * scale).ceil() as u32, (h * scale).ceil() as u32);
        self.settings.pixel_ratio = scale;
        // The box is made again at the next frame, from where she is.
        self.boxed = (0, 0);
        Ok(())
    }

    /// Where the picture of the last whole frame goes on the page: x, y, width, height in page pixels.
    pub fn rect(&self) -> (f32, f32, f32, f32) {
        self.shown
    }

    /// Draw the whole page instead of a box around her. Only for comparing the two.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn set_crop(&mut self, on: bool) {
        self.crop = on;
        self.boxed = (0, 0);
    }

    /// The box (device pixels) that holds her joints and room around them, as top-left and size; the camera is cut to it
    /// the way three's `setViewOffset` does, on whole device pixels, so every pixel is the one the whole page would have.
    fn region(&mut self, fig: &Figure) -> (u32, u32, u32, u32) {
        let (dw, dh) = self.dev;
        if !self.crop {
            self.boxed = (dw, dh);
            return (0, 0, dw, dh);
        }
        let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for n in &fig.model.tree.nodes {
            let p = n.world.w_axis;
            let (x, y) = (p.x / self.mpp, -p.y / self.mpp);
            if x.is_finite() && y.is_finite() {
                (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
            }
        }
        if x0 > x1 {
            return (0, 0, dw, dh);
        }
        let (sx, sy) = (dw as f32 / self.page.0, dh as f32 / self.page.1);
        let (x0, x1) = ((x0 - ROOM) * sx, (x1 + ROOM) * sx);
        let (y0, y1) = ((y0 - ROOM) * sy, (y1 + ROOM) * sy);
        let up = |v: f32| (v.max(1.0).ceil() as u32).div_ceil(STEP) * STEP;
        let bw = up(x1 - x0).max(self.boxed.0).min(dw);
        let bh = up(y1 - y0).max(self.boxed.1).min(dh);
        self.boxed = (bw, bh);
        let at = |mid: f32, size: u32, all: u32| ((mid - size as f32 / 2.0).round().max(0.0) as u32).min(all - size);
        (at((x0 + x1) / 2.0, bw, dw), at((y0 + y1) / 2.0, bh, dh), bw, bh)
    }

    /// Draws one frame of the figure as it stands. False when no frame was free.
    pub fn render(&mut self, fig: &Figure, time: f32) -> bool {
        let tree = &fig.model.tree;
        for (i, id) in self.mirror.iter().enumerate() {
            let n = &tree.nodes[i];
            let k = self.scene.node_mut(*id);
            k.position = n.pos;
            k.rotation = n.rot;
            k.scale = n.scale;
        }
        for pn in &self.prims {
            let p = &fig.model.prims[pn.prim];
            let count = self.morph_counts[pn.prim];
            if count == 0 {
                continue;
            }
            let Some(w) = fig.model.morph.get(&p.node) else { continue };
            let w = &w[..count.min(w.len())];
            if self.last_weights[pn.prim] != w {
                self.last_weights[pn.prim] = w.to_vec();
                if let NodeKind::Mesh(d) = &mut self.scene.node_mut(pn.node).kind {
                    d.morph_weights = w.to_vec();
                }
            }
        }
        let (rx, ry, rw, rh) = self.region(fig);
        if self.screen.size() != (rw, rh) {
            let _ = self.screen.resize(rw, rh);
        }
        // Per device pixel the world moves the same as for the whole page; only the window onto it is cut.
        let (ux, uy) = (self.page.0 * self.mpp / self.dev.0 as f32, self.page.1 * self.mpp / self.dev.1 as f32);
        self.camera = {
            let mut c = Camera::orthographic(rx as f32 * ux, (rx + rw) as f32 * ux, -(ry as f32) * uy, -((ry + rh) as f32) * uy, 0.1, 100.0);
            c.position = Vec3::new(0.0, 0.0, 10.0);
            c
        };
        let Some(frame) = self.screen.begin() else { return false };
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        let format = frame.texture.format();
        // False while some of her pipelines are still being compiled in the background: the frame is not whole, it is not shown.
        let whole = self.renderer.render_to_view(&mut enc, &mut self.scene, &self.camera, &frame.view, (frame.width, frame.height), format, &self.settings, time);
        if whole {
            let (sx, sy) = (self.page.0 / self.dev.0 as f32, self.page.1 / self.dev.1 as f32);
            self.shown = (rx as f32 * sx, ry as f32 * sy, rw as f32 * sx, rh as f32 * sy);
            self.screen.finish(frame, enc);
            // Uploaded by now: the vertex data is not kept a second time on the CPU.
            self.geometries.retain(|g| !g.release_cpu());
        } else {
            self.screen.cancel(frame);
        }
        whole
    }
}
