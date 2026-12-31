//! The 14 saved places round the picker: 4 above it, 3 right, 4 below, 3 left. A click opens a terminal there, an empty one is
//! filled with the picker's own choice, a right-click has their menu.

use super::*;
use orbiterm_ui::line::tall;
use orbiterm_ui::mix as blend;

pub(super) const TILE_W: f32 = 150.0;
pub(super) const TILE_H: f32 = 96.0;

#[derive(Clone, Copy)]
pub(super) enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    /// Away from the window: up for the places above it.
    fn out(self) -> (f32, f32) {
        match self {
            Side::Top => (0.0, -1.0),
            Side::Right => (1.0, 0.0),
            Side::Bottom => (0.0, 1.0),
            Side::Left => (-1.0, 0.0),
        }
    }
}

/// A place's number: at its corner, in the two themes with a hand of their own standing in its top line.
fn number(i: usize) -> Div {
    let number = div().absolute().font_weight(FontWeight::BOLD).child((i + 1).to_string());
    if hand::own() {
        return number.top(px(-8.0)).left(px(8.0)).px(px(5.0)).bg(c("bg")).text_color(c("amber")).text_size(px(11.0)).line_height(px(14.0));
    }
    number.top(px(6.0)).left(px(9.0)).text_size(px(8.5)).line_height(tall(&mono(), px(8.5))).text_color(c("dim"))
}

/// A place's frame on the plain ground, for those two.
fn on_ground(tile: Stateful<Div>, assigning: bool, lit: bool) -> Stateful<Div> {
    tile.border_color(if lit { hand::on() } else { orbiterm_ui::line() }).bg(if assigning { hand::pick(0.18) } else { c("bg") })
}

impl Picker {
    /// The picker's window with the places round it. A press between two of them does nothing, one beside them all leaves.
    pub(super) fn with_places(&self, window_el: Div, (w, h): (f32, f32), calm: bool, cx: &mut Context<Self>) -> Div {
        let row = |from: usize, n: usize, side: Side, cx: &mut Context<Self>| {
            let d = div().flex().gap(px(18.0)).items_center().justify_center().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            let d = d.children((from..from + n).map(|i| self.tile(i, side, calm, cx)));
            match side {
                Side::Top | Side::Bottom => d.min_w(px(w)).h(px(TILE_H)),
                Side::Left | Side::Right => d.flex_none().flex_col().w(px(TILE_W)).min_h(px(h)),
            }
        };
        let middle = div().flex().items_center().gap(px(26.0)).child(row(11, 3, Side::Left, cx)).child(window_el).child(row(4, 3, Side::Right, cx));
        div().flex().flex_col().items_center().gap(px(22.0)).child(row(0, 4, Side::Top, cx)).child(middle).child(row(7, 4, Side::Bottom, cx))
    }

    /// How far the place's glow is while it is being filled (`sc-tile-glow`), 0 to 1.
    fn glow(&self, calm: bool) -> f32 {
        if calm { 0.0 } else { 0.5 - 0.5 * (self.opened.elapsed().as_secs_f32() / 1.2 * std::f32::consts::TAU).cos() }
    }

