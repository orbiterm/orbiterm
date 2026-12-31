//! The picture of memory at the top of Clean Up, and what a run freed (cleanup.css `.cu-hero`, `.cu-meter`, `.cu-done`).

use crate::cleanup_own::{self as own, Fill, filled};
use crate::cleanup_page::{CleanupPage, GIB, Phase, fmt, tm, trash};
use crate::cleanup_parts::*;
use crate::host::host;
use crate::icons;
use crate::motion::{mix, out, part};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_engine::cleanup::Mem;
use orbiterm_ui::gradient::{Far, radial};
use orbiterm_ui::hand;
use orbiterm_ui::scope::cpx;
use orbiterm_ui::shape::{self, upper};
use orbiterm_ui::{c, ca, sysmono};

/// The colour of a memory state (`--cu-k`).
fn tone(pressure: &str) -> Hsla {
    c(match pressure {
        "fine" => "accent-soft",
        "out" => "red",
        _ => "amber",
    })
}

/// Stripes of two colours, each `wide` css px across: `strong` over `weak`, both see-through. GPUI counts them along the edge and
/// in the screen's own pixels (`dots`: how many a point has).
fn stripes(color: Hsla, [strong, weak]: [f32; 2], wide: f32, dots: f32, round: impl Fn(Div) -> Div) -> Div {
    let wide = f32::from(cpx(wide)) * dots * std::f32::consts::SQRT_2;
    let slash = pattern_slash(color.opacity((strong - weak) / (1.0 - weak)), wide, wide);
    let layer = || round(div().absolute().inset_0());
    div().relative().size_full().child(layer().bg(color.opacity(weak))).child(layer().bg(slash))
}

fn eyebrow(text: &str, k: Hsla) -> Div {
    if hand::own() {
        return div().text_color(hand::heading(k)).font_weight(FontWeight::BOLD).text_size(r(0.75)).line_height(r(1.0)).child(shape::spaced(&upper(text), if hand::blocks() { 0.14 } else { 0.06 }));
    }
    div().flex().items_center().min_h(r(1.5)).text_color(k).font_family(sysmono()).font_weight(FontWeight::BOLD).text_size(r(0.6875)).line_height(relative(1.0)).child(shape::spaced(&upper(text), 0.14))
}

fn big(text: &str, narrow: bool) -> Div {
    if hand::own() {
        return div().text_size(r(1.0)).line_height(relative(1.3)).font_weight(FontWeight::BOLD).text_color(c("hi")).child(text.to_owned());
    }
    tight(text, -0.01).text_size(r(if narrow { 1.375 } else { 1.625 })).line_height(relative(1.2)).font_weight(FontWeight(750.0)).text_color(c("hi"))
}

fn lead(text: String) -> Div {
    div().max_w(r(46.0)).text_size(r(hand::either(0.9375, 0.75))).line_height(relative(1.5)).text_color(c("txt2")).child(text)
}

