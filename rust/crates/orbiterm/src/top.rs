//! The bar at the top: the clock, the day's counters, every AI's limits, what goes by, and the buttons.

use crate::home::layout::{Area, Layout};
use crate::hub::{Hub, HubEvent};
use crate::ui::{self, c, ca, controls, em, fmt, icons, layer};
use crate::ui::scope::cpx;
use crate::{me, sync};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_engine::view::{Event, EventC};
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::streamer;
use orbiterm_ui::online::Online;
use orbiterm_ui::sound;
use orbiterm_ui_community::feedback::restrictions::{self, Tone};
use orbiterm_ui_community::welcome::tips;
use orbiterm_ui_community::welcome::update::{OpenUpdate, UpdateButton, open_update};
use orbiterm_ui_messages::store::Messages;
use orbiterm_ui_profile::account::{AccountMenu, MenuEvent, MenuOptions, account_menu, err_text};
use orbiterm_ui_profile::level::{Clicked, LevelChip};
use orbiterm_ui_profile::orb::OrbChip;
use orbiterm_ui_settings::AccountsPopover;
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// How a top button looks: the main one, the sound switch while on, the usual, and the sound switch while off (dimmer).
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Primary,
    Lit,
    Plain,
    Dim,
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
    panels: bool,
    accounts: Option<(Entity<AccountsPopover>, Subscription)>,
    /// The account menu, under your chip.
    menu: Option<(Entity<AccountMenu>, [Subscription; 2])>,
    /// How often a theme was kept in this run.
    kept: usize,
    clip: Rc<Clip>,
    _subs: Vec<Subscription>,
}

