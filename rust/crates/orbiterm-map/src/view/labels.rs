//! What stands over the picture: the names, a tip, and what power save changes.
use super::*;
use orbiterm_ui::glow::{self, Glow};

impl MapView {
    fn px(&self, p: Vec3) -> Option<(f32, f32)> {
        let s = self.world.cam.to_screen(p);
        (s.z > -1.0 && s.z < 1.0).then_some((s.x, s.y))
    }
    /// A text anchored at a point: `up` puts it above the point, else under it.
    fn word(&self, at: (f32, f32), up: bool, child: impl IntoElement) -> Div {
        let d = div().absolute().left(pt(at.0)).w(pt(0.0)).flex().justify_center();
        if up { d.bottom(pt(self.size.1 - at.1)) } else { d.top(pt(at.1)) }.child(child)
    }
    pub(super) fn labels(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out: Vec<AnyElement> = Vec::new();
        if self.size.0 < 8.0 {
            return out;
        }
        let w = &self.world;
        // orbit.css `#space.far`: farther out than one and a half times the fitted distance.
        let far = w.cam.dist > w.cam.fit * 1.5;
        let now = self.now();
        // `.stl .live`: blinks between .45 and 1 every half second, in the box style.css gives any `.live`, empty as well.
        let blink = 0.725 + 0.275 * wave(now, 1000.0 / std::f64::consts::TAU, 0.0);
        for st in &w.stations {
            let Some(at) = self.px(st.label_pos) else { continue };
            let col = Hsla::from(rgba((CATS[st.i].1 << 8) | 0xff));
            let last = w.station_last(st.i);
            let head = div()
                .flex()
                .gap(pt(5.0))
                .child(glow(i18n::t(&format!("app.station.{}", st.c)), 9.0, col, true))
                .child(glow(st.count.to_string(), 9.0, c("txt"), false))
                .child(
                    orbiterm_ui::faded(div(), c("accent"), col, black(), blink).ml(pt(4.0)).px(pt(5.0)).py(pt(1.0)).text_size(pt(5.4)).line_height(relative(1.3))
                        .children((st.live > 0).then(|| halo(i18n::tp("orbit.live", &[("n", &st.live.to_string())])).spaced(0.1))),
                );
            let body = div()
                .id(st.c)
                .flex()
                .flex_col()
                .items_center()
                .opacity(if st.hid { 0.0 } else { 1.0 })
                .transition(orbiterm_ui::motion::ms(250))
                .child(head)
                .children((!far && !last.is_empty()).then(|| words(halo(last).within(pt(130.0)), 9.0, rgba(0xf5ebe09e).into(), false)));
            out.push(self.word(at, false, body).into_any_element());
        }
        self.session_names(far, now, &mut out, cx);
        self.ship_names(far, &mut out);
        self.box_names(&mut out);
        for l in &w.bolt_labels {
            let Some(at) = self.px(l.pos) else { continue };
            let [r, g, b] = l.color.to_srgb();
            out.push(div().absolute().left(pt(at.0 + 9.0)).bottom(pt(self.size.1 - at.1 + 6.0)).opacity(l.opacity).whitespace_nowrap().child(glow(l.text.clone(), 10.0, Hsla::from(Rgba { r, g, b, a: 1.0 }), false)).into_any_element());
        }
        if w.state.as_ref().is_some_and(|s| s.sessions.is_empty()) {
            if let Some(at) = self.px(-w.cam.up * (k::CORE_R * 1.7)) {
                out.push(self.word(at, false, glow("no Claude Code session in the last 30 min".into(), 10.0, c("dim"), false)).into_any_element());
            }
        }
        out
    }

