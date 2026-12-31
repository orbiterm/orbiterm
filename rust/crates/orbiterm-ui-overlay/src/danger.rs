//! The danger card (danger.js): what burns a core unseen, or what a closed terminal left running, and END IT.

use crate::motion::{bezier, mix, out, part, scatter};
use crate::watch::look_now;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, proc, t, tp};
use orbiterm_engine::runaways::{Item, Left, Runaways};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::scope::cpx;
use orbiterm_ui::{c, ease, layer, one_line, shape, sound, tip};
use std::collections::HashSet;
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq)]
enum Card {
    Runaways,
    Left(Left),
}

/// The danger card, on a transparent layer over the main window: it takes clicks only where it draws, and asks for frames only
/// while something of it moves.
#[derive(Default)]
pub struct Alarm {
    items: Vec<Item>,
    card: Option<Card>,
    card_since: Option<Instant>,
    /// Esc closes the card wherever the keyboard is; nothing else is taken.
    esc: Option<Subscription>,
    sure: Option<String>,
    ending: HashSet<String>,
    timer: Option<Task<()>>,
    /// The window it is drawn in: Esc in another one is not the card's.
    window: Option<WindowId>,
    /// The blow of END IT: where and when.
    hit: Option<(Point<Pixels>, Instant)>,
}

fn key(pid: i32, started: f64) -> String {
    format!("{pid}:{started}")
}

fn dur(ms: f64) -> String {
    let s = (ms / 1000.0).max(0.0).round();
    if s < 60.0 {
        tp("cloud.danger.s", &[("n", &s.to_string())])
    } else if s < 3600.0 {
        tp("cloud.danger.min", &[("n", &(s / 60.0).floor().to_string())])
    } else {
        let h = s / 3600.0;
        tp("cloud.danger.h", &[("n", &if h < 10.0 { format!("{h:.1}").trim_end_matches(".0").to_owned() } else { h.round().to_string() })])
    }
}

fn hex(v: u32) -> Hsla {
    rgb(v).into()
}

impl Alarm {
    /// What the runaway finder found now (the card closes by itself when there is none).
    pub fn set_runaways(&mut self, items: Vec<Item>, cx: &mut Context<Self>) {
        let now: HashSet<String> = items.iter().map(|i| key(i.pid, i.started)).collect();
        self.ending.retain(|k| now.contains(k) || matches!(&self.card, Some(Card::Left(l)) if key(l.pid, l.started) == *k));
        self.items = items;
        if self.items.is_empty() && self.card == Some(Card::Runaways) {
            self.close(cx);
        }
        cx.notify();
    }

    /// The alarm's button or the burning box on the orbit: the card lists the runaways.
    pub fn open_runaways(&mut self, cx: &mut Context<Self>) {
        if !self.items.is_empty() {
            self.open(Card::Runaways, cx);
        }
    }

    /// An amber car on the orbit: the card ends what a closed terminal left running.
    pub fn open_left(&mut self, left: Left, cx: &mut Context<Self>) {
        if !matches!(&self.card, Some(Card::Left(l)) if l.pid == left.pid && l.started == left.started) {
            self.sure = None;
        }
        self.open(Card::Left(left), cx);
    }

    fn open(&mut self, card: Card, cx: &mut Context<Self>) {
        if self.card.is_none() {
            self.card_since = Some(Instant::now());
            let this = cx.weak_entity();
            self.esc = Some(cx.intercept_keystrokes(move |ev, window, cx| {
                let here = Some(window.window_handle().window_id());
                if ev.keystroke.key == "escape" && this.read_with(cx, |a, _| a.window == here).unwrap_or(false) {
                    let _ = this.update(cx, |a, cx| a.close(cx));
                    cx.stop_propagation();
                }
            }));
        }
        self.card = Some(card);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        (self.card, self.card_since, self.sure, self.esc) = (None, None, None, None);
        cx.notify();
    }