impl CleanupPage {
    pub(crate) fn hero(&self, m: &Mem, narrow: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let done = self.phase == Phase::Done;
        let dots = window.scale_factor();
        let k = if done { c("accent-soft") } else { tone(&m.pressure) };
        let (side, top, foot) = if narrow { (1.125, 1.125, 1.0) } else { (1.75, 1.375, 1.25) };
        let light = radial((0.0, 0.0), Far::Parts(1.2, 1.6), vec![(0.0, k.opacity(0.15)), (0.55, k.opacity(0.0))], 20.0);
        let raised = || raised(1.25).child(light).px(r(side)).pt(r(top)).pb(r(foot));
        let name = t("cleanup.memory");
        if done {
            let hero = if hand::own() { own::hero(&name, None, k, side) } else { raised() };
            return hero.child(self.freed_words(narrow, k, cx)).child(self.meter(m, k, narrow, dots));
        }
        let fine = m.pressure == "fine";
        let some = self.chats().iter().any(Self::chat_free) || !self.progs().is_empty() || !self.wts().is_empty();
        let (title, badge) = if fine { ("fine", "badgeFine") } else if m.pressure == "out" { ("out", "badgeOut") } else { ("low", "badgeLow") };
        let text = if fine { tm(if some { "cleanup.hero.fineSome" } else { "cleanup.hero.fineNone" }, &[]) } else { tm("cleanup.hero.swapped", &[("size", &fmt(m.swap, false))]) };
        let word = t(&format!("cleanup.hero.{badge}"));
        let rest = |hero: Div, cx: &mut Context<Self>| {
            hero.child(big(&tm(&format!("cleanup.hero.{title}"), &[]), narrow).relative().mt(r(hand::either(0.5, 0.0))).mb(r(0.375))).child(lead(text).relative()).child(self.meter(m, k, narrow, dots)).child(self.others(m, cx))
        };
        if hand::own() {
            return rest(own::hero(&name, Some(own::press(word, fine, k)), k, side), cx);
        }
        let glow = BoxShadow { color: k, offset: Point::default(), blur_radius: cpx(8.0), spread_radius: px(0.0), inset: false };
        let press = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(r(0.4))
            .h(r(1.5))
            .px(r(0.625))
            .rounded_full()
            .bg(k.opacity(0.13))
            .shadow(vec![inside(k.opacity(0.45), 0.0, 1.0)])
            .font_family(sans())
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(r(0.75))
            .child(div().size(r(0.5)).rounded_full().bg(k).shadow(vec![glow]))
            .child(word);
        rest(raised().child(div().relative().child(eyebrow(&name, k).child(div().flex_1()).child(press))), cx)
    }

    /// The other apps that hold the most, and where to look at them.
    fn others(&self, m: &Mem, cx: &mut Context<Self>) -> Div {
        let mut words = Words::default();
        if !m.others.is_empty() {
            words = words.add(&t("cleanup.hero.otherApps")).add(" ");
            for (i, (name, bytes)) in m.others.iter().enumerate() {
                words = words.add(if i > 0 { " · " } else { "" }).mark(name, c("txt2"), Some(FontWeight::SEMIBOLD)).add(&format!(" {}", fmt(*bytes, false)));
            }
            words = words.add(". ");
        }
        let monitor = link("cu-am", t(if cfg!(windows) { "cleanup.openAm.win" } else { "cleanup.openAm.mac" })).on_click(cx.listener(|_, _, _, cx| host(cx).open_activity_monitor(cx)));
        div().relative().mt(r(0.75)).flex().flex_wrap().text_size(r(hand::either(0.8125, 0.75))).line_height(relative(1.5)).text_color(c("txt3")).children(words.add(&t("cleanup.hero.neverCloses")).add(" ").flow()).child(monitor)
    }

    /// What the run freed, with a tick that lands with a small bounce, a ring opening round it.
    fn freed_words(&self, narrow: bool, k: Hsla, cx: &App) -> Div {
        let trash = trash();
        let bad = self.steps.values().filter(|s| s.state == "bad" || s.state == "use").count();
        let mut text = if self.trashed > 0.0 { tp("cleanup.hero.trashed", &[("size", &fmt(self.trashed, true)), ("trash", &trash)]) } else { tp("cleanup.hero.noTrash", &[("trash", &trash)]) };
        if bad > 0 {
            text = format!("{text} {}", tp("cleanup.hero.bad", &[("count", &bad.to_string())]));
        }
        let came = if cx.reduce_motion() { 1.0 } else { part(self.done_at, 100.0, 900.0) };
        let size = if came < 0.55 { mix(0.6, 1.06, out(came / 0.55)) } else { mix(1.06, 1.0, out((came - 0.55) / 0.45)) };
        let glow = BoxShadow { color: ca("accent", 0.7 * (1.0 - came)), offset: Point::default(), blur_radius: px(0.0), spread_radius: cpx(12.0 * came), inset: false };
        let ball = radial((0.35, 0.3), Far::Corner, vec![(0.0, c("accent-pale")), (0.45, c("accent-soft")), (1.0, c("accent"))], 26.0 * size);
        let ring = div().flex().flex_none().items_center().justify_center().size(r(3.25)).child(
            div().relative().flex().items_center().justify_center().size(r(3.25 * size)).rounded_full().shadow(vec![glow]).child(ball).child(icon(icons::CHECK, 1.5 * size, c("ink")).opacity(part(self.done_at, 180.0, 320.0))),
        );
        let ring = if hand::own() { icon(icons::CHECK, 1.5, k).into_any_element() } else { ring.into_any_element() };
        div().relative().flex().map(|d| if hand::own() { d.items_start() } else { d.items_center() }).gap(r(1.125)).child(ring).child(
            div()
                .flex_1()
                .min_w_0()
                .child(eyebrow(&t("cleanup.hero.doneEyebrow"), k))
                .child(big(&tp("cleanup.hero.freed", &[("size", &fmt(self.freed, false))]), narrow))
                .child(lead(text))
                .child(lead(tm("cleanup.hero.diskClears", &[])).mt(r(0.25)).text_size(r(hand::either(0.8125, 0.75))).text_color(c("txt3"))),
        )
    }

