//! The activity core: the gauge at the middle of the map, drawn into canvas textures shown face-on.
use super::theme::{Drawn, MapTheme};
use super::util::{Fonts, Rgb8, paint, paint8, tex_opts, to_rgb8};
use crate::sim::base::{TAU, turned, wave};
use orbiterm_gpu::Vec3;
use orbiterm_gpu::canvas::{Align, Baseline, Canvas, Paint};
use orbiterm_gpu::scene::{Blending, Material, MaterialData, Node, NodeId, OVER_CELLS, Scene, Texture};
use own::OwnCore;
use std::f32::consts::FRAC_PI_2;

mod own;

/// The day's figures for the gauge (`T` of core.js) with the texts already in the app's language.
pub struct CoreStats {
    pub tools: u32,
    pub ok_rate: f32,
    pub cache_hit: f32,
    /// The calls of each minute of the last half hour.
    pub minutes: Vec<f32>,
    /// `orbit.callsToday` with n, `orbit.toolsMin`, `orbit.okCache` with ok and cache, in the app's language.
    pub calls_today: String,
    pub tools_min: String,
    pub ok_cache: String,
}

const S: u32 = 512;
const SF: f32 = S as f32;
const C: f32 = SF / 2.0;
const RC: f32 = 118.0; // core radius in canvas px
const K: f32 = RC / 55.0; // the 2D core radius was about 55 px
/// How far out the dark disc behind it goes.
const REACH: f32 = RC + 12.0 * K;

pub struct Core {
    fonts: Fonts,
    group: NodeId,
    /// How wide its pictures are on the map.
    world: f32,
    /// The halo, the ticks and the arcs: a ring of strands has none.
    round: [NodeId; 3],
    body: NodeId,
    own: Option<OwnCore>,
    halo_mat: Material,
    ticks_mat: Material,
    arcs_mat: Material,
    occluder_cv: Canvas,
    occluder_tex: Texture,
    ticks_cv: Canvas,
    ticks_tex: Texture,
    body_cv: Canvas,
    body_tex: Texture,
    key: String,
    theme: MapTheme,
}

impl Core {
    /// `radius`: the core's radius on the map. `glow`: the soft disc.
    pub fn build(scene: &mut Scene, parent: NodeId, fonts: &Fonts, glow: Texture, radius: f32, theme: &MapTheme) -> Core {
        let world = (SF / RC) * radius;
        let group = scene.add_child(parent, Node::group());
        let sprite = |scene: &mut Scene, map: Texture, f: &dyn Fn(&mut MaterialData)| -> (NodeId, Material) {
            let m = Material::sprite(map);
            {
                let mut d = m.write();
                d.transparent = true;
                d.depth_write = false;
                f(&mut d);
            }
            let mut n = Node::sprite(m.clone());
            n.scale = Vec3::splat(world);
            (scene.add_child(group, n), m)
        };
        let additive = |d: &mut MaterialData| d.blending = Blending::Additive;

        let halo_mat = Material::sprite(glow);
        {
            let mut d = halo_mat.write();
            d.transparent = true;
            d.depth_write = false;
            d.blending = Blending::Additive;
            d.opacity = 0.45;
        }
        let mut hn = Node::sprite(halo_mat.clone());
        hn.scale = Vec3::splat(radius * 3.4);
        let halo = scene.add_child(group, hn);

        let occluder_cv = Canvas::new(256, 256);
        let occluder_tex = occluder_cv.to_texture(tex_opts());
        sprite(scene, occluder_tex.clone(), &|d| {
            d.transparent = false;
            d.depth_write = true;
            d.alpha_test = 0.5;
        });

        let ticks_cv = Canvas::new(S, S);
        let ticks_tex = ticks_cv.to_texture(tex_opts());
        let (ticks, ticks_mat) = sprite(scene, ticks_tex.clone(), &additive);

        let mut arcs_cv = Canvas::new(S, S);
        arcs_cv.set_stroke(Paint::Color([157, 107, 255], 0.7));
        arcs_cv.set_line_width(2.8);
        for j in 0..3 {
            let a = j as f32 * TAU / 3.0;
            arcs_cv.begin_path();
            arcs_cv.arc(C, C, RC + 27.0 * K, a, a + 0.9, false);
            arcs_cv.stroke();
        }
        let arcs_tex = arcs_cv.to_texture(tex_opts());
        let (arcs, arcs_mat) = sprite(scene, arcs_tex, &additive);

        let body_cv = Canvas::new(S, S);
        let body_tex = body_cv.to_texture(tex_opts());
        let (body, _) = sprite(scene, body_tex.clone(), &|d| d.tone_mapped = false);

        let mut core = Core {
            fonts: fonts.clone(),
            group,
            world,
            round: [halo, ticks, arcs],
            body,
            own: None,
            halo_mat,
            ticks_mat,
            arcs_mat,
            occluder_cv,
            occluder_tex,
            ticks_cv,
            ticks_tex,
            body_cv,
            body_tex,
            key: String::new(),
            theme: theme.clone(),
        };
        core.paint(scene, theme);
        core
    }