    /// Two clicks, as anything that can't be undone: SURE? for three seconds, then it goes.
    fn end(&mut self, pid: i32, started: f64, name: String, left: bool, at: Point<Pixels>, cx: &mut Context<Self>) {
        let k = key(pid, started);
        if self.ending.contains(&k) {
            return;
        }
        if self.sure.as_deref() != Some(&k) {
            self.sure = Some(k);
            self.timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = this.update(cx, |a, cx| {
                    a.sure = None;
                    cx.notify();
                });
            }));
            return cx.notify();
        }
        self.sure = None;
        self.ending.insert(k.clone());
        self.hit = Some((at, Instant::now()));
        sound::play("hit");
        let done = cx.background_spawn(async move { if left { Runaways::end_left(pid, started) } else { Runaways::end(pid, started, Duration::from_secs(2)) } });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(120)).await;
            sound::play("boom");
            if left {
                cx.background_executor().timer(Duration::from_millis(780)).await;
                let _ = this.update(cx, |a, cx| {
                    if matches!(&a.card, Some(Card::Left(l)) if key(l.pid, l.started) == k) {
                        a.close(cx);
                    }
                });
            }
            let done = done.await;
            look_now();
            // Refused, or it didn't stop: said, and the row can be tried again. One that went leaves the list with the next round.
            if !matches!(done, Some(proc::Ended::Stopped | proc::Ended::Gone)) {
                let _ = this.update(cx, |a, cx| {
                    a.ending.remove(&k);
                    layer::toast_error(tp("cleanupNative.step.stopFail", &[("name", &name)]), cx);
                    cx.notify();
                });
            } else if left {
                let _ = this.update(cx, |a, _| a.ending.remove(&k));
            }
        })
        .detach();
        // The orbit blows the box up, or drives the car off.
        crate::feed::event(if left { crate::Event::TerminalGone(format!("left:{pid}:{}", started as i64)) } else { crate::Event::BlowUp(pid) }, cx);
        cx.notify();
    }

    /// One process and END IT.
    fn row(&self, i: usize, r: Row, look: &Look, cx: &mut Context<Self>) -> Div {
        let id = key(r.pid, r.started);
        let (ending, sure) = (self.ending.contains(&id), self.sure.as_deref() == Some(&id));
        let label = t(if ending { "cloud.danger.ending" } else if sure { "cloud.danger.sure" } else { "cloud.danger.endIt" });
        let end = div()
            .id(SharedString::from(format!("end-{id}")))
            .role(Role::Button)
            .flex_none()
            .h(cpx(26.0))
            .px(cpx(12.0))
            .flex()
            .items_center()
            .rounded(cpx(5.0))
            .border_1()
            .font_weight(FontWeight::BOLD)
            .aria_label(format!("{label}: {}", r.name))
            .child(shape::spaced(&label, 0.06))
            .map(|d| match (hand::own(), sure) {
                // Asked once more: the key stands reversed.
                (true, true) => d.border_color(look.k).bg(look.k).text_color(c("bg")),
                (true, false) => d.border_color(transparent_black()).text_color(look.k).as_key().when(!ending, |d| d.hover(|s| s.as_key_over())),
                (_, true) => d.border_color(white()).bg(white()).text_color(look.sure),
                _ => d.border_color(look.k).bg(look.k).text_color(look.ink),
            });
        let end = if ending {
            end.opacity(0.6)
        } else {
            let (pid, started, name) = (r.pid, r.started, r.name.clone());
            end.tab_index(0).cursor(shape::pointer()).on_click(cx.listener(move |a, ev: &ClickEvent, _, cx| a.end(pid, started, name.clone(), r.left, ev.position(), cx)))
        };
        div()
            .pt(cpx(10.0))
            .pb(cpx(4.0))
            .when(i > 0, |d| if hand::own() { d.relative().children(hand::parting()) } else { d.border_t_1().border_color(hex(0xff5050).opacity(0.18)) })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(cpx(10.0))
                    .child(one_line(r.name).flex_1().text_size(cpx(hand::either(15.0, 13.0))).text_color(hand::either(white(), c("hi"))).font_weight(FontWeight::BOLD))
                    .children(r.cpu.map(|v| div().flex_none().text_size(cpx(hand::either(16.0, 13.0))).text_color(hand::either(look.title, c("red"))).font_weight(FontWeight::BOLD).child(format!("{}%", v.round() as i64))))
                    .child(end),
            )
            .child(one_line(r.line).id(SharedString::from(format!("line-{id}"))).mt(cpx(2.0)).text_size(cpx(11.0)).text_color(look.quiet).tooltip(tip(r.full)))
    }

    fn card(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let now = now_ms();
        let line = |pid: i32, since: f64, what: &str| format!("{} · {what}", tp("cloud.danger.line", &[("pid", &pid.to_string()), ("dur", &dur(now - since))]));
        let left = matches!(self.card.as_ref()?, Card::Left(_));
        let look = Look::of(left);
        let (title, sub, rows) = match self.card.as_ref()? {
            Card::Runaways => {
                let rows = self.items.iter().map(|r| Row { name: r.name.clone(), pid: r.pid, started: r.started, line: line(r.pid, r.since, &r.cmd), full: r.cmd.clone(), cpu: Some(r.cpu), left }).collect();
                (t("cloud.danger.title"), tp("cloud.danger.sub", &[("count", &self.items.len().to_string())]), rows)
            }
            Card::Left(l) => {
                let row = Row { name: l.args.join(" "), pid: l.pid, started: l.started, line: line(l.pid, l.started, &l.cwd), full: l.cwd.clone(), cpu: None, left };
                (t("cloud.danger.leftTitle"), t("cloud.danger.leftSub"), vec![row])
            }
        };
        let rows = rows.into_iter().enumerate().map(|(i, row): (usize, Row)| self.row(i, row, &look, cx)).collect::<Vec<_>>();
        let shown = self.card_since.map_or(1.0, |s| out(part(s, 0.0, 150.0)));
        // The blow makes the card jump.
        let jolt = self.hit.filter(|_| !cx.reduce_motion()).map_or([0.0; 2], |(_, at)| {
            const JOLT: [(f32, [f32; 2]); 6] = [(0.0, [0.0, 0.0]), (0.15, [-7.0, 3.0]), (0.35, [6.0, -3.0]), (0.55, [-4.0, 2.0]), (0.75, [2.0, -1.0]), (1.0, [0.0, 0.0])];
            ease::frames(&JOLT, out, part(at, 0.0, 350.0))
        });
        let x = div()
            .id("danger-x")
            .role(Role::Button)
            .tab_index(0)
            .cursor(shape::pointer())
            .ml_auto()
            .px(cpx(4.0))
            .text_size(cpx(14.0))
            .line_height(cpx(16.0))
            .text_color(hex(0xcc9999))
            .hover(|d| d.text_color(if hand::own() { hand::on() } else { white() }))
            .aria_label(t("common.close"))
            .tooltip(tip(t("cloud.danger.closeTip")))
            .on_click(cx.listener(|a, _, _, cx| a.close(cx)))
            .when(hand::own(), |d| d.ml_0().px_0().text_size(cpx(if hand::blocks() { 14.0 } else { 12.0 })).font_weight(FontWeight::BOLD).text_color(look.k))
            .child(if hand::own() { if hand::blocks() { "\u{d7}" } else { "[x]" } } else { "\u{2715}" });
        let more = div()
            .id("danger-more")
            .role(Role::Button)
            .tab_index(0)
            .cursor(shape::pointer())
            .mt(cpx(6.0))
            .text_size(cpx(11.0))
            .line_height(cpx(13.0))
            .text_color(hand::either(hex(0xc9a5a5), c("sky")))
            .hover(|d| if hand::own() { d.text_color(hand::on()).underline() } else { d.text_color(white()) })
            .on_click(cx.listener(|a, _, window, cx| {
                a.close(cx);
                crate::open_cleanup(window, cx);
            }))
            .child(t("cloud.danger.more"));
        let light = |color: Hsla, down: f32, blur: f32| BoxShadow { color, offset: point(px(0.0), cpx(down)), blur_radius: cpx(blur), spread_radius: px(0.0), inset: false };
        let screen = window.viewport_size();
        Some(
            div()
                .id("danger")
                .role(Role::Dialog)
                .aria_label(title.clone())
                .occlude()
                .absolute()
                .top(cpx(84.0 + jolt[1]))
                .right(cpx(24.0 - jolt[0]))
                .w(cpx(420.0).min(screen.width * 0.9))
                .max_h((screen.height - cpx(120.0)).max(px(0.0)))
                .overflow_y_scroll()
                .px(cpx(16.0))
                .pt(cpx(14.0))
                .pb(cpx(10.0))
                .rounded(cpx(10.0))
                .border_1()
                .border_color(look.k)
                .bg(look.ground)
                .map(|d| match (hand::own(), hand::blocks()) {
                    (_, true) => d.pt(cpx(12.0)).as_sheet(look.k).bg(look.ground),
                    (true, _) => d.pt(cpx(12.0)).as_sheet(look.k),
                    _ => d.shadow(vec![light(black().opacity(0.6), 16.0, 50.0), light(look.k.opacity(0.3), 0.0, 28.0)]),
                })
                .text_size(cpx(12.0))
                .line_height(relative(1.5))
                .text_color(look.text)
                .opacity(shown)
                .child(div().flex().items_center().map(|d| {
                    if hand::own() {
                        // The title in a line that runs to the cross.
                        let title = div().text_size(cpx(13.0)).text_color(look.k).font_weight(FontWeight::BOLD).child(shape::spaced(&title, 0.08));
                        return d.gap(cpx(10.0)).child(title).child(div().flex_1().h(cpx(1.0)).bg(look.k)).child(x);
                    }
                    d.child(div().text_size(cpx(14.0)).text_color(look.title).font_weight(FontWeight::BOLD).child(shape::spaced(&format!("⚠ {title}"), 0.16))).child(x)
                }))
                .child(div().mt(cpx(4.0)).mb(cpx(2.0)).text_color(look.quiet).child(sub))
                .children(rows)
                .child(div().flex().justify_end().child(more))
                .into_any_element(),
        )
    }
}