    /// Memory as a box (RAM); what didn't fit, past its wall, on the disk. Proportional; the numbers are measured.
    fn meter(&self, m: &Mem, k: Hsla, narrow: bool, dots: f32) -> Div {
        let ram = m.ram.max(1.0);
        let f = if m.orb + m.oth > 0.0 { (m.appc / (m.orb + m.oth)).min(1.0) } else { 1.0 };
        let shares = [m.orb * f, m.oth * f, m.sys.max(0.0)].map(|p| (p / ram) as f32);
        let swapped = m.swap >= GIB;
        let wide = if swapped { (ram / (ram + m.swap.min(ram))) as f32 } else { 1.0 };
        let (from, to, since) = self.pick;
        let picked = mix(from, to, out(part(since, 0.0, 220.0)));
        let note = |d: Div| d.text_selectable(false).absolute().bottom(relative(1.0)).whitespace_nowrap().text_size(r(0.6875)).line_height(r(0.8125)).when(!hand::own(), |d| d.font_weight(FontWeight::SEMIBOLD));
        let mut track = div().relative().flex().items_stretch().h(r(1.5)).child(ram_box(shares, picked, dots).w(relative(wide)));
        if swapped {
            let size = fmt(m.ram, false);
            let label = if narrow { size } else { format!("{size} · {}", tm("cleanup.meter.all", &[])) };
            let disk = div().absolute().inset_0().rounded_r(r(0.5)).border_1().border_color(k.opacity(0.55));
            let disk = if hand::own() { div().size_full().child(filled(Fill::Slash(k))) } else { div().size_full().child(stripes(k, [0.55, 0.16], 4.8, dots, |d| d.rounded_r(r(0.5)))).child(disk) };
            track = track
                .child(div().relative().flex_none().w(cpx(hand::either(2.0, 1.0))).mx(r(0.375)).my(r(-0.5)).rounded(cpx(1.0)).bg(c("txt2")).child(note(div()).right(r(0.375)).mb(r(0.2)).text_color(c("txt3")).child(label)))
                .child(div().relative().flex_1().h_full().child(disk).child(note(div()).left_0().mb(r(0.7)).text_color(k).child(t("cleanup.legend.disk"))));
        }
        let freed = self.totals().0.min(m.orb);
        if self.phase == Phase::Pick && freed > 0.0 {
            let arrow = svg().data(icons::POINTER.as_bytes()).absolute().bottom(r(-0.25)).left(relative(0.5)).ml(r(-0.25)).w(r(0.5)).h(r(0.25)).text_color(c("hi"));
            let tag = div().relative().flex_none().px(r(0.5)).py(r(0.125)).rounded_full().bg(c("hi")).text_color(c("ink")).font_family(sysmono()).text_size(r(0.75)).line_height(r(0.9375)).font_weight(FontWeight::BOLD).whitespace_nowrap().child(format!("−{}", fmt(freed, false))).child(arrow);
            let tag = if hand::own() { own::pick_tag(format!("−{}", fmt(freed, false))) } else { tag };
            track = track.child(div().absolute().bottom(relative(1.0)).mb(r(0.4)).left(relative(shares[0] * wide * (1.0 - picked / 2.0))).w(px(0.0)).flex().justify_center().child(tag));
        }
        let mut spoken = tp("cleanup.meter.aria", &[("orb", &fmt(m.orb, false)), ("oth", &fmt(m.oth, false)), ("os", OS), ("sys", &fmt(m.sys, false))]);
        if swapped {
            spoken = format!("{spoken}, {}", tp("cleanup.meter.ariaDisk", &[("size", &fmt(m.swap, false))]));
        }
        div().relative().mt(r(2.5)).child(div().id("cu-meter").role(Role::Image).aria_label(spoken).child(track)).child(legend(m, swapped, k, dots))
    }
}