impl TopBar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (hub, layout) = (Hub::global(cx), Layout::global(cx));
        let update = cx.new(UpdateButton::new);
        let mut subs = vec![
            cx.subscribe(&hub, |_, _, _: &HubEvent, cx| cx.notify()),
            cx.observe(&layout, |_, _, cx| cx.notify()),
            cx.subscribe_in(&update, window, |_, _, _: &OpenUpdate, window, cx| open_update(window, cx)),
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
                    if window.is_window_active() {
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
        TopBar { hub, layout, me: chip, orb: cx.new(OrbChip::new), update, panels: false, accounts: None, menu: None, kept: 0, clip: Default::default(), _subs: subs }
    }

    /// The day's numbers in one row that never wraps: what does not fit is cut off, with a fade at the cut edge.
    fn counters(&self, narrow: bool, cx: &App) -> Div {
        let state = self.hub.read(cx).state.clone();
        let row = div().relative().flex().flex_initial().min_w_0().overflow_hidden();
        let Some(s) = state else { return row };
        let k = &s.totals;
        let today = |n: i64| tp("app.kpi.today", &[("n", &n.to_string())]);
        // The track theme (Emir): small capitals and a hairline in the gap before each number but the first.
        let tracks = ui::shape::current().ruler;
        let one = |label: &str, value: String, note: String, hot: bool| {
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
                    ui::shape::spaced(&ui::shape::upper(&t(label)), 0.12, em(0.66)).text_size(em(0.66)).text_color(c("dim"))
                } else {
                    // `letter-spacing: 0.04em`, which the end of the text keeps too.
                    ui::shape::spaced(&t(label), 0.04, em(0.78)).text_size(em(0.78)).text_color(c("dim"))
                })
                .child({
                    let value_box = div().text_color(c(if hot && tracks { "accent" } else if hot { "amber" } else { "hi" })).text_size(em(1.28)).font_weight(FontWeight::BOLD);
                    // `.kpi.hot b`: a 12 px amber glow (not in the track theme).
                    if hot && !tracks { value_box.child(ui::glow::glow(value, 12.0, ca("amber", 0.35))) } else { value_box.child(value) }
                })
                .child(div().text_color(c("dim")).text_size(em(0.74)).child(note))
        };
        let cells = [
            one("app.kpi.sessions", k.live.to_string(), today(k.sessions_today), false),
            one("app.kpi.agents", k.running_agents.to_string(), today(k.agents_today), false),
            one("app.kpi.tools", format!("{:.1}", k.tools_per_min), t("app.kpi.last5"), false),
            one("app.kpi.tokens", fmt::tokens(k.tok_per_min), t("app.kpi.inclCache"), false),
            one("app.kpi.cost", fmt::usd(k.cost), tp("app.kpi.burn", &[("usd", &fmt::usd(k.cost_per_hour))]), true),
            one("app.kpi.cache", fmt::percent(k.cache_hit, 1), tp("app.kpi.saved", &[("usd", &fmt::usd(k.saved))]), false),
            one("app.kpi.web", k.web.to_string(), t("app.kpi.todaySub"), false),
            one("app.kpi.ok", fmt::percent(k.ok_rate, 1), tp("app.kpi.failed", &[("n", &k.errors.to_string())]), false),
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
        let fade = self.clip.cut.get().then(|| {
            div().absolute().top_0().bottom_0().right_0().w(cpx(32.0)).bg(linear_gradient(90.0, linear_color_stop(c("panel").opacity(0.0), 0.0), linear_color_stop(c("panel"), 1.0)))
        });
        row.child(watch(outer, true)).child(div().relative().flex().flex_none().gap(cpx(16.0)).children(cells).child(watch(inner, false))).children(fade)
    }

    /// What is left of every AI's limits, all at once: a column for each, its 5 hours over its week.
    fn limits(&self, cx: &App) -> Option<Div> {
        const ROWS: [(&str, &str, &str); 2] = [("fiveHour", "app.limit.5h.short", "app.limit.5h.long"), ("week", "app.limit.week.short", "app.limit.week.long")];
        let state = self.hub.read(cx).state.clone()?;
        if state.limits_by_ai.is_empty() {
            return None;
        }
        let head = |text: String, color: &str| {
            let size = em(0.78);
            let spaced = ui::shape::spaced(&text, 0.04, size).flex().items_center().h(em(0.78 * 1.12)).text_color(c(color)).text_size(size);
            spaced
        };
        let columns = state.limits_by_ai.iter().enumerate().map(|(i, a)| {
            let monthly = a["monthly"] == true;
            let text = |k: &str| a[k].as_str().unwrap_or_default().to_owned();
            let reset = |at: f64, full: bool| {
                if monthly {
                    fmt::date(at).to_lowercase()
                } else if at - now_ms() < 20.0 * 3_600_000.0 {
                    fmt::hour(at)
                } else if full {
                    format!("{} {}", fmt::weekday(at).to_lowercase(), fmt::hour(at))
                } else {
                    fmt::weekday(at).to_lowercase()
                }
            };
            let group = text("group");
            let mut tip = vec![if group.is_empty() { text("tool") } else { format!("{} · {group}", text("tool")) }];
            let mut cells = Vec::new();
            for (key, _, long) in ROWS {
                let long = a["labels"][key].as_str().map_or_else(|| t(long), str::to_owned);
                let left = left(&a[key]);
                let at = a[key]["resetsAt"].as_f64().filter(|at| *at > 0.0);
                let none = a["windows"].as_array().is_some_and(|w| !w.iter().any(|k| k == key));
                tip.push(if none {
                    tp("app.limit.none", &[("long", &long)])
                } else if a[key].is_null() {
                    tp("app.limit.nodata", &[("long", &long)])
                } else if let Some(left) = left {
                    tp("app.limit.left", &[("long", &long), ("pct", &format!("{left:.0}")), ("when", &at.map(|at| reset(at, true)).unwrap_or_default())])
                } else {
                    tp("app.limit.waiting", &[("long", &long), ("tool", &text("tool"))])
                });
                let color = c(match left {
                    None => "dim",
                    Some(l) if l >= 50.0 => "green",
                    Some(l) if l >= 20.0 => "amber",
                    _ => "red",
                });
                cells.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(cpx(5.0))
                        .h(em(0.94 * 1.12))
                        .text_size(em(0.94))
                        .text_color(color)
                        .whitespace_nowrap()
                        .child(div().flex_none().w(cpx(24.0)).h(cpx(4.0)).when_some(left, |d, l| d.bg(ca("dim2", 0.9)).child(div().h_full().w(relative(l as f32 / 100.0)).bg(color))))
                        .child(div().flex_none().w(em(2.3 * 0.94)).text_right().font_weight(FontWeight::BOLD).child(match left {
                            // `.limits .hot b`: a 10 px red glow.
                            Some(l) if l < 20.0 => div().flex().justify_end().child(ui::glow::glow(fmt::percent(l / 100.0, 0), 10.0, ca("red", 0.5))).into_any_element(),
                            _ => left.map_or_else(|| "—".into(), |l| fmt::percent(l / 100.0, 0)).into_any_element(),
                        }))
                        .when_some(at.filter(|_| left.is_some_and(|l| l < 50.0)), |d, at| d.child(div().text_size(em(0.84 * 0.94)).opacity(0.85).child(format!("↻{}", reset(at, false))))),
                );
            }
            if let Some(at) = a["at"].as_f64().filter(|at| *at > 0.0) {
                tip.push(tp("app.limit.asOf", &[("time", &fmt::hour(at))]));
            }
            let accounts = a["accounts"].as_array().filter(|l| !l.is_empty());
            let head_cell = match accounts.filter(|_| text("tool") == "Claude Code") {
                // Several accounts or one named: its initials in the account's colour, and its label.
                Some(list) => {
                    let (size, label) = (0.78, list.iter().filter_map(|x| x["label"].as_str()).map(str::to_lowercase).collect::<Vec<_>>().join(" · "));
                    let chip = |x: &Value| {
                        let rgb: Vec<f32> = x["hue"].as_str().unwrap_or("255, 176, 87").split(',').filter_map(|v| v.trim().parse().ok()).collect();
                        let hue = Rgba { r: rgb.first().copied().unwrap_or(255.0) / 255.0, g: rgb.get(1).copied().unwrap_or(176.0) / 255.0, b: rgb.get(2).copied().unwrap_or(87.0) / 255.0, a: 1.0 };
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(em(size * 0.86 * 1.34))
                            .rounded_full()
                            .bg(hue)
                            .text_color(c("ink"))
                            .text_size(em(size * 0.86))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .line_height(relative(1.0))
                            .shadow(vec![BoxShadow::new(cpx(0.0), cpx(0.0), black().opacity(0.35)).spread_radius(cpx(1.0))])
                            .child(x["initial"].as_str().unwrap_or_default().to_owned())
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap(em(size * 0.35))
                        .h(em(size * 1.12))
                        .text_size(em(size))
                        .child(ui::shape::spaced("claude", 0.04, em(size)).text_color(c("dim")))
                        .children(list.iter().map(chip))
                        .child(ui::shape::spaced(&label, 0.04, em(size)).max_w(em(size * 7.5)).overflow_hidden().text_color(c("txt2")))
                        .into_any_element()
                }
                None => head(format!("{}{}", text("name"), if monthly { t("app.limit.monthly") } else { String::new() }), "txt2").into_any_element(),
            };
            // The accessible name says whose column it is (the initials alone read as letters).
            let whose = a["accounts"].as_array().filter(|l| !l.is_empty()).map(|l| tp("accounts.limits.ariaNamed", &[("names", &l.iter().filter_map(|x| x["label"].as_str()).collect::<Vec<_>>().join(", "))]));
            div().id(("limit", i)).flex().flex_col().flex_none().gap(cpx(2.0)).tooltip(ui::tip(tip.join("\n"))).when_some(whose, |d, name| d.aria_label(name)).child(head_cell).children(cells)
        });
        Some(
            div()
                .flex()
                .flex_none()
                .gap(cpx(10.0))
                .child(div().flex().flex_col().gap(cpx(2.0)).child(head(String::new(), "dim")).children(ROWS.map(|(_, short, _)| head(t(short), "dim").h(em(0.94 * 1.12)).flex().items_center())))
                .children(columns),
        )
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
    fn restricted(&self, cx: &mut App) -> Option<Stateful<Div>> {
        let chip = restrictions::chip(cx)?;
        let color = c(match chip.tone {
            Tone::Full => "red",
            Tone::On => "amber",
            Tone::Ok => "green",
        });
        Some(
            div()
                .id("restricted")
                .flex_none()
                .flex()
                .items_center()
                .h(cpx(22.0))
                .px(cpx(10.0))
                .rounded_full()
                .border_1()
                .border_color(color.opacity(0.7))
                .bg(color.opacity(0.12))
                .text_color(color)
                .text_size(cpx(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(|s| s.bg(color.opacity(0.24)))
                .tooltip(ui::tip(chip.title))
                .child(chip.word)
                .on_click(|_, window, cx| restrictions::open(window, cx)),
        )
    }

    /// With several Claude accounts, a click on the limits opens them.
    fn with_accounts(&self, limits: Div, cx: &mut Context<Self>) -> Stateful<Div> {
        let limits = limits.id("limits");
        if !ClaudeAccounts::multiple() {
            return limits;
        }
        limits
            .relative()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                if this.accounts.take().is_none() {
                    let view = orbiterm_ui_settings::accounts_popover(window, cx);
                    let closed = cx.subscribe(&view, |this, _, _: &DismissEvent, cx| {
                        this.accounts = None;
                        cx.notify();
                    });
                    this.accounts = Some((view, closed));
                }
                cx.notify();
            }))
            .when_some(self.accounts.as_ref(), |d, (view, _)| {
                d.child(deferred(div().absolute().top_full().right_0().mt(cpx(6.0)).occlude().child(view.clone())).with_priority(2))
            })
    }

    /// The last prompts, searches, edits and subagents, the oldest first, going by from the right edge to the left in 55 s.
    fn goes_by(&self, window: &Window, cx: &App) -> Div {
        let hub = self.hub.read(cx);
        let mut texts: Vec<String> = hub.log.iter().filter_map(|e| going(hub, e)).collect();
        let from = texts.len().saturating_sub(16);
        let mut texts = texts.split_off(from);
        if texts.is_empty() {
            texts.push(t("app.marquee.wait"));
        }
        let text: SharedString = texts.join("      \u{25c7}      ").into();
        let style = window.text_style();
        let size = ui::scope::em_size(window.viewport_size().width);
        let run = TextRun { len: text.len(), font: style.font(), color: c("dim"), background_color: None, underline: None, strikethrough: None };
        let long = window.text_system().shape_line(text.clone(), size, &[run], None).width;
        let fade = |left: bool| {
            let (from, to) = if left { (c("panel"), c("panel").opacity(0.0)) } else { (c("panel").opacity(0.0), c("panel")) };
            let d = div().absolute().top_0().bottom_0().w(relative(0.06)).bg(linear_gradient(90.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0)));
            if left { d.left_0() } else { d.right_0() }
        };
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_color(c("dim"))
            .child(ui::motion::looping(Duration::from_secs(55), move |k| {
                div().absolute().top_0().bottom_0().w_full().flex().items_center().left(relative(1.0 - k)).child(div().flex_none().ml(-long * k).child(text.clone())).into_any_element()
            }))
            .child(fade(true))
            .child(fade(false))
    }

    fn panels_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.layout.read(cx);
        let name = |id: &str| t(&format!("app.panel.{}", id.trim_start_matches("p-")));
        let part = |head: &str, area: Area| {
            let rows: Vec<_> = l.all(area).iter().map(|id| (*id, !l.hidden(id))).collect();
            div().child(div().px(cpx(12.0)).pt(cpx(6.0)).pb(cpx(3.0)).text_color(c("dim")).text_size(em(0.82)).child(t(head))).children(rows.into_iter().map(|(id, on)| {
                let layout = self.layout.clone();
                let toggle = self.layout.clone();
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(cpx(9.0))
                    .px(cpx(12.0))
                    .py(cpx(4.0))
                    .cursor_pointer()
                    .text_color(c(if on { "txt" } else { "txt3" }))
                    .hover(|s| s.bg(ca("accent", 0.08)).text_color(c("hi")))
                    .child(controls::switch("on", on, name(id), move |on, _, cx| {
                        cx.stop_propagation();
                        layout.update(cx, |l, cx| l.hide(id, !on, cx));
                    }))
                    .child(name(id))
                    .on_click(move |_, _, cx| toggle.update(cx, |l, cx| l.hide(id, on, cx)))
            }))
        };
        let layout = self.layout.clone();
        deferred(
            div()
                .id("panels-menu")
                .absolute()
                .top(em(2.6))
                .right_0()
                .w(cpx(240.0))
                .py(cpx(6.0))
                .occlude()
                .border_1()
                .border_color(ui::line())
                .bg(c("panel"))
                .shadow_lg()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.panels = false;
                    cx.notify();
                }))
                .child(part("layout.menu.right", Area::Right))
                .child(part("layout.menu.bottom", Area::Bottom))
                .child(
                    div().mx(cpx(12.0)).mt(cpx(8.0)).pt(cpx(8.0)).border_t_1().border_color(ui::hair()).child(
                        controls::button("reset", t("layout.menu.reset"), controls::Look::Plain).w_full().on_click(move |_, _, cx| layout.update(cx, |l, cx| l.reset(cx))),
                    ),
                )
                .child(div().px(cpx(12.0)).pt(cpx(6.0)).text_color(c("dim2")).text_size(em(0.82)).child(t("layout.menu.tip"))),
        )
        .with_priority(2)
    }
}