/// The card's colours, the same in every theme as the alarm's are: red for a runaway, amber for what a terminal left. LuNiZz and
/// Marcus7z have their own.
struct Look {
    k: Hsla,
    ground: Hsla,
    title: Hsla,
    text: Hsla,
    quiet: Hsla,
    ink: Hsla,
    sure: Hsla,
}

impl Look {
    fn of(left: bool) -> Look {
        if hand::own() {
            let k = c(if left { "warn" } else { "red" });
            let ground = if hand::blocks() { orbiterm_ui::mix(c("panel"), k, 0.1) } else { c("bg") };
            return Look { k, ground, title: k, text: c("txt2"), quiet: c("txt3"), ink: k, sure: c("bg") };
        }
        let [k, ground, title, text, quiet, ink, sure] = if left { [0xffa040, 0x180e04, 0xffa040, 0xf5e8da, 0xd2b79a, 0x1a0d00, 0xa04800] } else { [0xff2e2e, 0x180606, 0xff4d4d, 0xf5e0e0, 0xc9a5a5, 0x1a0000, 0xb00000] }.map(hex);
        Look { k, ground: ground.opacity(0.94), title, text, quiet, ink, sure }
    }
}

struct Row {
    name: String,
    pid: i32,
    started: f64,
    line: String,
    full: String,
    cpu: Option<f64>,
    left: bool,
}