const OS: &str = if cfg!(windows) { "Windows" } else { "macOS" };

fn greys() -> [Hsla; 2] {
    [ca("txt3", 0.62), ca("dim", 0.55)]
}

/// The box itself: ours (what the ticks would free striped at its right end), the other apps, the system. GPUI cuts at the box, not
/// at its round corners: what stands in them is rounded itself.
fn ram_box(shares: [f32; 3], picked: f32, dots: f32) -> Div {
    if hand::own() {
        return own::ram_box(shares, picked);
    }
    let full = shares.iter().sum::<f32>() > 0.985;
    let bar = |share: f32| div().relative().h_full().w(relative(share)).flex_none();
    let strip = div().absolute().top_0().bottom_0().right_0().w(relative(picked)).child(stripes(cream(1.0), [0.55, 0.16], 4.0, dots, |d| d)).child(div().absolute().inset_0().border(cpx(1.5)).border_color(c("hi")).when(picked > 0.97, |d| d.rounded_l(r(0.5))));
    div()
        .flex()
        .gap(cpx(2.0))
        .h_full()
        .flex_none()
        .overflow_hidden()
        .rounded(r(0.5))
        .bg(cream(0.06))
        .shadow(vec![inside(cream(0.06), 0.0, 1.0)])
        .child(bar(shares[0]).rounded_l(r(0.5)).bg(down(c("accent-soft"), c("accent"))).shadow(vec![inside(rgb(0xfff0d2).alpha(0.45).into(), 1.0, 0.0)]).when(picked > 0.0, |d| d.child(strip)))
        .child(bar(shares[1]).bg(greys()[0]))
        .child(bar(shares[2]).bg(greys()[1]).when(full, |d| d.rounded_r(r(0.5))))
}

fn legend(m: &Mem, swapped: bool, k: Hsla, dots: f32) -> Div {
    let square = |usual: Div, own: Fill| if hand::own() { div().size(cpx(12.0)).child(filled(own)) } else { usual.size(r(0.625)).rounded(r(0.2)) };
    let item = |dot: Div, name: String, v: f64| div().flex().items_center().gap(r(0.4)).child(dot.flex_none()).child(name).child(div().text_color(c("hi")).font_family(sysmono()).font_weight(FontWeight::SEMIBOLD).child(fmt(v, false)));
    div()
        .mt(r(0.875))
        .flex()
        .flex_wrap()
        .gap_x(r(1.375))
        .gap_y(r(0.5))
        .text_size(r(hand::either(0.8125, 0.75)))
        .text_color(c("txt2"))
        .child(item(square(div().bg(c("accent")), Fill::Full(c("accent"))), t("cleanup.legend.orb"), m.orb))
        .child(item(square(div().bg(greys()[0]), Fill::Half(c("txt3"))), t("cleanup.legend.oth"), m.oth))
        .child(item(square(div().bg(greys()[1]), Fill::Light(c("txt3"))), OS.into(), m.sys))
        .child(item(square(div().border_1().border_color(cream(0.3)), Fill::Dots(hand::tree())), t("cleanup.legend.free"), m.free))
        .when(swapped, |d| d.child(item(square(div().child(stripes(k, [0.8, 0.25], 2.0, dots, |d| d.rounded(r(0.2)))), Fill::Slash(k)), t("cleanup.legend.disk"), m.swap)))
}
