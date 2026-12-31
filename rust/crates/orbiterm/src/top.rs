//! The bar at the top: the clock, the day's counters, every AI's limits, what goes by, and the buttons.

use crate::home::layout::{Area, Layout};
use crate::hub::{Hub, HubEvent};
use crate::ui::{self, c, ca, em, fmt, icons, layer};
use crate::ui::scope::cpx;
use crate::{me, sync};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_ui::fade::{Edge, Faded, faded};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::shape::Hand;
use orbiterm_ui::online::Online;
use orbiterm_ui::sound;
use orbiterm_ui_community::feedback::restrictions::{self, Tone};
use orbiterm_ui_community::welcome::tips;
use orbiterm_ui_community::welcome::update::{OpenUpdate, UpdateButton};
use orbiterm_ui_messages::store::Messages;
use orbiterm_ui_profile::account::{AccountMenu, MenuEvent, MenuOptions, account_menu, err_text};
use orbiterm_ui_profile::level::{Clicked, LevelChip};
use orbiterm_ui_profile::orb::OrbChip;
use orbiterm_ui_settings::AccountsPopover;
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

mod limits;
mod passing;

/// How a top button looks: the main one, the sound switch while on, the usual, the sound switch while off (dimmer), and one whose
/// menu is open.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Primary,
    Lit,
    Plain,
    Dim,
    Open,
}

/// Room for the window's own buttons at the left.
const LIGHTS: f32 = 78.0;

/// What the counters row measured last: its own width and its cells', and whether the fade is shown.
#[derive(Default)]
struct Clip {
    row: Cell<f32>,
    inner: Cell<f32>,
    cut: Cell<bool>,
}

pub struct TopBar {
    hub: Entity<Hub>,
    layout: Entity<Layout>,
    me: Entity<LevelChip>,
    orb: Entity<OrbChip>,
    update: Entity<UpdateButton>,
    /// The panels' menu is open: what closes it on Escape.
    panels: Option<Subscription>,
    /// Where its button is.
    panels_button: ui::menu::ButtonPlace,
    accounts: Option<(Entity<AccountsPopover>, Subscription)>,
    /// Where Claude's limits are.
    columns: ui::menu::ButtonPlace,
    /// The account menu, under your chip.
    menu: Option<(Entity<AccountMenu>, [Subscription; 2])>,
    /// How often a theme was kept in this run.
    kept: usize,
    clip: Rc<Clip>,
    passing: passing::Passing,
    _subs: Vec<Subscription>,
}