    /// The theme's colours: the halo, the dark disc, the ticks, and the body on its next draw.
    pub fn paint(&mut self, scene: &mut Scene, theme: &MapTheme) {
        self.theme = theme.clone();
        let p = theme;
        if let Some(own) = self.own.take() {
            own.remove(scene);
        }
        self.own = OwnCore::new(scene, self.group, self.world, theme);
        let reach = self.own.as_ref().map_or(REACH, OwnCore::reach);
        for id in self.round {
            scene.node_mut(id).visible = p.drawn != Drawn::Dots;
        }
        scene.node_mut(self.body).layer = if p.drawn.in_cells() { OVER_CELLS } else { 0 };
        self.halo_mat.write().color = p.accent.scale(1.3);
        let x = &mut self.occluder_cv;
        x.clear_rect(0.0, 0.0, 256.0, 256.0);
        x.set_fill(paint(p.tint_hex(0x0d0805), 1.0));
        x.begin_path();
        x.arc(128.0, 128.0, reach / SF * 256.0, 0.0, TAU, false);
        x.fill();
        x.update_texture(&self.occluder_tex);
        let x = &mut self.ticks_cv;
        x.clear_rect(0.0, 0.0, SF, SF);
        x.set_line_width(2.4);
        for i in 0..90 {
            let a = i as f32 / 90.0 * TAU;
            let big = i % 5 == 0;
            x.set_stroke(paint(p.soft, if big { 0.6 } else { 0.25 }));
            x.begin_path();
            let r1 = RC + 13.0 * K;
            let r2 = RC + (if big { 21.0 } else { 16.0 }) * K;
            x.move_to(C + a.cos() * r1, C + a.sin() * r1);
            x.line_to(C + a.cos() * r2, C + a.sin() * r2);
            x.stroke();
        }
        x.update_texture(&self.ticks_tex);
        self.key.clear();
    }

    fn ring(&mut self, r: f32, frac: f32, col: Paint, rest: Paint, w: f32) {
        let bx = &mut self.body_cv;
        bx.set_line_width(w);
        bx.set_stroke(rest);
        bx.begin_path();
        bx.arc(C, C, r, 0.0, TAU, false);
        bx.stroke();
        if frac > 0.0 {
            bx.set_stroke(col);
            bx.begin_path();
            bx.arc(C, C, r, -FRAC_PI_2, -FRAC_PI_2 + frac.min(1.0) * TAU, false);
            bx.stroke();
        }
    }

