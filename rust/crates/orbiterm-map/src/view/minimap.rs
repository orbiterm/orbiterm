//! The top view in the corner.
use super::*;

impl MapView {
    /// A click or drag on the minimap moves the view there.
    pub(super) fn mini_jump(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        let m = self.local(p);
        let (x0, y0) = (self.size.0 - 8.0 - 128.0 + 1.0, self.size.1 - 8.0 - 88.0 + 1.0);
        let now = self.now();
        self.world.note_input(now, false);
        self.world.jump_to((m.x - x0 - MINI.0 / 2.0) / MINI_SCALE, (m.y - y0 - MINI.1 / 2.0) / MINI_SCALE, now);
        self.wake();
        cx.notify();
    }

    /// What the top view draws, in the minimap's own pixels (the box without its border).
    pub(super) fn mini_prims(&self) -> Vec<Prim> {
        let w = &self.world;
        let (s, (mw, mh)) = (MINI_SCALE, MINI);
        let (cx0, cy0) = (mw / 2.0, mh / 2.0);
        let hsl = |hex: u32, a: f32| -> Hsla { let h: Hsla = rgba((hex << 8) | 0xff).into(); h.opacity(a) };
        let col = |c: orbiterm_gpu::scene::Color, a: f32| -> Hsla {
            let [r, g, b] = c.to_srgb();
            Hsla::from(Rgba { r, g, b, a })
        };
        let mut prims: Vec<Prim> = Vec::new();
        let circle = |x: f32, y: f32, r: f32| -> Vec<(f32, f32)> { (0..=64).map(|i| { let t = i as f32 / 64.0 * std::f32::consts::TAU; (x + t.cos() * r, y + t.sin() * r) }).collect() };
        for n in &w.sessions {
            if n.dying != 0.0 || n.home_kind != Some(HomeKind::Orbit) {
                continue;
            }
            let pts = (0..=40)
                .map(|i| {
                    let t = i as f32 / 40.0 * std::f32::consts::TAU;
                    let p = n.quat * Vec3::new(t.cos() * n.r, t.sin() * n.r, 0.0);
                    (cx0 + p.x * s, cy0 + p.z * s)
                })
                .collect();
            prims.push(Prim::Line(pts, col(n.hue, 0.35), false));
        }
        for st in &w.stations {
            prims.push(Prim::Quad(cx0 + st.pos.x * s - 2.0, cy0 + st.pos.z * s - 2.0, 4.0, 4.0, col(st.col, 1.0)));
        }
        let lane: Vec<_> = w.ships.iter().filter(|s| s.on_lane()).collect();
        if !lane.is_empty() {
            prims.push(Prim::Line(circle(cx0, cy0, LANE_R * s), hsl(ICE, 0.22), true));
            for sh in &lane {
                let (px_, py_) = (cx0 + sh.pos.x * s, cy0 + sh.pos.z * s);
                let (dx, dy) = (-sh.theta.sin(), sh.theta.cos());
                prims.push(Prim::Poly(
                    vec![(px_ + dx * 4.0, py_ + dy * 4.0), (px_ - dx * 3.0 - dy * 2.6, py_ - dy * 3.0 + dx * 2.6), (px_ - dx * 3.0 + dy * 2.6, py_ - dy * 3.0 - dx * 2.6)],
                    hsl(ICE, if sh.t.running { 1.0 } else { 0.45 }),
                ));
            }
        }
        prims.push(Prim::Poly(circle(cx0, cy0, 3.2), col(w.pal.accent, 1.0)));
        for n in &w.sessions {
            if n.dying != 0.0 || n.home_kind != Some(HomeKind::Orbit) || !n.visible {
                continue;
            }
            prims.push(Prim::Poly(circle(cx0 + n.pos.x * s, cy0 + n.pos.z * s, if n.mode == Mode::Drag { 3.4 } else { 2.4 }), col(n.color, 1.0)));
        }
        let frame: Vec<(f32, f32)> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .map(|(nx, ny)| {
                let p = crate::sim::cam::ground_point(&w.cam, *nx, *ny);
                ((cx0 + p.x * s).clamp(-4.0, mw + 4.0), (cy0 + p.z * s).clamp(-4.0, mh + 4.0))
            })
            .collect();
        prims.push(Prim::Line(frame, col(w.pal.soft, 0.85), true));
        prims
    }