impl TopBar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (hub, layout) = (Hub::global(cx), Layout::global(cx));
        let update = cx.new(UpdateButton::new);
        let mut subs = vec![
            cx.subscribe(&hub, |_, _, _: &HubEvent, cx| cx.notify()),
            cx.observe(&layout, |_, _, cx| cx.notify()),
            cx.subscribe_in(&update, window, |_, _, _: &OpenUpdate, window, cx| orbiterm_ui_settings::open_update(window, cx)),
        ];
        if let Some(online) = Online::global(cx) {
            subs.push(cx.observe(&online, |_, _, cx| cx.notify()));
        }
        // The chip follows your friends' store: it has to be there first.
        Messages::init(cx);
        let chip = cx.new(LevelChip::new);
        subs.push(cx.subscribe_in(&chip, window, |this, _, clicked: &Clicked, window, cx| this.account_menu(clicked.at, window, cx)));
        let limits = restrictions::model(cx);
        subs.push(cx.subscribe(&limits, |_, _, _: &restrictions::Changed, cx| cx.notify()));
        cx.spawn_in(window, async move |this, cx| {
            loop {
                // On the second, so the clock never skips one.
                cx.background_executor().timer(Duration::from_millis(1000 - (now_ms() as u64) % 1000)).await;
                let gone = this.update_in(cx, |_: &mut Self, window, cx| {
                    // Behind another window it is still seen, and goes on.
                    if !window.is_covered() {
                        cx.notify();
                    }
                });
                if gone.is_err() {
                    break;
                }
            }
        })
        .detach();
        let bus = orbiterm_ui_settings::bus(cx);
        subs.push(cx.subscribe(&bus, |this, _, what: &orbiterm_ui_settings::Changed, cx| {
            if matches!(what, orbiterm_ui_settings::Changed::Theme) {
                this.kept += 1;
                cx.notify();
            }
        }));
        TopBar { hub, layout, me: chip, orb: cx.new(OrbChip::new), update, panels: None, panels_button: Default::default(), accounts: None, columns: Default::default(), menu: None, kept: 0, clip: Default::default(), passing: Default::default(), _subs: subs }
    }

    /// The day's numbers in one row that never wraps: what does not fit is cut off, with a fade at the cut edge.
    fn counters(&self, narrow: bool, cx: &App) -> Faded {
        let state = self.hub.read(cx).state.clone();
        let row = div().relative().flex().flex_initial().min_w_0().overflow_hidden();
        let Some(s) = state else { return faded(row) };
        let k = &s.totals;
        let today = |n: i64| tp("app.kpi.today", &[("n", &n.to_string())]);
        // The track theme (Emir): small capitals and a hairline in the gap before each number but the first.
        let tracks = ui::shape::current().ruler;
        let one = |label: &'static str, value: f64, say: fn(f64) -> String, note: String, hot: bool| {
            div()
                .relative()
                .when(tracks && label != "app.kpi.sessions", |d| d.child(div().absolute().left(cpx(-8.0)).top(cpx(2.0)).bottom(cpx(2.0)).w(cpx(1.0)).bg(ui::hair())))
                .flex()
                .flex_col()
                .flex_none()
                .min_w(cpx(58.0))
                .line_height(relative(1.12))
                .whitespace_nowrap()
                .child(if tracks {
                    ui::shape::spaced(&ui::shape::upper(&t(label)), 0.12).text_size(em(0.66)).text_color(c("dim"))
                } else {
                    // `letter-spacing: 0.04em`, which the end of the text keeps too.
                    ui::shape::spaced(&t(label), 0.04).text_size(em(0.78)).text_color(c("dim"))
                })
                .child(ui::motion::rolling(label, value, move |value, flash| number(say(value), hot, flash).into_any_element()))
                .child(div().text_color(c("dim")).text_size(em(0.74)).child(note))
        };
        let whole = |v: f64| format!("{v:.0}");
        let share = |v: f64| fmt::percent(v, 1);
        let cells = [
            one("app.kpi.sessions", k.live as f64, whole, today(k.sessions_today), false),
            one("app.kpi.agents", k.running_agents as f64, whole, today(k.agents_today), false),
            one("app.kpi.tools", k.tools_per_min, |v| format!("{v:.1}"), t("app.kpi.last5"), false),
            one("app.kpi.tokens", k.tok_per_min, |v| fmt::tokens(v), t("app.kpi.inclCache"), false),
            one("app.kpi.cost", k.cost, |v| fmt::usd(v), tp("app.kpi.burn", &[("usd", &fmt::usd(k.cost_per_hour))]), true),
            one("app.kpi.cache", k.cache_hit, share, tp("app.kpi.saved", &[("usd", &fmt::usd(k.saved))]), false),
            one("app.kpi.web", k.web as f64, whole, t("app.kpi.todaySub"), false),
            one("app.kpi.ok", k.ok_rate, share, tp("app.kpi.failed", &[("n", &k.errors.to_string())]), false),
        ];
        // style.css, `max-width: 1250px`: the last two numbers and what goes by give way.
        let cells = cells.into_iter().take(if narrow { 6 } else { 8 });
        // Whether the cells are wider than the row is known after they are laid out: the next draw fades the edge.
        let (outer, inner) = (self.clip.clone(), self.clip.clone());
        let watch = |at: Rc<Clip>, row: bool| {
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let width = f32::from(bounds.size.width);
                    if row { at.row.set(width) } else { at.inner.set(width) }
                    let cut = at.inner.get() > at.row.get() + 1.0 && at.row.get() > 0.0;
                    if at.cut.replace(cut) != cut {
                        window.refresh();
                    }
                },
            )
            .absolute()
            .size_full()
        };
        let row = faded(row.child(watch(outer, true)).child(div().relative().flex().flex_none().gap(cpx(16.0)).children(cells).child(watch(inner, false))));
        if self.clip.cut.get() { row.edge(Edge::Right, |_| cpx(32.0)) } else { row }
    }

    fn account_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            return cx.notify();
        }
        let Some(account) = me::global(cx).read(cx).account.clone() else { return layer::toast_error(err_text("offline"), cx) };
        let status = Messages::global(cx).map(|m| m.read(cx).me.status.clone()).filter(|s| !s.is_empty());
        let options = MenuOptions { status, sync: account.signed_in.then(sync::enabled) };
        let menu = account_menu(account, options, at, window, cx);
        let subs = [
            cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
                this.menu = None;
                cx.notify();
            }),
            cx.subscribe_in(&menu, window, |_, _, event: &MenuEvent, window, cx| me::chosen(event, window, cx)),
        ];
        self.menu = Some((menu, subs));
        cx.notify();
    }

    /// Your account is restricted, or an appeal was accepted: the chip after your name.
    fn restricted(&self, cx: &mut App) -> Option<impl IntoElement> {
        let chip = restrictions::chip(cx)?;
        let (name, line, ground) = match chip.tone {
            Tone::Full => ("red", 0.75, 0.14),
            Tone::On => ("amber", 0.7, 0.12),
            Tone::Ok => ("green", 0.6, 0.1),
        };
        let (color, own) = (c(name), hand::own());
        let lit = move |alpha: f32| ui::lit(color, 1.2).opacity(alpha);
        let chip = div()
            .id("restricted")
            .flex_none()
            .flex()
            .items_center()
            .h(cpx(hand::either(22.0, 24.0)))
            .px(cpx(10.0))
            .rounded_full()
            .border_1()
            .border_color(color.opacity(line))
            .bg(color.opacity(ground))
            .text_color(color)
            .as_key()
            .font_family(ui::shape::sans())
            .text_size(cpx(12.0))
            .line_height(relative(1.0))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(move |s| if own { s.bg(hand::touch(0.1)) } else { s.border_color(lit(line)).bg(lit(ground)).text_color(lit(1.0)) })
            .aria_label(chip.word.clone())
            .tooltip(ui::tip(chip.title))
            .when(own, |d| d.font_weight(FontWeight::BOLD).child(if chip.tone == Tone::Ok { "ok\u{a0}" } else { "!\u{a0}" }))
            .child(ui::shape::spaced(&chip.word, 0.02))
            .on_click(|_, window, cx| restrictions::open(window, cx));
        // `id-in`
        Some(chip.with_animation("restricted-in", Animation::new(Duration::from_millis(200)).with_easing(ui::ease::ease_out), |d, k| d.opacity(k)))
    }

    fn toggle_panels(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.panels = self.panels.is_none().then(|| {
            let (bar, here) = (cx.weak_entity(), window.window_handle());
            cx.intercept_keystrokes(move |ev, window, cx| {
                if ev.keystroke.key == "escape" && window.window_handle() == here {
                    cx.stop_propagation();
                    let _ = bar.update(cx, |b, cx| {
                        b.panels = None;
                        cx.notify();
                    });
                }
            })
        });
        cx.notify();
    }

    fn panels_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.layout.read(cx);
        let apart = match ui::shape::hand() {
            Hand::Usual => 0.12,
            Hand::Characters => 0.04,
            Hand::Blocks => 0.14,
        };
        let name = |id: &str| t(&format!("app.panel.{}", id.trim_start_matches("p-")));
        let part = |head: &str, area: Area| {
            let rows: Vec<_> = l.all(area).iter().map(|id| (*id, !l.hidden(id))).collect();
            div().child(div().px(cpx(12.0)).pt(cpx(6.0)).pb(cpx(3.0)).text_color(hand::heading(c("dim"))).text_size(em(hand::either(0.82, 0.92))).when(hand::own(), |d| d.font_weight(FontWeight::BOLD)).child(ui::shape::spaced(&t(head), apart))).children(rows.into_iter().map(|(id, on)| {
                let layout = self.layout.clone();
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(cpx(9.0))
                    .px(cpx(12.0))
                    .py(cpx(4.0))
                    .cursor_pointer()
                    .text_color(c(if on { "txt" } else { "txt3" }))
                    .hover(|s| s.bg(hand::pick(0.08)).text_color(hand::either(c("hi"), hand::on())))
                    .aria_label(name(id))
                    .child(hand::switch(on).map_or_else(|| small_switch(id, on).into_any_element(), IntoElement::into_any_element))
                    .child(name(id))
                    .on_click(move |_, _, cx| layout.update(cx, |l, cx| l.hide(id, on, cx)))
            }))
        };
        let (layout, own) = (self.layout.clone(), hand::own());
        deferred(
            div()
                .id("panels-menu")
                .absolute()
                .top_full()
                .mt(cpx(6.0))
                .right_0()
                .border_1()
                .border_color(ui::shape::frame())
                .w(cpx(230.0))
                .pt(cpx(6.0))
                .pb(cpx(10.0))
                .occlude()
                .bg(c("panel").opacity(1.0))
                .as_float()
                .shadow(vec![BoxShadow::new(px(0.0), cpx(10.0), black().opacity(0.55)).blur_radius(cpx(40.0))])
                .on_mouse_down_out(cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    // Its button closes it by itself.
                    if !this.panels_button.bounds().contains(&ev.position) {
                        this.panels = None;
                        cx.notify();
                    }
                }))
                .child(part("layout.menu.right", Area::Right))
                .child(part("layout.menu.bottom", Area::Bottom))
                .child(
                    div().relative().mx(cpx(12.0)).mt(cpx(8.0)).pt(cpx(8.0)).when(!own, |d| d.border_t_1().border_color(ui::hair())).children(hand::parting()).child(
                        div()
                            .id("reset")
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(cpx(hand::either(22.0, 24.0)))
                            .border_1()
                            .border_color(hand::rim(0.45))
                            .rounded(cpx(4.0))
                            .text_color(c(hand::either("accent-soft", "txt2")))
                            .cursor_pointer()
                            .as_key()
                            .hover(|s| if hand::own() { s.as_key_over() } else { s.border_color(c("accent")).text_color(c("hi")) })
                            .child(t("layout.menu.reset"))
                            .on_click(move |_, _, cx| layout.update(cx, |l, cx| l.reset(cx))),
                    ),
                )
                .child(div().px(cpx(12.0)).pt(cpx(6.0)).text_color(c(hand::either("dim2", "txt3"))).text_size(em(hand::either(0.82, 0.92))).child(t("layout.menu.tip")))
                .children(ui::shape::corner_marks())
                .with_animation("panels-in", Animation::new(Duration::from_millis(120)).with_easing(ui::ease::ease_out), |d, k| d.opacity(k).mt(cpx(2.0 + 4.0 * k))),
        )
        .with_priority(2)
    }
}