    /// A session's title, what floats up from it, and its subagents' names.
    fn session_names(&self, far: bool, now: f64, out: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        for s in &self.world.sessions {
            if s.label_vis {
                if let Some(at) = self.px(s.label_pos) {
                    let gone = far || s.title_hid;
                    let o = if gone { 0.0 } else if s.status == "ended" { 0.55 } else { 1.0 };
                    // The title is its session: to look at, to press, to drag.
                    let (moved, pressed) = (s.sid.clone(), s.sid.clone());
                    let label = div()
                        .id(SharedString::from(format!("sl-{}", s.sid)))
                        .opacity(o)
                        .transition(orbiterm_ui::motion::ms(250))
                        .when(!gone, |d| {
                            d.on_mouse_move(cx.listener(move |this, _, _, _| this.title = Some(moved.clone())))
                                .on_any_mouse_down(cx.listener(move |this, _, _, _| this.title = Some(pressed.clone())))
                        })
                        .child(words(glow::glow(s.title(), 4.0, black()).and(2.0, black()).down(1.0), 10.0, rgba(0xf5ebe0e0).into(), false).line_height(relative(1.25)));
                    out.push(self.word(at, s.label_up, label).into_any_element());
                }
                if let Some(at) = self.px(s.ft_pos).filter(|_| !far) {
                    let stack = div().flex().flex_col().items_center().gap(pt(2.0)).children(s.floats.iter().filter_map(|f| {
                        let age = ((now - f.t0) / f.life) as f32;
                        if !(0.0..1.0).contains(&age) {
                            return None;
                        }
                        // `ft-life`: in over the first 8 %, out over the last 15 %.
                        let (op, ty) = if age < 0.08 { (age / 0.08, 8.0 * (1.0 - age / 0.08)) } else if age < 0.85 { (1.0, 0.0) } else { (1.0 - (age - 0.85) / 0.15, -10.0 * (age - 0.85) / 0.15) };
                        let [r, g, b] = f.color.to_srgb();
                        Some(div().relative().top(pt(ty)).opacity(op).px(pt(5.0)).py(pt(1.0)).max_w(pt(320.0)).overflow_hidden().whitespace_nowrap().text_ellipsis().bg(ca("bg", 0.8)).text_size(pt(if f.bold { 11.0 } else { 10.0 })).when(f.bold, |d| d.font_weight(FontWeight::BOLD)).text_color(Hsla::from(Rgba { r, g, b, a: 1.0 })).child(f.text.clone()))
                    }));
                    out.push(self.word(at, true, stack).into_any_element());
                }
            }
            for d in &s.drones {
                if !d.label_visible {
                    continue;
                }
                let Some(at) = self.px(d.label_pos) else { continue };
                let idle = i18n::tp("orbit.idle", &[("n", &(((orbiterm_base::now_ms() - d.ag.last_ts) / 60000.0).floor().max(1.0) as i64).to_string())]);
                let fallback = i18n::t("orbit.subagent");
                let name = clip(if !d.ag.raw.desc.is_empty() { &d.ag.raw.desc } else if !d.ag.raw.kind.is_empty() { &d.ag.raw.kind } else { &fallback }, if d.parked() { 14 } else { 18 });
                let shown = if d.parked() { if d.label_hovered { format!("{name} · {idle}") } else { idle } } else { name };
                out.push(self.word(at, false, div().whitespace_nowrap().px(pt(4.0)).bg(rgba(0x080414d1)).text_color(rgba(0xd6c3ffff)).text_size(pt(8.0)).child(shown)).into_any_element());
            }
        }
    }

    /// The plain terminals' names.
    fn ship_names(&self, far: bool, out: &mut Vec<AnyElement>) {
        let w = &self.world;
        for sh in &w.ships {
            if sh.dying != 0.0 || (far && sh.home_kind != Some("park")) {
                continue;
            }
            let Some(at) = self.px(sh.pos - w.cam.up * (10.6 * sh.size)) else { continue };
            let t = &sh.t;
            let name = if t.running { clip(if t.cmd.is_empty() { "running" } else { &t.cmd }, 30) } else if t.dir.is_empty() { "terminal".into() } else { t.dir.clone() };
            let sub = if t.left { i18n::tp("orbit.term.left", &[("dir", &t.dir)]) } else if t.running { format!("{}{}", t.dir, if t.cpu >= 1.0 { format!(" · {}", i18n::tp("orbit.cpu", &[("n", &t.cpu.round().to_string())])) } else { String::new() }) } else { i18n::t("orbit.term.idle") };
            // `.shl`, `.shl.idle`, `.shl.left`
            let (head, rest): (Hsla, Hsla) = if t.left { (rgba(0xffa040ff).into(), rgba(0xffbe78b3).into()) } else if t.running { (rgba(0x8fd3ffff).into(), rgba(0xd6ecff94).into()) } else { (rgba(0x8fd3ffa0).into(), rgba(0xd6ecff94).into()) };
            let bold = t.running || t.left;
            let body = div().flex().flex_col().items_center().child(glow(name, 9.0, head, bold)).child(glow(sub, 9.0, rest, false));
            out.push(self.word(at, false, body).into_any_element());
        }
    }

