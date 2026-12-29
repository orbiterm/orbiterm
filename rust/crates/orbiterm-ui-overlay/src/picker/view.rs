//! The picker's keys, lists and the way it draws its parts: the second half of `Picker`.

use super::*;
use orbiterm_base::paths;

impl Picker {
    pub(super) fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() || self.closing.is_some() {
            return;
        }
        let m = ev.keystroke.modifiers;
        let n = self.visible.len();
        let cmd = m.platform || m.control;
        match ev.keystroke.key.as_str() {
            "escape" => self.cancel(false, window, cx),
            // Tab stays among the picker's own controls; the page behind has no part in it.
            "tab" => {
                if m.shift { window.focus_prev(cx) } else { window.focus_next(cx) }
                if !self.root.contains_focused(window, cx) {
                    let filter = self.filter.read(cx).focus_handle(cx);
                    window.focus(&filter, cx);
                }
            }
            // As main has it: with a list, even Cmd+Down only moves the selection (its Cmd+Down "go in" is never reached).
            "down" if n > 0 => self.select(self.sel.map_or(0, |s| (s + 1).min(n - 1)), window, cx),
            "up" if cmd => self.up(window, cx),
            "up" if n > 0 => self.select(self.sel.map_or(0, |s| s.saturating_sub(1)), window, cx),
            "right" if self.sel.is_some() => {
                if let Some(p) = self.sel.and_then(|v| self.entry(v)).map(|e| e.path.clone()) {
                    self.go(p, None, window, cx);
                }
            }
            "left" if self.query.is_empty() => self.up(window, cx),
            "enter" => {
                if m.alt || (self.worktree && self.assign.is_none()) {
                    self.open_worktree(None, window, cx);
                } else {
                    self.choose(window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn tile(&self, i: usize, side: Side, calm: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let slot = self.slots.get(i).cloned().flatten();
        let assigning = self.assign == Some(i);
        let dim = self.assign.is_some() && !assigning;
        // It flies out of the window as that opens, back into it as it closes, and leans out under the pointer.
        let hot = self.hot == Some(i) && self.closing.is_none();
        let come = self.tiled.map_or(0.0, |s| bezier(0.2, 0.9, 0.3, 1.2, part(s, if calm { 0.0 } else { (160.0 + i as f32 * 32.0 - (s - self.opened).as_secs_f32() * 1000.0).max(0.0) }, TILE_IN)));
        let gone = self.closing.map_or(0.0, |s| into(part(s, 0.0, TILE_OUT)));
        let (from, since) = self.pops[i];
        let pop = mix(from, if hot { 6.0 } else { 0.0 }, bezier(0.2, 0.9, 0.3, 1.3, part(since, 0.0, HOT)));
        let reach = if calm { 0.0 } else { pop - 46.0 * (1.0 - come) - 27.6 * gone };
        let (dx, dy) = side.out();
        let flash = self.flash.filter(|f| f.0 == i).map_or(0.0, |f| 1.0 - out(part(f.1, 0.0, FLASH)));
        let glow = if !assigning { 0.0 } else if calm { 0.5 } else { 0.5 - 0.5 * (self.opened.elapsed().as_secs_f32() / 1.2 * std::f32::consts::TAU).cos() };
        let shade = |color: Hsla, dy: f32, blur: f32| BoxShadow { color, offset: point(px(0.0), px(dy)), blur_radius: px(blur), spread_radius: px(0.0), inset: false };
        let shadows = if assigning {
            vec![shade(ca("accent-soft", mix(0.35, 0.8, glow)), 0.0, mix(14.0, 32.0, glow)), shade(black().opacity(0.55), 12.0, 30.0)]
        } else {
            vec![shade(black().opacity(0.55), 12.0, 30.0), shade(ca("accent", if hot { 0.45 } else { 0.16 }), 0.0, if hot { 26.0 } else { 16.0 })]
        };
        let mut tile = div()
            .id(("tile", i))
            .role(Role::Button)
            .tab_index(0)
            .relative()
            .left(px(dx * reach))
            .top(px(dy * reach))
            .shadow(shadows)
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                for at in [this.hot, Some(i)].into_iter().flatten() {
                    let (from, since) = this.pops[at];
                    let now = mix(from, if this.hot == Some(at) { 6.0 } else { 0.0 }, part(since, 0.0, HOT));
                    this.pops[at] = (now, Instant::now());
                }
                this.hot = if *over { Some(i) } else { this.hot.filter(|h| *h != i) };
                this.moved = Instant::now();
                cx.notify();
            }))
            .w(px(TILE_W))
            .h(px(TILE_H))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(3.0))
            .px(px(12.0))
            .rounded(px(12.0))
            .border_1()
            .cursor_pointer()
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .opacity(come.min(1.0) * (1.0 - gone) * if dim { 0.55 } else { 1.0 })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| this.tile_click(i, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.tile_menu(i, ev.position, window, cx);
            }))
            .child(div().absolute().top(px(6.0)).left(px(9.0)).text_size(px(8.5)).text_color(c("dim")).child((i + 1).to_string()));
        tile = match &slot {
            Some(s) => {
                let seen = |d: Div| d.opacity(if s.missing { 0.4 } else { 1.0 });
                tile.border_color(ca("accent", 0.55).blend(c("hi").opacity(flash)))
                    .bg(ca("panel", 0.94).blend(ca("accent", 0.85 * flash)))
                    .hover(|d| d.border_color(c("accent-soft")).bg(ca("accent", 0.3)))
                    .aria_label(s.display.clone())
                    .tooltip(orbiterm_ui::tip(format!("{}{}", s.display, if s.missing { t("picker.tile.missing") } else { String::new() })))
                    .child(
                        seen(div())
                            .relative()
                            .size(px(30.0))
                            .child(icon(crate::icons::FOLDER_FILL, 0.0, ca("accent", 0.18)).size(px(30.0)))
                            .child(div().absolute().inset_0().child(icon(crate::icons::FOLDER_LINE, 0.0, c(if hot { "hi" } else { "accent" })).size(px(30.0))))
                            .child(div().absolute().inset_0().flex().items_center().justify_center().pt(px(5.0)).text_size(px(6.5)).font_weight(FontWeight::BOLD).text_color(c("accent-soft")).child(">_")),
                    )
                    .child(seen(one_line(s.name.clone())).max_w_full().text_color(c("txt")))
                    .child(seen(one_line(parent(&s.display))).max_w_full().text_size(px(9.0)).font_weight(FontWeight::NORMAL).text_color(c("dim")))
            }
            None => tile
                .when(!assigning && !hot, |d| d.border_dashed())
                .border_color(if assigning { c("accent-soft") } else { ca("accent", 0.45) })
                .bg(if assigning { ca("accent", 0.18) } else { ca("panel", 0.84) })
                .hover(|d| d.bg(ca("accent", 0.16)))
                .aria_label(tp("picker.tile.tip", &[("n", &(i + 1).to_string())]))
                .tooltip(orbiterm_ui::tip(tp("picker.tile.tip", &[("n", &(i + 1).to_string())])))
                .child(icon(crate::icons::PLUS_RING, 0.0, c("accent")).size(px(26.0)))
                .child(div().text_color(if assigning || hot { c("hi") } else { c("dim") }).child(t(if assigning { "picker.tile.pick" } else { "picker.tile.add" }))),
        };
        tile
    }

    pub(super) fn window_panel(&mut self, w: f32, h: f32, calm: bool, cx: &mut Context<Self>) -> Div {
        let assign = self.assign;
        let label = if let Some(i) = assign { tp("picker.assign.for", &[("n", &(i + 1).to_string())]) } else { self.for_label.clone() };
        let turned = |seconds: f32| if calm { 0.0 } else { (self.opened.elapsed().as_secs_f32() / seconds).fract() };
        let light = |color: u32| div().size(px(12.0)).rounded_full().bg(rgb(color));
        let title_bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(9.0))
            .h(px(34.0))
            .px(px(14.0))
            .relative()
            .bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.14), 0.0), linear_color_stop(ca("accent", 0.0), 1.0)))
            .child(orbiterm_ui::chrome::title_grid())
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .mr(px(4.0))
                    .child(light(0xff5f57).id("pk-close").cursor_pointer().aria_label(t("common.cancel")).tooltip(orbiterm_ui::tip(t("common.cancel"))).on_click(cx.listener(|this, _, window, cx| this.cancel(true, window, cx))))
                    .child(light(0xffbd2e))
                    .child(light(0x28c840)),
            )
            .child(hexagon(turned(6.0)))
            .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(spaced(&self.title, 0.14, em(1.0))))
            .child(div().text_color(c("accent-soft")).child(label));

        let flat = |id: &'static str, text: &'static str, on: bool, label: String| {
            let b = div().id(id).flex().items_center().justify_center().w(px(26.0)).h(px(24.0)).border_1().border_color(ca("accent", 0.35)).aria_label(label).child(text);
            if on { b.cursor_pointer().hover(|d| d.border_color(c("accent")).text_color(c("hi"))) } else { b.opacity(0.3) }
        };
        let cmd = if cfg!(windows) { "Ctrl+↑" } else { "⌘↑" };
        let parent = self.list.as_ref().is_some_and(|l| l.parent.is_some());
        let turn = turned(5.0);
        let crumbs = self.crumbs(&tild(&self.cwd), &paths::home().to_string_lossy(), cx);
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .h(px(36.0))
            .px(px(12.0))
            .border_y_1()
            .border_color(ca("accent", 0.25))
            .bg(black().opacity(0.25))
            .child(flat("pk-back", "‹", !self.back.is_empty(), t("common.back")).when(!self.back.is_empty(), |d| d.on_click(cx.listener(|this, _, window, cx| {
                if let Some(p) = this.back.pop() {
                    this.go(p, Some("back"), window, cx);
                }
            }))))
            .child(flat("pk-fwd", "›", !self.fwd.is_empty(), t("picker.forward")).when(!self.fwd.is_empty(), |d| d.on_click(cx.listener(|this, _, window, cx| {
                if let Some(p) = this.fwd.pop() {
                    this.go(p, Some("fwd"), window, cx);
                }
            }))))
            .child(flat("pk-up", "↑", parent, tp("picker.up.title", &[("key", cmd)])).when(parent, |d| d.on_click(cx.listener(|this, _, window, cx| this.up(window, cx)))))
            .child(div().flex().flex_1().min_w_0().items_center().overflow_hidden().whitespace_nowrap().children(crumbs))
            .child(div().w(px(170.0)).h(px(24.0)).px(px(8.0)).flex().items_center().border_1().border_color(ca("accent", 0.3)).bg(black().opacity(0.35)).text_color(c("hi")).child(div().flex_1().child(Input::new(&self.filter))))
            .child(
                div()
                    .id("pk-hidden")
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .cursor_pointer()
                    .text_color(c("dim"))
                    .aria_label(t("picker.hidden"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_hidden = !this.show_hidden;
                        this.sel = None;
                        this.refilter();
                        cx.notify();
                    }))
                    .child(div().size(px(12.0)).border_1().border_color(c("accent")).when(self.show_hidden, |d| d.bg(c("accent"))))
                    .child(t("picker.hidden")),
            );

        let side = self.side(cx);
        let list = self.list_el(cx);
        let main = div().flex().flex_1().min_h_0().child(side).child(div().flex_1().min_w_0().child(list));
        let foot = self.foot(cx);
        let (sx, sy, white, seen) = match self.closing {
            _ if calm => (1.0, 1.0, 0.0, 1.0),
            Some(at) => crt(part(at, 0.0, OFF), true),
            None => crt(part(self.opened, 0.0, ON), false),
        };
        let panel = div()
            .id("pk")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .overflow_hidden()
            .rounded(px(12.0))
            .bg(c("panel"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(title_bar)
            .child(bar)
            .child(main)
            .child(foot);
        // The picture keeps its size; what is seen of it opens from the middle.
        let (cut_x, cut_y) = (w * (1.0 - sx) / 2.0, h * (1.0 - sy) / 2.0);
        let shade = |color: Hsla, dy: f32, blur: f32| BoxShadow { color, offset: point(px(0.0), px(dy)), blur_radius: px(blur), spread_radius: px(0.0), inset: false };
        let shadows = vec![shade(black().opacity(0.6), 30.0, 90.0), shade(if white > 0.0 { ca("accent-soft", mix(0.3, 0.85, white)) } else { ca("accent", 0.3) }, 0.0, 40.0)];
        div().relative().flex_none().w(px(w)).h(px(h)).opacity(seen).child(
            div()
                .absolute()
                .left(px(cut_x))
                .top(px(cut_y))
                .w(px(w * sx))
                .h(px(h * sy))
                .rounded(px(12.0))
                .shadow(shadows)
                .child(
                    div()
                        .size_full()
                        .relative()
                        .overflow_hidden()
                        .child(div().absolute().left(px(-cut_x)).top(px(-cut_y)).w(px(w)).h(px(h)).child(panel).child(orbiterm_ui::edge::edge(turn)))
                        .when(white > 0.0, |d| d.child(div().absolute().inset_0().bg(gpui::white().opacity(white)))),
                )
                .backdrop(DIALOG.0, DIALOG.1, px(12.0)),
        )
    }

    pub(super) fn crumbs(&self, shown: &str, home: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let win = cfg!(windows);
        let parts: Vec<&str> = if win { shown.split(['/', '\\']).filter(|p| !p.is_empty()).collect() } else { shown.split('/').enumerate().filter(|(i, p)| !p.is_empty() || *i == 0).map(|(_, p)| p).collect() };
        let mut acc = String::new();
        let last = parts.len().saturating_sub(1);
        for (i, part) in parts.iter().enumerate() {
            if i == 0 && *part == "~" {
                acc = home.to_owned();
            } else if win {
                acc = if i > 0 { format!("{}{}{part}", acc.trim_end_matches('\\'), '\\') } else { format!("{part}\\") };
            } else {
                acc = format!("{}/{part}", if acc == "/" { "" } else { &acc });
            }
            if i > 0 {
                out.push(div().text_color(c("dim2")).child("›").into_any_element());
            }
            let target = if i == 0 && part.is_empty() { "/".to_owned() } else { acc.clone() };
            out.push(
                div()
                    .id(("crumb", i))
                    .px(px(5.0))
                    .py(px(2.0))
                    .cursor_pointer()
                    .text_color(if i == last { c("accent") } else { c("dim") })
                    .when(i == last, |d| d.font_weight(FontWeight::BOLD))
                    .hover(|d| d.text_color(c("hi")).bg(ca("accent", 0.12)))
                    .on_click(cx.listener(move |this, _, window, cx| this.go(target.clone(), None, window, cx)))
                    .child(if part.is_empty() { "/".to_owned() } else { (*part).to_owned() })
                    .into_any_element(),
            );
        }
        out
    }

    pub(super) fn side(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let head = |text: String, first: bool| div().mx(px(8.0)).mt(px(if first { 2.0 } else { 10.0 })).mb(px(4.0)).text_color(c("accent")).text_size(cpx(9.84)).font_weight(FontWeight::BOLD).child(spaced(&text, 0.18, em(0.82)));
        let row = |id: (&'static str, usize), p: &Place, glyph: &str, sub: Option<String>, cx: &mut Context<Self>| {
            let path = p.path.clone();
            let on = p.path == self.cwd;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .overflow_hidden()
                .text_color(if on { c("hi") } else { c("txt") })
                .when(on, |d| d.bg(ca("accent", 0.2)))
                .hover(|d| d.bg(ca("accent", 0.1)))
                .tooltip(orbiterm_ui::tip(tild(&p.path)))
                .aria_label(p.name.clone())
                .on_click(cx.listener(move |this, _, window, cx| this.go(path.clone(), None, window, cx)))
                .child(div().flex_none().w(px(14.0)).text_center().text_color(c("accent")).child(glyph.to_owned()))
                .child(div().flex_1().min_w_0().child(one_line(p.name.clone())).when_some(sub, |d, s| d.child(one_line(s).text_size(cpx(10.2)).text_color(c("dim")))))
        };
        let mut col = div().id("pk-side").flex().flex_col().w(px(200.0)).flex_none().overflow_y_scroll().px(px(6.0)).py(px(10.0)).border_r_1().border_color(ca("accent", 0.2)).bg(black().opacity(0.12)).child(head(t("picker.favorites"), true));
        match &self.places {
            Some(pl) => {
                for (i, f) in pl.favorites.iter().enumerate() {
                    col = col.child(row(("fav", i), f, glyph(f.icon), None, cx));
                }
                if !pl.recents.is_empty() {
                    col = col.child(head(t("picker.recent"), false));
                    for (i, r) in pl.recents.iter().enumerate() {
                        col = col.child(row(("rec", i), r, "✻", Some(format!("{} · {}", parent(&tild(&r.path)), since(r.at))), cx));
                    }
                }
            }
            None => col = col.child(skeleton()).child(skeleton()),
        }
        col
    }

    pub(super) fn list_el(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.loading && self.list.is_none() {
            return div().p(px(8.0)).child(skeleton()).child(skeleton()).child(skeleton()).into_any_element();
        }
        if let Some(e) = self.list.as_ref().and_then(|l| l.error.clone()) {
            return div().p(px(30.0)).text_center().text_color(c("red")).child(format!("⚠ {e}: {}", tild(&self.cwd))).into_any_element();
        }
        if self.visible.is_empty() {
            let text = if self.query.is_empty() { t("picker.empty.none") } else { tp("picker.empty.filter", &[("q", &self.query)]) };
            return div().p(px(30.0)).text_center().text_color(c("dim")).child(text).into_any_element();
        }
        uniform_list("pk-rows", self.visible.len(), cx.processor(|this, range: std::ops::Range<usize>, _, cx| range.map(|v| this.row(v, cx)).collect::<Vec<_>>()))
            .track_scroll(&self.scroll)
            .size_full()
            .px(px(8.0))
            .py(px(6.0))
            .opacity(if self.loading { 0.5 } else { 1.0 })
            .into_any_element()
    }

    pub(super) fn row(&self, v: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(e) = self.entry(v) else { return div().into_any_element() };
        let on = self.sel == Some(v);
        let badge = |text: String, color: Hsla| div().px(px(5.0)).border_1().border_color(color.opacity(0.5)).text_color(color).text_size(cpx(9.84)).whitespace_nowrap().child(text);
        let path = e.path.clone();
        let come = if cx.reduce_motion() { 1.0 } else { out(part(self.listed, v.min(18) as f32 * 14.0, 250.0)) };
        div()
            .id(("pk-row", v))
            .role(Role::ListItem)
            .aria_label(e.name.clone())
            .relative()
            .w_full()
            .top(px(5.0 * (1.0 - come)))
            .flex()
            .items_center()
            .gap(px(8.0))
            .h(px(30.0))
            .px(px(8.0))
            .rounded(px(4.0))
            .opacity(come * if e.hidden { 0.55 } else { 1.0 })
            .when(on, |d| d.bg(ca("accent", 0.22)).shadow(vec![BoxShadow { color: c("accent"), offset: point(px(3.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: true }]))
            .hover(|d| d.bg(ca("accent", 0.08)))
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                if ev.click_count() >= 2 {
                    this.go(path.clone(), None, window, cx);
                } else {
                    this.select(v, window, cx);
                }
            }))
            .child(div().relative().w(px(26.0)).h(px(22.0)).flex_none().child(icon(crate::icons::FOLDER_FILL, 0.0, ca("accent", 0.2)).size(px(22.0))).child(div().absolute().inset_0().child(icon(crate::icons::FOLDER_LINE, 0.0, if on { c("accent-pale") } else { c("accent") }).size(px(22.0)))))
            .child(one_line(e.name.clone()).flex_1().text_color(c("hi")))
            .child(
                div()
                    .flex()
                    .gap(px(5.0))
                    .when(e.worktree, |d| d.child(badge(t("picker.badge.worktree"), c("amber"))))
                    .when(e.git && !e.worktree, |d| d.child(badge(t("picker.badge.git"), c("green"))))
                    .when(e.claude, |d| d.child(badge(t("picker.badge.claude"), c("accent-soft")))),
            )
            .child(div().w(px(70.0)).flex_none().text_right().text_color(c("dim")).child(if e.modified > 0.0 { since(e.modified) } else { String::new() }))
            .into_any_element()
    }

    pub(super) fn foot(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let target = self.target();
        let assign = self.assign;
        let label = if let Some(i) = assign { tp("picker.foot.assign", &[("n", &(i + 1).to_string())]) } else if self.worktree { t("picker.foot.worktree") } else { t("picker.foot.terminal") };
        let git = if assign.is_some() { None } else { self.git.get(&target) };
        let working = git.filter(|g| g.repo && !g.ais.is_empty()).map(|g| {
            let who = match g.ais.len() {
                1 => g.ais[0].clone(),
                2 => tp("picker.who.two", &[("a", &g.ais[0]), ("b", &g.ais[1])]),
                n => tp("picker.who.many", &[("count", &n.to_string())]),
            };
            tp(if g.ais.len() > 1 { "picker.working.many" } else { "picker.working.one" }, &[("who", &who)])
        });
        let repo = git.is_some_and(|g| g.repo);
        let wt_main = self.worktree && self.wt_ok;
        let account = self.account.as_ref().filter(|_| assign.is_none() && ClaudeAccounts::multiple()).and_then(|id| ClaudeAccounts::account(Some(id)));
        let key = if cfg!(windows) { "Alt+↩" } else { "⌥↩" };

        let mut sel = div().flex().flex_1().min_w_0().gap(cpx(5.4)).overflow_hidden().whitespace_nowrap().text_color(c("accent-soft")).child(div().flex_none().text_color(c("dim")).child(label)).child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis_start().child(tild(&target)));
        if let Some(g) = git {
            sel = sel.child(if g.repo { div().flex_none().text_color(c("txt3")).child(format!("⎇ {}", g.branch)) } else { div().flex_none().text_color(c("dim")).child(t("picker.nogit")) });
        }
        if let Some(w) = working {
            sel = sel.child(div().flex_none().flex().items_center().gap(cpx(4.8)).text_color(c("txt2")).child("·").child(div().size(px(6.0)).rounded_full().bg(c("accent"))).child(w));
        }
        let chip = account.map(|a| {
            let hue: Vec<f32> = a.hue.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            let color = if let [r, g, b] = hue[..] { Rgba { r: r / 255.0, g: g / 255.0, b: b / 255.0, a: 1.0 }.into() } else { c("accent") };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .text_color(c("dim"))
                .child("claude")
                .child(
                    div()
                        .id("pk-acct")
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(6.0))
                        .h(px(22.0))
                        .rounded_full()
                        .border_1()
                        .border_color(color.opacity(0.6))
                        .cursor_pointer()
                        .text_color(c("hi"))
                        .aria_label(tp("picker.account.label", &[("name", &a.label)]))
                        .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| this.account_menu(ev.position(), window, cx)))
                        .child(div().flex().items_center().justify_center().size(px(16.0)).rounded_full().bg(color).text_color(c("ink")).text_size(px(10.0)).font_weight(FontWeight::BOLD).child(a.initial.clone()))
                        .child(a.label.clone())
                        .child(div().text_size(px(9.0)).child("▾")),
                )
        });
        let cancel_label = if assign.is_some() { t("common.back") } else { t("common.cancel") };
        let use_label = assign.map_or_else(|| t("picker.use"), |i| tp("picker.assign.save", &[("n", &(i + 1).to_string())]));
        let wt = button("pk-wt", t("picker.worktree.btn"), if wt_main { Look::Main } else { Look::Plain }).flex_row_reverse().h(px(24.0)).tooltip(orbiterm_ui::tip(if repo { tp("picker.worktree.title", &[("key", key)]) } else { t("picker.worktree.only") })).child(icon(crate::icons::BRANCH_SMALL, 0.0, if wt_main { c("ink") } else { c("accent-soft") }).size(px(13.0)));
        let wt = if repo { wt.on_click(cx.listener(|this, _, window, cx| this.open_worktree(None, window, cx))) } else { off(wt) };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(44.0))
            .px(px(14.0))
            .border_t_1()
            .border_color(ca("accent", 0.3))
            .bg(black().opacity(0.3))
            .child(sel)
            .children(chip)
            .child(button("pk-cancel", cancel_label, Look::Plain).h(px(24.0)).on_click(cx.listener(|this, _, window, cx| this.cancel(false, window, cx))))
            .when(self.wt_ok && assign.is_none(), |d| d.child(wt))
            .child(button("pk-use", use_label, if wt_main { Look::Plain } else { Look::Main }).h(px(24.0)).on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))))
    }
}

/// The mark in the title bar, turning.
fn hexagon(turn: f32) -> impl IntoElement {
    let color = c("accent");
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let mut line = PathBuilder::stroke(px(1.2));
            for i in 0..6 {
                let a = (turn + i as f32 / 6.0) * std::f32::consts::TAU;
                let p = b.center() + point(px(5.2 * a.cos()), px(5.2 * a.sin()));
                if i == 0 { line.move_to(p) } else { line.line_to(p) }
            }
            line.close();
            if let Ok(p) = line.build() {
                window.paint_path(p, color);
            }
        },
    )
    .flex_none()
    .size(px(12.0))
}

fn skeleton() -> impl IntoElement {
    div().h(px(30.0)).my(px(2.0)).rounded(px(4.0)).bg(ca("accent", 0.09))
}