    /// `by_cat`: the calls of each tool category, in the categories' order, with each one's colour; `num`: calls a
    /// minute. Draws only when something changed.
    pub fn draw(&mut self, t: &CoreStats, by_cat: &[(Rgb8, f32)], num: f32) {
        let next = format!("{}|{:.1}|{:.3}|{:.2}|{:?}|{:?}", t.tools, num, t.ok_rate, t.cache_hit, by_cat.iter().map(|c| c.1).collect::<Vec<_>>(), t.minutes);
        if next == self.key {
            return;
        }
        self.key = next;
        self.body_cv.clear_rect(0.0, 0.0, SF, SF);
        let strands = self.theme.drawn == Drawn::Dots;
        if !strands {
            self.shine();
        }
        match &mut self.own {
            Some(own) => own.draw(&mut self.body_cv, &self.fonts, t, by_cat, num),
            None => self.gauges(t, by_cat),
        }
        if !strands {
            self.write(t, num);
        }
        self.body_cv.update_texture(&self.body_tex);
    }

    /// The accent's light in the middle.
    fn shine(&mut self) {
        let accent = to_rgb8(self.theme.accent);
        let bx = &mut self.body_cv;
        bx.set_fill(Paint::Radial { c0: (C, C), r0: 0.0, c1: (C, C), r1: RC - 16.0 * K, stops: vec![(0.0, accent, 0.2), (1.0, accent, 0.0)] });
        bx.begin_path();
        bx.arc(C, C, RC - 16.0 * K, 0.0, TAU, false);
        bx.fill();
    }

    /// The three rings: the tools' shares, the calls that worked, the cache.
    fn gauges(&mut self, t: &CoreStats, by_cat: &[(Rgb8, f32)]) {
        let total: f32 = by_cat.iter().map(|c| c.1).sum();
        self.body_cv.set_line_width(6.0 * K);
        if total > 0.0 {
            let mut a0 = -FRAC_PI_2;
            for (c, v) in by_cat {
                if *v <= 0.0 {
                    continue;
                }
                let a1 = a0 + v / total * TAU;
                let bx = &mut self.body_cv;
                bx.set_stroke(paint8(*c, 1.0));
                bx.begin_path();
                bx.arc(C, C, RC + 4.0 * K, a0 + 0.012, (a0 + 0.013).max(a1 - 0.012), false);
                bx.stroke();
                a0 = a1;
            }
        } else {
            self.ring(RC + 4.0 * K, 0.0, Paint::Color([0, 0, 0], 1.0), Paint::Color([255, 255, 255], 0.06), 6.0 * K);
        }
        self.ring(RC - 6.0 * K, t.ok_rate, Paint::Color([61, 255, 168], 1.0), Paint::Color([255, 77, 77], 0.55), 3.0 * K);
        self.ring(RC - 13.0 * K, t.cache_hit, paint(self.theme.accent, 1.0), Paint::Color([255, 255, 255], 0.08), 3.0 * K);
    }

    /// The figures in the middle.
    fn write(&mut self, t: &CoreStats, num: f32) {
        let (p, small) = (&self.theme, (RC * 0.13).round());
        let bx = &mut self.body_cv;
        bx.set_text_align(Align::Center);
        bx.set_text_baseline(Baseline::Alphabetic);
        bx.set_fill(paint(p.txt, 0.62));
        bx.set_font(&self.fonts.regular, small);
        bx.fill_text(&t.calls_today, C, C - RC * 0.36);
        bx.set_fill(paint(p.hi, 1.0));
        bx.set_font(&self.fonts.bold, (RC * 0.42).round());
        bx.fill_text(&format!("{num:.1}"), C, C + RC * 0.1);
        bx.set_fill(paint(p.soft, 0.92));
        bx.set_font(&self.fonts.regular, small);
        bx.fill_text(&t.tools_min, C, C + RC * 0.3);
        bx.set_fill(paint(p.txt, 0.62));
        bx.fill_text(&t.ok_cache, C, C + RC * 0.48);
    }

    pub fn update(&mut self, now: f64, heat: f32) {
        self.ticks_mat.write().rotation = -turned(now, 14000.0);
        self.arcs_mat.write().rotation = turned(now, 6000.0);
        if let Some(own) = &self.own {
            own.turn(turned(now, 40000.0));
        }
        self.halo_mat.write().opacity = 0.14 + 0.08 * (0.5 + 0.5 * wave(now, 700.0, 0.0)) + 0.12 * heat;
    }
}
