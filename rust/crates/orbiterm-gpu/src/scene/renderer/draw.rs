//! What one frame draws: lights, objects, morphs, and the list of draws.
use super::*;

pub(super) struct MorphCache {
    pub(super) geometry: usize,
    pub(super) weights: Vec<f32>,
    pub(super) pos: wgpu::Buffer,
    pub(super) nrm: wgpu::Buffer,
    pub(super) seen: u64,
}

/// What one draw needs, all cloned out of the locked resources.
pub(super) struct DrawItem {
    pub(super) pipeline: wgpu::RenderPipeline,
    pub(super) mat_bg: wgpu::BindGroup,
    pub(super) vbufs: Vec<wgpu::Buffer>,
    pub(super) index: Option<wgpu::Buffer>,
    pub(super) kind: DrawKind,
    pub(super) obj: u32,
    pub(super) sort: (bool, i32, f32),
}

pub(super) enum DrawKind {
    Mesh { first: u32, count: u32, instances: u32, indexed: bool },
    Points { first: u32, count: u32 },
    Sprite,
}

pub(super) fn mat4_arr(m: &Mat4) -> [f32; 16] {
    m.to_cols_array()
}

impl Renderer {
    pub(super) fn node_visible(&self, scene: &Scene, id: NodeId) -> bool {
        let mut cur = scene.get(id).and_then(|n| n.parent());
        while let Some(p) = cur {
            let Some(n) = scene.get(p) else { return false };
            if !n.visible {
                return false;
            }
            cur = n.parent();
        }
        true
    }

    pub(super) fn collect_light(&mut self, l: &mut LightsU, c: (&mut usize, &mut usize, &mut usize, &mut usize), pos: Vec3, light: &Light) {
        let col = light.color.scale(light.intensity);
        match &light.kind {
            LightKind::Ambient => {
                l.ambient[0] += col.r;
                l.ambient[1] += col.g;
                l.ambient[2] += col.b;
            }
            LightKind::Directional { target } => {
                if *c.0 >= 8 {
                    return self.warn_lights();
                }
                let d = (pos - *target).normalize_or_zero();
                l.dirs[*c.0] = [d.x, d.y, d.z, 0.0, col.r, col.g, col.b, 0.0];
                *c.0 += 1;
            }
            LightKind::Point { distance, decay } => {
                if *c.1 >= 16 {
                    return self.warn_lights();
                }
                l.points[*c.1] = [pos.x, pos.y, pos.z, *distance, col.r, col.g, col.b, *decay];
                *c.1 += 1;
            }
            LightKind::Spot { distance, decay, angle, penumbra, target } => {
                if *c.2 >= 8 {
                    return self.warn_lights();
                }
                let d = (pos - *target).normalize_or_zero();
                l.spots[*c.2] = [
                    pos.x, pos.y, pos.z, *distance, d.x, d.y, d.z, *decay, col.r, col.g, col.b, 0.0,
                    angle.cos(), (angle * (1.0 - penumbra)).cos(), 0.0, 0.0,
                ];
                *c.2 += 1;
            }
            LightKind::Hemisphere { ground } => {
                if *c.3 >= 2 {
                    return self.warn_lights();
                }
                let d = pos.normalize_or_zero();
                let g = ground.scale(light.intensity);
                l.hemis[*c.3] = [d.x, d.y, d.z, 0.0, col.r, col.g, col.b, 0.0, g.r, g.g, g.b, 0.0];
                *c.3 += 1;
            }
        }
    }

    pub(super) fn warn_lights(&mut self) {
        if !self.warned_lights {
            self.warned_lights = true;
            tracing::warn!("orbiterm-gpu: more lights than the shader holds (8 directional, 16 point, 8 spot, 2 hemisphere); ignoring the rest");
        }
    }