    pub(super) fn minimap(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let w = &self.world;
        let prims = self.mini.clone();
        // 128 x 88 with its border: the drawing has 126 x 86.
        let m = div()
            .id("minimap")
            .occlude()
            .tooltip(orbiterm_ui::tip(i18n::t("app.minimap")))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                this.hold = Some(Hold::Mini);
                this.mini_jump(e.position, cx);
            }))
            .absolute()
            .right(pt(8.0))
            .bottom(pt(8.0))
            .w(pt(128.0))
            .h(pt(88.0))
            .border_1()
            .border_color(ca("accent", 0.32))
            .bg(ca("bg", 0.74))
            .map(|d| match hand() {
                Hand::Usual => d,
                Hand::Characters => d.border_color(hair()).bg(over_map()),
                Hand::Blocks => d.border_color(line()).bg(c("panel")),
            })
            .overflow_hidden()
            .cursor(CursorStyle::Crosshair);
        let m = m.child(
            canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    let at = |x: f32, y: f32| point(b.left() + pt(x), b.top() + pt(y));
                    let ok = |pts: &[(f32, f32)]| pts.len() > 1 && pts.iter().all(|(x, y)| x.is_finite() && y.is_finite());
                    for p in prims.iter() {
                        match p {
                            Prim::Line(pts, c, closed) => {
                                if !ok(pts) {
                                    continue;
                                }
                                let mut pb = PathBuilder::stroke(pt(1.0));
                                for (i, (x, y)) in pts.iter().enumerate() {
                                    if i == 0 { pb.move_to(at(*x, *y)) } else { pb.line_to(at(*x, *y)) }
                                }
                                if *closed {
                                    pb.close();
                                }
                                if let Ok(path) = pb.build() {
                                    window.paint_path(path, *c);
                                }
                            }
                            Prim::Quad(x, y, qw, qh, c) => window.paint_quad(fill(Bounds::new(at(*x, *y), size(pt(*qw), pt(*qh))), *c)),
                            Prim::Poly(pts, c) => {
                                if !ok(pts) {
                                    continue;
                                }
                                let mut pb = PathBuilder::fill();
                                for (i, (x, y)) in pts.iter().enumerate() {
                                    if i == 0 { pb.move_to(at(*x, *y)) } else { pb.line_to(at(*x, *y)) }
                                }
                                pb.close();
                                if let Ok(path) = pb.build() {
                                    window.paint_path(path, *c);
                                }
                            }
                        }
                    }
                },
            )
            .absolute()
            .size_full(),
        );
        let parked = w.sessions.iter().filter(|n| n.dying == 0.0 && n.home_kind == Some(HomeKind::Park)).count() + w.ships.iter().filter(|s| s.dying == 0.0 && s.home_kind == Some("park")).count();
        m.children((parked > 0).then(|| {
            let waiting = w.sessions.iter().any(|n| n.home_kind == Some(HomeKind::Park) && n.status == "waiting");
            div().absolute().left(pt(4.0)).bottom(pt(2.0)).font_family(fonts::FAMILY).text_size(pt(8.0)).text_color(rgba(w.pal.colors.state(if waiting { "waiting" } else { "idle" }) << 8 | 0xff)).child(i18n::tp("orbit.parked", &[("n", &parked.to_string())]))
        }))
    }
}

/// A piece of the minimap's drawing.
pub(super) enum Prim {
    Line(Vec<(f32, f32)>, Hsla, bool),
    Quad(f32, f32, f32, f32, Hsla),
    Poly(Vec<(f32, f32)>, Hsla),
}
/// The minimap's drawing in pixels, and its scale: the stations' ring fits in.
const MINI: (f32, f32) = (126.0, 86.0);
const MINI_SCALE: f32 = (MINI.1 * 0.5 - 5.0) / (k::STATION_R + 24.0);