/// What is left of a limit, in %. A passed reset voids the number: nothing until the AI reports again.
fn left(w: &Value) -> Option<f64> {
    let pct = w["pct"].as_f64()?;
    let passed = w["resetsAt"].as_f64().is_some_and(|at| at > 0.0 && at <= now_ms());
    (!passed).then(|| 100.0 - pct.clamp(0.0, 100.0))
}

fn going(hub: &Hub, e: &Event) -> Option<String> {
    let real = e.l.clone().unwrap_or_default();
    let cat = match &e.c {
        Some(EventC::Cat(c)) => c.as_str(),
        _ => "",
    };
    let label = |kind: &str| if streamer::on() { streamer::call(kind, &real) } else { real.clone() };
    let who = hub.session_name(&e.s);
    let who = if streamer::on() { streamer::project(&who) } else { who };
    match (e.k.as_str(), cat, e.n.as_deref().unwrap_or("")) {
        ("prompt", ..) if e.cmd != Some(true) => Some(format!("{who} › {}", fmt::clip(&label("prompt"), 90))),
        ("tool", "web", n) => Some(format!("{who} {} {}", if n == "WebSearch" { "⌕" } else { "↓" }, label("web"))),
        ("tool", "edit", _) => Some(format!("{who} ✎ {}", label("edit"))),
        ("tool", _, "Agent" | "Task") => Some(format!("{who} ◆ {}", label("agent"))),
        _ => None,
    }
}