    pub(super) fn push_object(&self, objs: &mut Vec<u8>, world: &Mat4, flags: u32, inst_base: u32, joint_base: u32, col_base: u32, color: [f32; 4]) -> u32 {
        let off = objs.len();
        let normal = Mat4::from_mat3(glam::Mat3::from_mat4(*world).inverse().transpose());
        let o = ObjectU { model: mat4_arr(world), normal: mat4_arr(&normal), color, flags, inst_base, joint_base, col_base };
        objs.extend_from_slice(bytemuck::bytes_of(&o));
        pad(objs);
        off as u32
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn mesh_item(
        &mut self,
        scene: &Scene,
        id: NodeId,
        dr: &super::super::Drawable,
        world: &Mat4,
        view: &Mat4,
        order: i32,
        objs: &mut Vec<u8>,
        mats: &mut Vec<Mat4>,
        dest: &Dest<'_>,
        scene_env: Option<&Environment>,
        env_intensity: f32,
    ) -> Option<DrawItem> {
        self.upload_geometry(&dr.geometry);
        let (bg, lkey) = self.prepare_material(&dr.material, scene_env, env_intensity)?;
        let md = dr.material.read();
        let custom = md.custom.clone();
        let kind = md.kind;
        let (side, blending, depth_test, depth_write, color_write, transparent, vertex_colors) =
            (md.side, md.blending, md.depth_test, md.depth_write, md.color_write, md.transparent, md.vertex_colors);
        drop(md);
        let topology = dr.geometry.topology();
        // Morph targets: positions and normals computed on the CPU into this node's own buffers.
        let morph = self.morph_buffers(id, dr);
        let geo = dr.geometry.lock();
        let gg = geo.gpu.as_ref()?;
        let vcount = gg.attrs.get("position").map(|b| b.len / 3).unwrap_or(0);
        if vcount == 0 {
            return None;
        }
        let buf_of = |name: &str| -> Option<wgpu::Buffer> {
            match (name, &morph) {
                ("position", Some((p, _))) => Some(p.clone()),
                ("normal", Some((_, n))) if gg.attrs.contains_key("normal") => Some(n.clone()),
                _ => gg.attrs.get(name).map(|b| b.buf.clone()),
            }
        };
        let mut vbufs = Vec::new();
        let mut vmask = 0u8;
        let shader;
        let mut customs = None;
        match (&custom, kind) {
            (Some(cs), MaterialKind::Custom) => {
                let (key, _) = self.custom_module(cs);
                shader = ShaderKind::Custom(key, lkey);
                for (i, (name, _)) in cs.attributes.iter().enumerate() {
                    match buf_of(name) {
                        Some(b) => {
                            vmask |= 1 << i;
                            vbufs.push(b);
                        }
                        None => vbufs.push(self.def.zeros.clone()),
                    }
                }
                customs = Some(cs.clone());
            }
            _ if topology == Topology::Points => {
                shader = ShaderKind::Points;
                for (i, name) in ["position", "color"].iter().enumerate() {
                    let b = if *name == "color" && !vertex_colors { None } else { buf_of(name) };
                    match b {
                        Some(b) => {
                            // Colour must be 4 floats here.
                            if *name == "color" && geo.attributes.iter().any(|a| a.name == "color" && a.components != 4) {
                                vbufs.push(self.def.ones.clone());
                            } else {
                                vmask |= 1 << i;
                                vbufs.push(b);
                            }
                        }
                        None => vbufs.push(if *name == "color" { self.def.ones.clone() } else { self.def.zeros.clone() }),
                    }
                }
            }
            _ => {
                shader = ShaderKind::Mesh;
                for (i, name) in ["position", "normal", "uv", "color", "skin_index", "skin_weight"].iter().enumerate() {
                    let b = if *name == "color" && !vertex_colors { None } else { buf_of(name) };
                    let comps = geo.attributes.iter().find(|a| a.name == *name).map(|a| a.components).unwrap_or(0);
                    let want = [3, 3, 2, 4, 4, 4][i];
                    debug_assert!(b.is_none() || comps == want, "{name} has {comps} components, not {want}");
                    match b {
                        Some(b) if comps == want => {
                            vmask |= 1 << i;
                            vbufs.push(b);
                        }
                        _ => vbufs.push(if *name == "color" { self.def.ones.clone() } else { self.def.zeros.clone() }),
                    }
                }
            }
        }
        let indexed = gg.index.is_some() && topology != Topology::Points;
        let index = gg.index.as_ref().map(|(b, _)| b.clone());
        let total = if indexed { gg.index.as_ref().unwrap().1 } else { vcount };
        let total = if topology == Topology::Points { vcount } else { total };
        let (first, count) = match geo.draw_range {
            Some((f, c)) => (f.min(total), c.min(total - f.min(total))),
            None => (0, total),
        };
        drop(geo);
        if count == 0 {
            return None;
        }
        let key = PipeKey { shader, topology, side, cw: world.determinant() < 0.0, blend: blending, depth_test, depth_write, color_write, format: dest.format, samples: dest.samples, vmask };
        let Some(pipeline) = self.pipeline(&key, customs.as_ref(), lkey) else {
            self.skipped += 1;
            return None;
        };

        // Object, joints, instances.
        let mut flags = 0u32;
        let (mut joint_base, mut inst_base, mut col_base) = (0u32, 0u32, 0u32);
        let mut instances = 1u32;
        if let Some(sk) = &dr.skin {
            flags |= 1;
            joint_base = mats.len() as u32;
            for (j, ibm) in sk.joints.iter().zip(&sk.inverse_bind) {
                let jw = scene.get(*j).map(|n| n.world).unwrap_or(Mat4::IDENTITY);
                mats.push(jw * *ibm * sk.bind_matrix);
            }
        }
        if let Some(inst) = &dr.instances {
            flags |= 2;
            inst_base = mats.len() as u32;
            instances = inst.matrices.len() as u32;
            if instances == 0 {
                return None;
            }
            mats.extend_from_slice(&inst.matrices);
            if let Some(cols) = &inst.colors {
                flags |= 4;
                col_base = mats.len() as u32;
                for ch in cols.chunks(4) {
                    let mut m = [glam::Vec4::ZERO; 4];
                    for (i, c) in ch.iter().enumerate() {
                        m[i] = c.extend(1.0);
                    }
                    mats.push(Mat4::from_cols(m[0], m[1], m[2], m[3]));
                }
            }
        }
        let obj = self.push_object(objs, world, flags, inst_base, joint_base, col_base, [1.0; 4]);
        let z = (*view * world.w_axis).z;
        let dk = if topology == Topology::Points {
            DrawKind::Points { first, count }
        } else {
            DrawKind::Mesh { first, count, instances, indexed }
        };
        Some(DrawItem { pipeline, mat_bg: bg, vbufs, index, kind: dk, obj, sort: (transparent, order, -z) })
    }

    /// CPU morphing for this node (none when it has no morph targets or all weights are 0).
    pub(super) fn morph_buffers(&mut self, id: NodeId, dr: &super::super::Drawable) -> Option<(wgpu::Buffer, wgpu::Buffer)> {
        if dr.morph_weights.iter().all(|w| *w == 0.0) {
            self.morph.remove(&id);
            return None;
        }
        let gptr = Arc::as_ptr(&dr.geometry.0) as usize;
        let g = dr.geometry.lock();
        if g.morph_targets.is_empty() {
            return None;
        }
        let pos = g.attributes.iter().find(|a| a.name == "position")?;
        let nrm = g.attributes.iter().find(|a| a.name == "normal");
        let need = pos.data.len() * 4;
        let frame = self.frame;
        let stale = match self.morph.get(&id) {
            Some(m) => m.geometry != gptr || m.weights != dr.morph_weights || m.pos.size() < need as u64,
            None => true,
        };
        if stale {
            let mut p = pos.data.clone();
            let mut n = nrm.map(|a| a.data.clone()).unwrap_or_else(|| vec![0.0; p.len()]);
            for (t, w) in g.morph_targets.iter().zip(&dr.morph_weights) {
                if *w == 0.0 {
                    continue;
                }
                for (o, d) in p.iter_mut().zip(&t.position) {
                    *o += d * w;
                }
                for (o, d) in n.iter_mut().zip(&t.normal) {
                    *o += d * w;
                }
            }
            let d = &self.gpu.device;
            let entry = self.morph.entry(id);
            let m = match entry {
                std::collections::hash_map::Entry::Occupied(o) if o.get().pos.size() >= need as u64 && o.get().geometry == gptr => o.into_mut(),
                e => {
                    let mk = || {
                        d.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("morph"),
                            size: need.max(16) as u64,
                            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        })
                    };
                    let mc = MorphCache { geometry: gptr, weights: vec![], pos: mk(), nrm: mk(), seen: frame };
                    match e {
                        std::collections::hash_map::Entry::Occupied(mut o) => {
                            o.insert(mc);
                            o.into_mut()
                        }
                        std::collections::hash_map::Entry::Vacant(v) => v.insert(mc),
                    }
                }
            };
            self.gpu.queue.write_buffer(&m.pos, 0, bytemuck::cast_slice(&p));
            self.gpu.queue.write_buffer(&m.nrm, 0, bytemuck::cast_slice(&n));
            m.weights = dr.morph_weights.clone();
        }
        let m = self.morph.get_mut(&id)?;
        m.seen = frame;
        Some((m.pos.clone(), m.nrm.clone()))
    }
}