    fn tile(&self, i: usize, side: Side, calm: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
        let warm = if calm { if hot { 1.0 } else { 0.0 } } else { (pop / 6.0).clamp(0.0, 1.0) };
        let shadows = if assigning {
            let glow = self.glow(calm);
            vec![shade(blend(ca("accent", 0.35), ca("accent-soft", 0.8), glow), 0.0, mix(14.0, 32.0, glow)), shade(black().opacity(0.55), 12.0, 30.0)]
        } else {
            vec![shade(black().opacity(mix(0.55, 0.6, warm)), mix(12.0, 14.0, warm), mix(30.0, 34.0, warm)), shade(ca("accent", mix(0.16, 0.45, warm)), 0.0, mix(16.0, 26.0, warm))]
        };
        let tile = div()
            .id(("tile", i))
            .role(Role::Button)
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
            .cursor(shape::pointer())
            .text_size(px(11.0))
            .line_height(tall(&mono(), px(11.0)))
            .font_weight(FontWeight::SEMIBOLD)
            .opacity(come.min(1.0) * (1.0 - gone) * if dim { 0.55 } else { 1.0 })
            // (Not while the place itself flies: that moves its opacity every frame.)
            .when(come >= 1.0 && gone == 0.0, |d| d.transition(orbiterm_ui::motion::ms(if slot.is_some() { 200 } else { 180 }).only(if slot.is_some() { &[Fading::Opacity] } else { &[Fading::Opacity, Fading::Border, Fading::Background] })))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| this.tile_click(i, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.tile_menu(i, ev.position, window, cx);
            }))
            .child(number(i));
        match &slot {
            Some(s) => self.filled(tile, i, s, assigning, warm, cx),
            None => self.empty(tile, i, assigning, hot, calm),
        }
    }

    fn filled(&self, tile: Stateful<Div>, i: usize, s: &Shown, assigning: bool, warm: f32, cx: &App) -> Stateful<Div> {
        let fonts = cx.text_system();
        let family = fonts.resolve_font(&font(mono()));
        // What fits stands in the middle; a cut text begins at its box's left.
        let words = |text: String, size: f32| {
            let wide: f32 = text.chars().filter_map(|ch| fonts.advance(family, px(size), ch).ok()).map(|a| f32::from(a.width)).sum();
            one_line(text).map(|d| if wide > TILE_W - 26.0 { d.w_full() } else { d.max_w_full() })
        };
        let flash = self.flash.filter(|f| f.0 == i).map_or(0.0, |f| 1.0 - out(part(f.1, 0.0, FLASH)));
        let seen = |d: Div| d.opacity(if s.missing { hand::either(0.4, 0.6) } else { 1.0 });
        let ground = linear_gradient(
            160.0,
            linear_color_stop(blend(ca("glass-top", 0.92), ca("accent", 0.3), warm), 0.0),
            linear_color_stop(blend(ca("surface", 0.94), ca("glass-top", 0.94), warm), 1.0),
        );
        // A thin light along its upper edge.
        let light = BoxShadow { color: white().opacity(mix(0.08, 0.12, warm)), offset: point(px(0.0), px(1.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: true };
        let folder = div()
            .relative()
            .size(px(30.0))
            .child(icon(crate::icons::FOLDER_FILL, 0.0, ca("accent", 0.18)).size(px(30.0)))
            .child(div().absolute().inset_0().child(icon(crate::icons::FOLDER_LINE, 0.0, blend(c("accent"), c("hi"), warm)).size(px(30.0))))
            .child(div().absolute().inset_0().flex().items_center().justify_center().pt(px(6.0)).text_size(px(6.5)).line_height(px(8.0)).font_weight(FontWeight::BOLD).text_color(c("accent-soft")).child(">_"));
        let lit = assigning || (hand::own() && warm > 0.5);
        let folder = if hand::own() { div().child(icon(crate::icons::FOLDER_LINE, 0.0, if lit { hand::on() } else { c("sky") }).size(px(24.0))) } else { folder };
        tile.map(|d| {
            if hand::own() {
                return on_ground(d, assigning, lit);
            }
            if assigning {
                return d.border_color(c("accent-soft")).bg(hand::pick(0.18));
            }
            let edge = blend(ca("accent", 0.55), c("accent-soft"), warm).blend(c("hi").opacity(flash));
            let over = div().absolute().inset_0().rounded(px(11.0)).shadow(vec![light]).when(flash > 0.0, |d| d.bg(ca("accent", 0.85 * flash)));
            d.border_color(edge).bg(ground).child(over)
        })
        .aria_label(s.display.clone())
        .tooltip(orbiterm_ui::tip(format!("{}{}", s.display, if s.missing { t("picker.tile.missing") } else { String::new() })))
        .child(seen(folder))
        .child(seen(words(s.name.clone(), 11.0)).when(hand::own() && s.missing, |d| d.line_through()).text_color(match () {
            _ if hand::own() && lit => hand::on(),
            _ if assigning => c("hi"),
            _ => c("txt"),
        }))
        .child(seen(words(parent(&s.display), 9.0)).text_size(px(9.0)).line_height(tall(&mono(), px(9.0))).font_weight(FontWeight::NORMAL).text_color(c("dim")))
    }

    fn empty(&self, tile: Stateful<Div>, i: usize, assigning: bool, hot: bool, calm: bool) -> Stateful<Div> {
        let live = assigning || hot;
        let turn = if calm || !live { 0.0 } else { self.turned(2.4) };
        let ring = icon(crate::icons::PLUS_RING, 0.0, if live { c("accent-soft") } else { ca("accent", 0.6) }).size(px(26.0));
        let part = |svg: Svg| div().absolute().inset_0().child(svg);
        let plus = div()
            .relative()
            .size(px(26.0))
            .child(part(icon(crate::icons::PLUS_FILL, 0.0, ca("accent", 0.08)).size(px(26.0))))
            .child(part(ring.with_transformation(Transformation::rotate(percentage(turn)))))
            .child(part(icon(crate::icons::PLUS, 0.0, c("accent")).size(px(26.0))));
        let tip = tp("picker.tile.tip", &[("n", &(i + 1).to_string())]);
        if hand::own() {
            let plus = icon(crate::icons::PLUS, 0.0, if live { hand::on() } else { c("accent") }).size(px(16.0));
            let said = div().text_color(if live { hand::on() } else { c("dim") }).child(t(if assigning { "picker.tile.pick" } else { "picker.tile.add" }));
            return on_ground(tile, assigning, live).when(!assigning, |d| d.border_dashed()).aria_label(tip.clone()).tooltip(orbiterm_ui::tip(tip)).child(plus).child(said);
        }
        tile.when(!live, |d| d.border_dashed())
            .border_color(if assigning { c("accent-soft") } else { ca("accent", 0.45) })
            .bg(if assigning {
                ca("accent", 0.18)
            } else if hot {
                ca("accent", 0.16)
            } else {
                ca("panel", 0.84)
            })
            .when(hot, |d| d.border_color(c("accent-soft")))
            .aria_label(tip.clone())
            .tooltip(orbiterm_ui::tip(tip))
            .child(plus)
            .child(div().text_color(if live { c("hi") } else { c("dim") }).child(t(if assigning { "picker.tile.pick" } else { "picker.tile.add" })))
    }

    fn tile_click(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.slots.get(i).cloned().flatten() {
            Some(s) => self.pick_dir(s.dir, false, window, cx),
            None if self.assign == Some(i) => self.end_assign(cx),
            None => self.start_assign(i, None, window, cx),
        }
    }

    /// Filling place `i`: the picker's own choice goes into it.
    fn start_assign(&mut self, i: usize, dir: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.assign = Some(i);
        match dir {
            Some(d) => self.go(d, None, window, cx),
            None => cx.notify(),
        }
    }

    pub(super) fn end_assign(&mut self, cx: &mut Context<Self>) {
        self.assign = None;
        cx.notify();
    }

    fn save_slot(&mut self, i: usize, slot: Option<Slot>, window: &mut Window, cx: &mut Context<Self>) {
        let name = slot.as_ref().map(|s| s.name.clone());
        cx.spawn_in(window, async move |this, cx| {
            let done = cx.background_spawn(async move { slots::save(Set::Around, i, slot) }).await;
            let _ = this.update(cx, |p, cx| match done {
                Ok(list) => {
                    p.slots = list;
                    if let Some(name) = name {
                        p.assign = None;
                        p.flash = Some((i, Instant::now()));
                        layer::toast(tp("picker.saved", &[("n", &(i + 1).to_string()), ("name", &name)]), cx);
                    }
                    cx.notify();
                }
                Err(e) => {
                    tracing::warn!("picker-shortcuts.json: {e:#}");
                    layer::toast_error(tp("picker.saveFailed", &[("error", &t("common.error.generic"))]), cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn save_assign(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.assign {
            let dir = self.target();
            self.save_slot(i, Some(Slot::new(&dir)), window, cx);
        }
    }

    fn tile_menu(&mut self, i: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.slots.get(i).cloned().flatten() else { return };
        let this = cx.weak_entity();
        let go = |f: fn(&mut Picker, usize, &mut Window, &mut Context<Picker>)| {
            let this = this.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |p, cx| f(p, i, window, cx));
            }
        };
        let mut items = vec![Item::off(s.display.clone().into()), Item::new(t("picker.menu.terminal"), go(|p, i, window, cx| p.tile_click(i, window, cx)))];
        if s.git && !s.missing && self.wt_ok {
            items.push(Item::new(t("picker.menu.worktree"), go(|p, i, window, cx| {
                let dir = p.slots[i].as_ref().map(|s| s.dir.clone());
                p.open_worktree(dir, window, cx);
            })));
        }
        items.push(Item::new(t("picker.menu.change"), go(|p, i, window, cx| {
            let dir = p.slots[i].as_ref().map(|s| s.dir.clone());
            p.start_assign(i, dir, window, cx);
        })));
        items.push(Item::danger(tp("picker.menu.remove", &[("n", &(i + 1).to_string())]), go(|p, i, window, cx| p.save_slot(i, None, window, cx))));
        let room = window.viewport_size();
        let at = point(at.x.min(room.width - px(230.0)), at.y.min(room.height - px(130.0)));
        self.open_menu(items, at, |menu| menu.place_look(210.0), window, cx);
    }
}