/// `.pl-sw`: a panel's small switch; its knob slides over in 0.15 s.
fn small_switch(id: &'static str, on: bool) -> impl IntoElement {
    ui::motion::toward(id, if on { 1.0 } else { 0.0 }, Duration::from_millis(150), |k| {
        div()
            .relative()
            .flex_none()
            .w(cpx(24.0))
            .h(cpx(12.0))
            .border_1()
            .border_color(ui::mix(c("dim2"), c("accent"), k))
            .rounded(cpx(7.0))
            .bg(ca("accent", 0.18 * k))
            .child(div().absolute().top(cpx(1.0)).left(cpx(1.0 + 12.0 * k)).size(cpx(8.0)).rounded_full().bg(ui::mix(c("dim"), c("accent"), k)))
            .into_any_element()
    })
}

/// `.kpi b`: a counter's number, lit for a moment when it changes (`bump`); amber with a glow for the cost, plain in the track theme.
fn number(text: String, hot: bool, flash: f32) -> Div {
    let tracks = ui::shape::current().ruler;
    if let Some(digits) = hand::digits(15.0) {
        return digits(div().text_color(ui::mix(c("hi"), hand::on(), flash)).line_height(cpx(18.0)).child(text));
    }
    let own = c(if hot && tracks { "accent" } else if hot { "amber" } else { "hi" });
    let line = div().text_size(em(1.28)).font_weight(if tracks { FontWeight::SEMIBOLD } else { FontWeight::BOLD });
    if tracks {
        return line.text_color(ui::mix(own, c("hi"), flash)).child(text);
    }
    let (blur, light) = if hot { (12.0, ca("amber", 0.35)) } else { (0.0, ca("accent-soft", 0.0)) };
    let line = line.text_color(ui::mix(own, white(), flash));
    if !hot && flash <= 0.0 {
        return line.child(text);
    }
    line.child(ui::glow::glow(text, blur + (14.0 - blur) * flash, ui::mix(light, c("accent-soft"), flash)))
}