    /// What eats the processor, over its box.
    fn box_names(&self, out: &mut Vec<AnyElement>) {
        for b in &self.world.boxes {
            if b.dying != 0.0 {
                continue;
            }
            let Some(at) = self.px(b.pos) else { continue };
            // `.mtl`, anchored at (0.5, 1.6): its bottom lies 60 % of its own height above the point.
            let alarm = |text: String| glow::glow(text, 6.0, black()).and(3.0, black()).and(10.0, rgba(0xff321ecc).into());
            let body = div()
                .flex()
                .flex_col()
                .items_center()
                .mb(pt(0.6 * 2.0 * 13.0))
                .child(words(alarm(i18n::tp("orbit.cpu.warn", &[("name", &b.r.name)])), 10.0, rgba(0xff5a3cff).into(), true))
                .child(words(alarm(i18n::tp("orbit.cpu", &[("n", &b.r.cpu.round().to_string())])), 10.0, rgba(0xffb3a6ff).into(), false));
            out.push(self.word(at, true, body).into_any_element());
        }
    }

    /// The tip of what the pointer is on, beside it: on its other side where it would not fit. None while the camera
    /// goes by itself.
    pub(super) fn tip_view(&self) -> Option<impl IntoElement> {
        let (tip, at) = self.tip.as_ref().filter(|_| self.world.cine.is_none())?;
        let lines = tip.iter().map(|(kind, text)| {
            let row = |color: Hsla| div().mt(pt(3.0)).text_color(color);
            let hex = |hex: &u32| Hsla::from(rgba((hex << 8) | 0xff));
            match kind {
                Kind::Head(h) => div().text_color(hex(h)).font_weight(FontWeight::BOLD).child(text.clone()),
                Kind::Main(color) => row(color.as_ref().map_or_else(|| c("txt"), hex)).child(text.clone()),
                Kind::Dim => row(c("dim")).child(text.clone()),
                Kind::Branch(from) => row(c("dim")).child(StyledText::new(text.clone()).with_highlights([(*from..text.len(), HighlightStyle::color(c("accent-soft")))])),
            }
        });
        let body = tip_box().max_w(pt(360.0)).children(lines).backdrop(backdrop::MENU.0, backdrop::MENU.1, pt(0.0));
        let (at, (w, h)) = (*at, self.size);
        Some(
            canvas(
                move |b, window, cx| {
                    let mut body = body.into_any_element();
                    let own = body.layout_as_root(size(AvailableSpace::MaxContent, AvailableSpace::MinContent), window, cx);
                    let (tw, th) = (f32::from(own.width) / zoom(), f32::from(own.height) / zoom());
                    let left = if at.x + 16.0 + tw > w - 6.0 { at.x - tw - 16.0 } else { at.x + 16.0 };
                    let top = if at.y + 14.0 + th > h - 6.0 { at.y - th - 14.0 } else { at.y + 14.0 };
                    body.prepaint_at(b.origin + point(pt(left.max(6.0)), pt(top.max(22.0))), window, cx);
                    body
                },
                |_, mut body, window, cx| body.paint(window, cx),
            )
            .absolute()
            .inset_0(),
        )
    }