/// Sparks flying off the button and a ring opening round it.
fn burst(at: Point<Pixels>, since: Instant) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            for i in 0..28 {
                let x = bezier(0.15, 0.8, 0.3, 1.0, part(since, 0.0, 450.0 + scatter(i, 1.0) * 350.0));
                let (a, d) = (scatter(i, 2.0) * std::f32::consts::TAU, (40.0 + scatter(i, 3.0) * 100.0) * x);
                let half = px((3.0 + scatter(i, 4.0) * 5.0) * mix(1.0, 0.2, x) / 2.0);
                let mid = at + point(px(a.cos() * d), px(a.sin() * d));
                let color = hex([0xff2e2e, 0xffb057, 0xfff3e6][i % 3]).opacity(1.0 - x);
                window.paint_quad(fill(Bounds::from_corners(mid - point(half, half), mid + point(half, half)), color).corner_radii(px(1.0)));
            }
            let x = out(part(since, 0.0, 420.0));
            let r = px(20.0 * mix(0.2, 3.4, x));
            window.paint_quad(outline(Bounds::from_corners(at - point(r, r), at + point(r, r)), white().opacity(0.9 * (1.0 - x)), BorderStyle::Solid).corner_radii(r).border_widths(r / 10.0));
        },
    )
    .absolute()
    .size_full()
}

impl Render for Alarm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.window = Some(window.window_handle().window_id());
        let over = |since: Option<Instant>, ms: u64| since.is_none_or(|s| s.elapsed() > Duration::from_millis(ms));
        if over(self.hit.map(|h| h.1), 900) {
            self.hit = None;
        }
        if self.hit.is_some() || !over(self.card_since, 150) {
            window.request_animation_frame();
        }
        let sparks = self.hit.filter(|_| !cx.reduce_motion());
        // Nothing but empty space while there is nothing to say: no hit area either.
        div()
            .absolute()
            .inset_0()
            .children(self.card(window, cx))
            .children(sparks.map(|(at, since)| deferred(burst(at, since)).with_priority(9)))
    }
}