impl Render for TopBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let on = sound::pings();
        let waiting = self.hub.read(cx).sessions().iter().any(|s| s.status == "waiting");
        let named = Online::global(cx).is_some_and(|o| o.read(cx).state.hacker_name.is_some());
        let left = if cfg!(target_os = "macos") && !window.is_fullscreen() { cpx(LIGHTS) } else { cpx(10.0) };
        // `.topbtn`: a 13 px icon in 3 / 6 px of room and a hairline, square-cornered.
        let side = ui::scope::css_em(window, 13.0);
        let narrow = window.viewport_size().width <= px(1250.0 * ui::scope::zoom());
        let button = |id: &'static str, svg: &'static str, tip: String, look: Look| {
            let (tint, hover) = match look {
                Look::Primary => (c("ink"), c("ink")),
                Look::Lit => (c("accent"), c("accent")),
                Look::Plain => (c("dim"), c("hi")),
                Look::Dim => (c("dim").opacity(0.55), c("hi")),
            };
            let label = SharedString::from(tip);
            div()
                .id(id)
                .group(id)
                .flex()
                .flex_none()
                .items_center()
                .px(cpx(6.0))
                .py(cpx(3.0))
                .border_1()
                .border_color(if look == Look::Primary { c("accent") } else { ui::line() })
                .when(look == Look::Primary, |d| d.bg(c("accent")))
                .cursor_pointer()
                .aria_label(label.clone())
                .tooltip(ui::tip(label))
                .hover(move |s| {
                    let s = s.border_color(c("accent")).shadow(vec![BoxShadow::new(cpx(0.0), cpx(0.0), ca("accent", 0.35)).blur_radius(cpx(10.0))]);
                    if look == Look::Primary { s.bg(c("accent-soft")) } else { s }
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(ui::icon(svg, side, tint).group_hover(id, move |s| s.text_color(hover)))
        };
        // Windows draws the window's own buttons at the right end, outside the bar: the bar is what moves the window.
        let bar = div()
            .id("top")
            .h_full()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(cpx(16.0))
            .pl(left)
            .pr(cpx(10.0))
            .when(!cfg!(windows), |d| d.border_1())
            .when(cfg!(windows), |d| d.border_b_1())
            .border_color(ui::line())
            .relative()
            .bg(c("panel"))
            .children(ui::shape::top_ground(waiting))
            // A theme with a time ruler was kept: the playhead crosses the bar once.
            .when(self.kept > 0 && ui::shape::current().ruler && !cx.reduce_motion(), |d| {
                let cross = Animation::new(Duration::from_millis(900)).with_easing(ease_in_out);
                d.child(div().absolute().top_0().bottom_0().w(cpx(1.0)).bg(c("accent")).with_animation(("playhead", self.kept), cross, |d, k| {
                    d.left(relative(k)).opacity(if k < 1.0 { 1.0 - 0.6 * k } else { 0.0 })
                }))
            })
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |ev, window, _| {
                if ev.click_count == 2 { window.titlebar_double_click() } else { window.start_window_move() }
            })
            .child({
                // Above the scan lines and the vignette (`#top .brand.id { z-index: 51 }`): the window leaves them out here.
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
                        .child(self.me.clone())
                        .when(named, |d| d.child(self.orb.clone()).children(self.restricted(cx)))
                        // `.brand.id::after`: a hairline that closes the corner off from the clock.
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_none()
                                .ml(cpx(4.0))
                                .w(cpx(1.0))
                                .child(hair(6.16).bg(linear_gradient(180.0, linear_color_stop(line.opacity(0.0), 0.0), linear_color_stop(line, 1.0))))
                                .child(hair(15.68).bg(line))
                                .child(hair(6.16).bg(linear_gradient(180.0, linear_color_stop(line, 0.0), linear_color_stop(line.opacity(0.0), 1.0)))),
                        )
                        .child(canvas(|_, _, _| {}, move |b, _, _, _| seen.set(b)).absolute().size_full())
                        .children(self.menu.as_ref().map(|(m, _)| m.clone())),
                )
            })
            .child(ui::shape::spaced(&fmt::time(now_ms()), 0.08, em(1.15)).flex_none().text_color(c("accent-soft")).text_size(em(1.15)))
            .child(self.counters(narrow, cx))
            .children(self.limits(cx).map(|l| self.with_accounts(l, cx)))
            // A few letters of what goes by say nothing.
            .children((!narrow).then(|| self.goes_by(window, cx)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .ml_auto()
                    .gap(cpx(16.0))
                    .child(self.update.clone())
                    .child(
                        button("new", icons::TOP_PLUS, t("app.newTerminal"), Look::Primary)
                            .relative()
                            .child(tips::anchor("newchat"))
                            .on_click(|_, window, cx| orbiterm_ui_overlay::open_picker(Default::default(), window, cx)),
                    )
                    .child(button("sound", if on { icons::TOP_SOUND_ON } else { icons::TOP_SOUND_OFF }, t(if on { "app.sound.on" } else { "app.sound.off" }), if on { Look::Lit } else { Look::Dim }).on_click(cx.listener(|_, _, _, cx| {
                        sound::set_pings(!sound::pings());
                        orbiterm_ui_settings::changed(orbiterm_ui_settings::Changed::Pref("soundOn"), cx);
                        cx.notify();
                    })))
                    .child(
                        div().relative().child(button("panels", icons::TOP_PANELS, t("layout.menu.title"), Look::Plain).on_click(cx.listener(|this, _, _, cx| {
                            this.panels = !this.panels;
                            cx.notify();
                        })))
                        .when(self.panels, |d| d.child(self.panels_menu(cx))),
                    )
                    .child(button("settings", icons::TOP_GEAR, t("app.settings"), Look::Plain).relative().children(crate::companion::mark("settings:open")).on_click(|_, window, cx| {
                        orbiterm_ui_settings::open_settings(None, window, cx);
                        // Settings opens on the category used last: her switch lives in Appearance.
                        if orbiterm_base::prefs::string("settings.pane").is_none_or(|p| p == "appearance") {
                            orbiterm_mascot::theme_chooser_opened(cx);
                        }
                    })),
            );
        ui::caption::with_buttons(bar, ui::caption::Controls::ALL, window, cx).size_full()
    }
}

/// How tall the bar is: as tall as what is in it (main's bar has no height of its own). The limits' three rows take 3.136 em
/// (0.78 + 1.28 + 0.74 em of text at 1.12 lines); with a name the picture's block is 32.5 px, which is taller below 1.3 x the
/// text size. Between a 6 px padding and a 1 px line on both sides.
pub fn height(window: &Window, named: bool) -> Pixels {
    let rows = ui::scope::em_size(window.viewport_size().width) * 3.136;
    let inside = if named { rows.max(px(32.5 * ui::scope::zoom())) } else { rows };
    inside + px(14.0 * ui::scope::zoom())
}