    /// What power save changes, in the map's own numbers, under its switch.
    pub(super) fn save_view(&self, window: &Window) -> Option<impl IntoElement> {
        let s = self.save_tip.then_some(self.save)?;
        let t = |key: &str| i18n::t(&format!("app.power.{key}"));
        let tp = |key: &str, p: &[(&str, &str)]| i18n::tp(&format!("app.power.{key}"), p);
        let saver = orbiterm_cloud::platform::saver();
        let full = FRONT.dpr.min(window.scale_factor());
        let saved = SAVER.dpr.min(full);
        let row = |what: String, off: String, on: String| {
            div()
                .mt(pt(3.0))
                .flex()
                .text_color(c("txt"))
                .child(div().flex_none().w(pt(92.0)).text_color(c("dim")).child(what))
                .child(div().min_w_0().child(StyledText::new(format!("{off} → {on}")).with_highlights([(
                    off.len() + " → ".len()..off.len() + " → ".len() + on.len(),
                    HighlightStyle { color: Some(c("accent-soft")), font_weight: Some(FontWeight::BOLD), ..Default::default() },
                )])))
        };
        let dim = |text: String| div().mt(pt(3.0)).text_color(c("dim")).child(text);
        let fps = |n: f32| tp("fpsVal", &[("n", &n.to_string())]);
        let why = s.automatic.then(|| if s.low_power { tp("why.saver", &[("saver", saver)]) } else { tp("why.battery", &[("n", &s.battery.unwrap_or(0).to_string())]) });
        let auto = if s.auto { tp("auto.on", &[("n", &THRESHOLD.to_string()), ("saver", saver)]) } else { t("auto.off") };
        Some(
            tip_box()
                .absolute()
                .top(pt(42.0))
                .right(pt(8.0))
                .w(pt(340.0))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(em(0.6))
                        .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(tp("head", &[("state", &t(if s.on { "on" } else { "off" }))])))
                        .children(why.map(|w| div().text_color(c("amber")).child(w))),
                )
                .child(dim(t("intro")))
                .child(row(t("fps"), fps(FRONT.fps), fps(SAVER.fps)))
                .children((saved < full).then(|| {
                    let less = (100.0 * (1.0 - (saved / full).powi(2))).round();
                    row(t("res"), format!("{full}×"), tp("resVal", &[("saved", &saved.to_string()), ("pct", &less.to_string())]))
                }))
                .child(row(t("tour"), t("tour.away"), t("tour.never")))
                .child(dim(tp("same", &[("bfps", &BEHIND.fps.to_string()), ("bdpr", &BEHIND.dpr.to_string()), ("ffps", &FRONT.fps.to_string())])).mt(pt(8.0)))
                .child(dim(format!("{auto} · {}", t("settings"))))
                .child(dim(t(if s.on { "clickOff" } else { "clickOn" })))
                .backdrop(backdrop::MENU.0, backdrop::MENU.1, pt(0.0)),
        )
    }
}

/// `#tip`, `#pwr-tip`: the box of a tip on the map.
fn tip_box() -> Div {
    div()
        .px(pt(10.0))
        .py(pt(8.0))
        .border_1()
        .border_color(c("accent-soft"))
        .bg(ca("surface", 0.8))
        .shadow(vec![BoxShadow { color: ca("accent", 0.3), offset: point(pt(0.0), pt(0.0)), blur_radius: pt(24.0), spread_radius: pt(0.0), inset: false }])
        .text_size(em(1.0))
}

/// A text in the black halo that keeps it readable over the picture (`text-shadow: 0 0 4px #000, 0 0 2px #000`).
fn glow(text: String, size: f32, color: Hsla, bold: bool) -> Div {
    words(halo(text), size, color, bold)
}

fn halo(text: String) -> Glow {
    glow::glow(text, 4.0, black()).and(2.0, black())
}

fn words(text: Glow, size: f32, color: Hsla, bold: bool) -> Div {
    div().whitespace_nowrap().line_height(relative(1.3)).text_size(pt(size)).text_color(color).when(bold, |d| d.font_weight(FontWeight::BOLD)).child(text)
}