/// `.topbtn`: a 13 px icon in 3 / 6 px of room and a hairline, square-cornered.
fn button(side: f32, id: &'static str, svg: &'static str, tip: String, look: Look) -> Stateful<Div> {
    let (tint, hover) = match look {
        Look::Primary => (c("ink"), c("ink")),
        Look::Lit => (c("accent"), c("accent")),
        Look::Plain => (c("dim"), c("hi")),
        Look::Dim => (c("dim").opacity(0.55), c("hi")),
        Look::Open => (c("hi"), c("hi")),
    };
    let label = SharedString::from(tip);
    if hand::own() {
        return own_button(id, svg, label, look);
    }
    let soft = ui::shape::current().soft_lines;
    div()
        .id(id)
        .group(id)
        .flex()
        .flex_none()
        .items_center()
        .px(cpx(6.0))
        .py(cpx(3.0))
        .border_1()
        .border_color(if matches!(look, Look::Primary | Look::Open) { c("accent") } else { ui::shape::frame() })
        .when(look == Look::Primary, |d| d.bg(c("accent")))
        .cursor_pointer()
        .aria_label(label.clone())
        .tooltip(ui::tip(label))
        .hover(move |s| {
            let s = s.border_color(c("accent"));
            // The track theme lights the ground instead of the air around.
            let s = if soft { s.bg(hand::touch(0.08)) } else { s.shadow(vec![BoxShadow::new(cpx(0.0), cpx(0.0), ca("accent", 0.35)).blur_radius(cpx(10.0))]) };
            if look == Look::Primary { s.bg(c("accent-soft")) } else { s }
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(ui::icon(svg, side, tint).group_hover(id, move |s| s.text_color(hover)))
}

/// The same as the two themes with a hand of their own have it: an icon of 16 px in brackets or in a thin box.
fn own_button(id: &'static str, svg: &'static str, label: SharedString, look: Look) -> Stateful<Div> {
    let characters = ui::shape::hand() == Hand::Characters;
    let tint = match look {
        Look::Lit | Look::Primary => c("accent"),
        Look::Plain => c("txt2"),
        Look::Dim => c("txt2").opacity(0.55),
        Look::Open => hand::on(),
    };
    let key = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .px(cpx(9.0))
        .py(cpx(if characters { 5.0 } else { 3.0 }))
        .text_color(tint)
        .cursor_pointer()
        .aria_label(label.clone())
        .tooltip(ui::tip(label))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(ui::picture(svg).flex_none().size(cpx(16.0)));
    if look == Look::Primary { key.as_main_key().hover(|s| s.as_main_key_over()) } else { key.as_key().hover(|s| s.as_key_over()) }
}

impl TopBar {
    /// The picture, the name's ORBs and what is restricted. Above the scan lines and the vignette (`#top .brand.id { z-index: 51 }`):
    /// the window leaves them out here, the corner draws them on its ground.
    fn corner(&self, named: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let seen = ui::screen::above();
        let hair = |h: f32| div().w_full().h(cpx(h));
        let line = ca("accent", 0.3);
        ui::scope::base(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(cpx(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(ui::screen::under_corner())
                .child(self.me.clone())
                .when(named, |d| d.child(self.orb.clone()).children(self.restricted(cx)))
                // `.brand.id::after`: a hairline that closes the corner off from the clock.
                .child(if hand::own() {
                    div().flex_none().ml(cpx(4.0)).w(px(1.0)).h(cpx(28.0)).bg(ui::hair())
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .ml(cpx(4.0))
                        .w(cpx(1.0))
                        .child(hair(6.16).bg(linear_gradient(180.0, linear_color_stop(line.opacity(0.0), 0.0), linear_color_stop(line, 1.0))))
                        .child(hair(15.68).bg(line))
                        .child(hair(6.16).bg(linear_gradient(180.0, linear_color_stop(line, 0.0), linear_color_stop(line.opacity(0.0), 1.0))))
                })
                .child(canvas(|_, _, _| {}, move |b, _, _, _| seen.set(b)).absolute().size_full())
                .children(self.menu.as_ref().map(|(m, _)| m.clone())),
        )
    }

    /// The update, a new terminal, the sound, the panels and the settings.
    fn buttons(&self, side: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let on = sound::pings();
        let mut all = Vec::new();
        if self.update.read(cx).wanted(cx) {
            all.push(div().flex_none().child(self.update.clone()).into_any_element());
        }
        all.push(
            button(side, "new", icons::TOP_PLUS, t("app.newTerminal"), Look::Primary)
                .relative()
                .child(tips::anchor("newchat"))
                .on_click(|_, window, cx| orbiterm_ui_overlay::open_picker(Default::default(), window, cx))
                .into_any_element(),
        );
        all.push(
            button(side, "sound", if on { icons::TOP_SOUND_ON } else { icons::TOP_SOUND_OFF }, t(if on { "app.sound.on" } else { "app.sound.off" }), if on { Look::Lit } else { Look::Dim }).on_click(cx.listener(|_, _, _, cx| {
                sound::set_pings(!sound::pings());
                orbiterm_ui_settings::changed(orbiterm_ui_settings::Changed::Pref("soundOn"), cx);
                cx.notify();
            })).into_any_element(),
        );
        all.push(
            div()
                .relative()
                .flex_none()
                .child(self.panels_button.mark())
                .child(button(side, "panels", icons::TOP_PANELS, t("layout.menu.title"), if self.panels.is_some() { Look::Open } else { Look::Plain }).on_click(cx.listener(|this, _, window, cx| this.toggle_panels(window, cx))))
                .when(self.panels.is_some(), |d| d.child(self.panels_menu(cx)))
                .into_any_element(),
        );
        all.push(
            button(side, "settings", icons::TOP_GEAR, t("app.settings"), Look::Plain).relative().children(crate::companion::mark("settings:open")).on_click(|_, window, cx| {
                orbiterm_ui_settings::open_settings(None, window, cx);
                // Settings opens on the category used last: her switch lives in Appearance.
                if orbiterm_base::prefs::string("settings.pane").is_none_or(|p| p == "appearance") {
                    orbiterm_mascot::theme_chooser_opened(cx);
                }
            })
            .into_any_element(),
        );
        all
    }
}

impl Render for TopBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let waiting = self.hub.read(cx).sessions().iter().any(|s| s.status == "waiting");
        let named = Online::global(cx).is_some_and(|o| o.read(cx).state.hacker_name.is_some());
        let left = if cfg!(target_os = "macos") && !window.is_fullscreen() { cpx(LIGHTS) } else { cpx(10.0) };
        let side = ui::scope::css_em(window, 13.0);
        let narrow = ui::scope::narrow(window.viewport_size().width);
        let column = ui::scope::one_column(window.viewport_size().width);
        // Windows draws the window's own buttons at the right end, outside the bar: the bar is what moves the window.
        let bar = div()
            .id("top")
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            // In one column it has as many lines as it needs, and their height.
            .map(|d| if column { d.flex_wrap().py(cpx(6.0)) } else { d.h_full() })
            .gap(cpx(16.0))
            .pl(left)
            .pr(cpx(10.0))
            .when(!cfg!(windows), |d| d.border_1())
            .when(cfg!(windows), |d| d.border_b_1())
            .border_color(ui::shape::frame())
            .relative()
            .bg(ui::glass())
            .children(ui::shape::top_ground(waiting))
            // A theme with a time ruler was kept: the playhead crosses the bar once.
            .when(self.kept > 0 && ui::shape::current().ruler && !cx.reduce_motion(), |d| {
                let cross = Animation::new(Duration::from_millis(900)).with_easing(|k| ui::ease::bezier(0.3, 0.0, 0.2, 1.0, k));
                let far = window.viewport_size().width;
                d.child(div().absolute().top_0().bottom_0().w(cpx(1.0)).bg(c("accent")).with_animation(("playhead", self.kept), cross, move |d, k| {
                    d.left(far * k).opacity(if k < 1.0 { 1.0 - 0.6 * k } else { 0.0 })
                }))
            })
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |ev, window, _| {
                if ev.click_count == 2 { window.titlebar_double_click() } else { window.start_window_move() }
            })
            .child(self.corner(named, cx))
            .child(match hand::digits(15.0) {
                Some(digits) => digits(div().flex_none().text_color(c("accent"))).child(fmt::time(now_ms())),
                None => ui::shape::spaced(&fmt::time(now_ms()), 0.08).flex_none().text_color(c(if ui::shape::current().ruler { "txt2" } else { "accent-soft" })).text_size(em(1.15)),
            })
            .child(self.counters(narrow, cx))
            .children(self.limits(window.viewport_size().width, cx))
            // A few letters of what goes by say nothing.
            .children((!narrow).then(|| self.passing.element(&self.hub, window, cx)))
            .children(self.buttons(side, cx));
        ui::caption::with_buttons(bar, window, cx).map(|d| if column { d.w_full() } else { d.size_full() })
    }
}

/// How tall the bar is: as tall as what is in it (main's bar has no height of its own), between a 6 px padding and a 1 px line on
/// both sides. The counters' three rows, the limits' three with 2 px between, or your picture.
pub fn height(window: &Window, cx: &App) -> Pixels {
    let width = window.viewport_size().width;
    // The track theme's labels are smaller.
    let label = if ui::shape::current().ruler { 0.66 } else { 0.78 };
    let mut inside = limits::line(label, width) + limits::line(1.28, width) + limits::line(0.74, width);
    if let Some(s) = Hub::global(cx).read(cx).state.as_ref().filter(|s| !s.limits_by_ai.is_empty()) {
        inside = inside.max(limits::height(&s.limits_by_ai, width));
    }
    if Online::global(cx).is_some_and(|o| o.read(cx).state.hacker_name.is_some()) {
        inside = inside.max(cpx(if cfg!(target_os = "macos") { 32.0 } else { 32.5 }));
    }
    // The lines round it are a point at every text size.
    inside + cpx(12.0) + px(2.0)
}
