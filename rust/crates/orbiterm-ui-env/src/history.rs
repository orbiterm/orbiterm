//! A share's history (Swift EnvHistoryView): who changed what, by day, newest first. A value stays masked until its eye is
//! pressed, and can't be shown at all while the streamer mode is on.

use crate::kit::{self, Kind, Lap, MARK, Move, Orbit, Size, Step, btn, ic, os, r};
use crate::icons;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputState};
use orbiterm_base::{t, tp};
use orbiterm_env::kit::day_text;
use orbiterm_env::history::{Day, HistoryFilter, HistoryModel, HistoryRow, HistoryState, Value};
use orbiterm_env::types::EnvPerson;
use orbiterm_ui::hand;
use orbiterm_ui::pinned::pinned;
use orbiterm_ui::{c, ca, mix, shape, sysmono as mono, tip};
use std::sync::Arc;

type Model = Arc<HistoryModel>;

fn on(m: &Model, f: impl Fn(&Model) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let m = m.clone();
    move |_, _, _| f(&m)
}

/// "All | Variables | People", when there is something to choose from.
pub(crate) fn filter(m: &Model) -> Option<AnyElement> {
    let st = m.state();
    if st.gone || st.empty {
        return None;
    }
    let all = vec![
        (HistoryFilter::All, t("env.history.filter.all"), None),
        (HistoryFilter::Variables, t("env.history.filter.variables"), None),
        (HistoryFilter::People, t("env.history.filter.people"), None),
    ];
    let m = m.clone();
    Some(kit::segments("history-filter", t("env.history.filter.a11y"), &st.filter, all, true, false, move |f, _, _| m.set_filter(*f)).into_any_element())
}

pub(crate) fn pane(m: &Model, letter: &str, variant: usize, cx: &mut App) -> AnyElement {
    let st = m.state();
    let quiet = |d: Div| d.flex().flex_col().items_center().gap(r(0.625)).py(r(2.5)).text_center();
    if st.gone {
        return quiet(div()).child(ic(icons::PERSON_OFF, os(1.5, 1.75), c("txt3"))).child(div().text_size(r(0.875)).text_color(c("txt2")).child(t("env.history.gone"))).into_any_element();
    }
    if !st.loaded {
        return div()
            .flex()
            .items_center()
            .justify_center()
            .gap(r(0.5))
            .py(r(2.5))
            .text_color(c("txt3"))
            .child(kit::spinner(0.875, c("txt3")))
            .child(t("env.history.loading"))
            .into_any_element();
    }
    if st.empty {
        return match &st.error {
            Some(e) => div()
                .flex()
                .items_center()
                .justify_center()
                .gap(r(0.75))
                .py(r(2.0))
                .child(kit::trouble(e.render()).text_size(r(0.8125)))
                .child(btn("history-retry", t("env.kit.retry"), Kind::Danger, Size::Xs).click(on(m, |m| m.refresh())))
                .into_any_element(),
            None => quiet(div())
                .gap(px(0.0))
                .child(Orbit { letter, variant, width: 15.0, ember: Lap::Slow, ..Default::default() }.draw().mb(r(1.25)))
                .child(div().flex().justify_center().child(kit::title(t("env.history.empty.title"), 1.375, 1.125)))
                .child(kit::spread(div(), 0.875, 17.0, 0.3, 1.5).max_w(r(26.0)).pt(r(0.5)).text_color(c("txt2")).child(t("env.history.empty.text")))
                .into_any_element(),
        };
    }
    timeline(m, &st, cx)
}

fn day(d: Day) -> String {
    match d {
        Day::Today => t("env.history.today"),
        Day::Yesterday => t("env.history.yesterday"),
        Day::Date { year, month, day } => day_text(day, month, Some(year)),
        Day::Unknown => String::new(),
    }
}

/// A day's title, which stays at the top while its lines go by under it, in the window's colour there.
fn day_head(title: Day, first: bool) -> Div {
    let ground = mix(kit::win_top(), kit::win_bottom(), 0.6);
    kit::section(day(title), None, false, true)
        .pt(r(if first { 0.25 } else { 1.25 }))
        .pb(r(0.625))
        .px(r(0.25))
        .bg(if hand::own() { ground.into() } else { linear_gradient(180.0, linear_color_stop(ground, 0.7), linear_color_stop(ground.opacity(0.0), 1.0)) })
}

/// The thread between two lines of a day where it is drawn in characters.
fn thread() -> Canvas<()> {
    hand::drawn(|b, one, put| {
        let (step, dash) = ((16.0 * one).round(), (14.0 * one).round());
        let mut y = 0.0;
        while y < b.height {
            put(0.0, y, b.width, dash.min(b.height - y), hand::tree().into());
            y += step;
        }
    })
}

fn timeline(m: &Model, st: &HistoryState, cx: &mut App) -> AnyElement {
    let mut out: Vec<Div> = Vec::new();
    let mut lines: Vec<AnyElement> = Vec::new();
    for (i, row) in st.rows.iter().enumerate() {
        let last = st.rows.get(i + 1).is_none_or(|next| next.day != row.day);
        lines.push(entry(m, st, i, row, last, cx));
        if last {
            let (title, first) = (row.day, out.is_empty());
            out.push(pinned(day_head(title, first).invisible(), day_head(title, first), std::mem::take(&mut lines)));
        }
    }
    let older = if st.loading { Step::Busy } else { Step::Idle };
    div()
        .when(st.streamer, |d| d.child(streamer_band()))
        .children(out)
        .when(st.empty_for_filter, |d| d.child(div().py(r(1.5)).text_center().text_color(c("txt3")).child(t("env.history.filter.none"))))
        .children(st.error.as_ref().map(|e| div().flex().justify_center().pt(r(1.0)).child(kit::trouble(e.render()))))
        .when(st.more, |d| {
            d.child(div().flex().justify_center().pt(r(1.0)).child(btn("history-older", t("env.history.older"), Kind::Second, Size::Sm).step(older, t("env.history.loading")).click(on(m, |m| m.older()))))
        })
        .into_any_element()
}

/// Streamer mode: why nothing can be shown.
fn streamer_band() -> Div {
    let line = format!("{} {}", MARK[0], t("env.history.streamer.text"));
    div()
        .flex()
        .gap(r(0.625))
        .mb(r(1.0))
        .py(r(0.625))
        .px(r(0.875))
        .rounded(r(0.75))
        .border_1()
        .map(|d| if hand::own() { d.relative().border_color(transparent_black()).child(kit::dashes(1.0, None, kit::hair2(), [3.0, 3.0])) } else { d.border_color(kit::hair2()).bg(ca("deep", 0.42)) })
        .text_color(c("txt2"))
        .child(div().pt(r(0.1)).child(ic(icons::EYE_OFF, os(0.8125, 0.9375), c("txt2"))))
        .child(div().flex_1().min_w_0().child(kit::rich(&line, vec![kit::strong(&t("env.history.streamer.title"), hand::heading(c("hi")))])))
}

/// What a line is about, when it isn't a value: its icon and colour.
fn system(row: &HistoryRow) -> Option<(&'static str, Hsla, bool)> {
    Some(match row.key {
        "joined" => (icons::PERSON_ADD, c(hand::either("accent-soft", "accent")), false),
        "created" => (icons::SYNC, c("accent-soft"), false),
        "admin_on" | "admin_off" | "admin_off_self" => (icons::SHIELD, c("amber"), false),
        "invite_expired" => (icons::HOURGLASS, c("txt3"), true),
        // On the Mac these have the face of who did it.
        "invite_cancelled" if cfg!(windows) => (icons::HOURGLASS, c("txt3"), true),
        "declined" if cfg!(windows) => (icons::CROSS, c("txt3"), true),
        "removed" if cfg!(windows) => (icons::PERSON_OFF, c("txt3"), true),
        "left" if cfg!(windows) => (icons::DOOR, c("txt3"), true),
        "invited" => (icons::MAIL, c("txt2"), false),
        "file_added" => (icons::DOC_IN, c("txt2"), false),
        "file_removed" => (icons::DOC, c("txt2"), false),
        k if !k.starts_with("var_") && row.actor.is_none() => (icons::PERSON_OFF, c("txt3"), true),
        _ => return None,
    })
}

/// The sentence of a line: its people strong, its file in the code font, its variable as a tag.
fn sentence(row: &HistoryRow) -> kit::Rich {
    let who = |p: &Option<EnvPerson>| p.as_ref().map_or_else(|| t("env.history.deleted"), |p| p.name.clone());
    let args: Vec<(&str, &str)> = row
        .text
        .args
        .iter()
        .map(|(k, v)| {
            let mark = match k.as_str() {
                "actor" => MARK[0],
                "target" => MARK[1],
                "name" => MARK[2],
                "path" => MARK[3],
                _ => v.as_str(),
            };
            (k.as_str(), mark)
        })
        .collect();
    let spans = vec![
        kit::strong(&who(&row.actor), kit::name_ink()),
        kit::strong(&who(&row.target), kit::name_ink()),
        kit::name_tag_history(row.name.as_deref().unwrap_or_default()),
        kit::code_medium(row.path.as_deref().unwrap_or_default(), hand::either(c("txt2"), c("sky"))),
    ];
    kit::rich(&tp(&row.text.key, &args), spans)
}

fn clock(at: Option<f64>, full: bool) -> String {
    use chrono::{Datelike, Local, TimeZone};
    let Some(d) = at.and_then(|at| Local.timestamp_opt(at as i64, 0).single()) else { return String::new() };
    if !full {
        return orbiterm_env::kit::time_text(&d, false);
    }
    format!("{} {}", day(Day::Date { year: d.year(), month: d.month(), day: d.day() }), orbiterm_env::kit::time_text(&d, true))
}

fn entry(m: &Model, st: &HistoryState, i: usize, row: &HistoryRow, last: bool, cx: &mut App) -> AnyElement {
    let sys = system(row);
    let art = match &sys {
        Some((svg, color, faint)) => div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(r(2.0))
            .rounded_full()
            .border_1()
            .map(|d| if hand::own() { d.border_color(orbiterm_ui::hair()) } else { d.border_color(if *faint { c("faint") } else { kit::hair2() }).bg(ca("deep", 0.5)) })
            .child(ic(svg, os(0.8125, 0.9375), *color)),
        None => {
            let gone = || EnvPerson { id: "gone".into(), name: t("env.history.deleted"), tag: None, avatar: None };
            kit::face(&row.actor.clone().unwrap_or_else(gone), 2.0, cx)
        }
    };
    let deleted = row.key == "var_deleted";
    let restore = row.restorable.then(|| {
        let id = row.id.clone();
        btn(("history-restore", i), t("env.history.restore"), Kind::Second, Size::Xs)
            .icon(icons::UNDO)
            .help(t(if deleted { "env.history.restore.help.deleted" } else { "env.history.restore.help" }))
            .click(on(m, move |m| m.confirm(Some(&id))))
    });
    let value = match &row.value {
        Value::None => None,
        Value::NotKept => Some(div().pt(r(0.375)).text_size(r(0.75)).text_color(c("txt3")).child(t("env.history.notKept"))),
        v => Some(div().flex().flex_wrap().items_center().gap(r(0.5)).pt(r(0.4375)).child(value_box(m, st, i, row, v)).children(restore)),
    };
    let ask = row.confirming.then(|| {
        let (title, text) = if deleted { ("env.history.restore.title.deleted", "env.history.restore.text.deleted") } else { ("env.history.restore.title", "env.history.restore.text") };
        kit::Confirm {
            id: i,
            icon: icons::UNDO,
            title: tp(title, &[("name", row.name.as_deref().unwrap_or_default())]),
            text: t(text),
            button: t("env.history.restore"),
            warm: true,
            busy: None,
            error: None,
        }
    });
    // On the Mac a line that can be restored keeps the room above its question.
    let question = (row.restorable && (cfg!(target_os = "macos") || ask.is_some())).then(|| {
        let id = row.id.clone();
        div().pt(r(0.5)).child(kit::asking(ElementId::Name(format!("history-ask-{id}").into()), ask, |d| d, on(m, |m| m.confirm(None)), on(m, move |m| m.restore(&id))))
    });
    let (time, full) = (clock(row.at, false), clock(row.at, true));
    // On the Mac a line is as high as its letters.
    let high = r(os(1.0, 1.25));
    // The Mac washes what was just brought back in the accent, and that fades.
    let wash = (cfg!(target_os = "macos") && row.restored).then(|| {
        let color = hand::either(ca("accent", 0.22), hand::pick(0.0));
        // In the two themes it stands until it goes at once.
        let there = |k: f32| if hand::own() { f32::from(u8::from(k > 0.05)) } else { k };
        kit::moving(ElementId::Name(format!("history-wash-{}", row.id).into()), 0.0, Move::Out(1.2), move |k, _| div().absolute().inset_0().rounded(r(0.75)).bg(color.opacity(there(k))).into_any_element()).from(1.0, 0.0)
    });
    div()
        .relative()
        .flex()
        .gap(r(0.875))
        .py(r(0.625))
        .pl(r(0.25))
        .pr(r(0.5))
        .rounded(r(0.75))
        .children(wash)
        // The thread of a day: from under this line's face to the next one's.
        .when(!last, |d| {
            d.child(
                div()
                    .absolute()
                    .left(r(1.25))
                    .top(r(2.75))
                    .bottom(r(-0.625))
                    .w(px(1.0))
                    .map(|d| if hand::own() { d.child(thread().size_full()) } else { d.bg(linear_gradient(180.0, linear_color_stop(kit::hair2(), 0.0), linear_color_stop(kit::hair2().opacity(0.0), 1.0))) }),
            )
        })
        .child(art)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .gap(r(0.75))
                        .pt(r(0.25))
                        .child(div().flex_1().min_w_0().line_height(high).text_color(if sys.is_some() || hand::own() { c("txt2") } else { c("txt") }).child(sentence(row)))
                        // On the first line of a sentence that wraps.
                        .child(div().id(("history-time", i)).flex_none().line_height(high).text_size(r(0.75)).text_color(c("txt3")).when(!full.is_empty(), |d| d.aria_label(full.clone()).tooltip(tip(full))).child(time)),
                )
                .children(value)
                .children(question),
        )
        .into_any_element()
}

/// The value of a change: dots until the eye is pressed, then the old one struck through and the new.
fn value_box(m: &Model, st: &HistoryState, i: usize, row: &HistoryRow, v: &Value) -> Div {
    let shown = matches!(v, Value::Shown { .. });
    let masked = |n: usize| div().id(ElementId::Name(format!("history-mask-{i}-{n}").into())).role(Role::Label).aria_label(t("env.history.masked")).flex_none().font_family(mono()).text_size(r(0.625)).text_color(c("txt3")).child(crate::track::tight("\u{2022}".repeat(10), hand::either(0.3, 0.0))).into_any_element();
    let word = |v: &Option<String>, old: bool| match v {
        Some(v) => Plain { id: format!("history-value-{}-{old}", row.id).into(), text: v.replace(['\n', '\r'], "\u{21b5}").into(), old }.into_any_element(),
        None => div().flex_none().text_size(r(0.75)).text_color(c("txt3")).child(t("env.history.notKept")).into_any_element(),
    };
    let (old, new) = match v {
        Value::Hidden { old, new } => (old.then(|| masked(0)), new.then(|| masked(1))),
        Value::Shown { old, new } => (old.as_ref().map(|v| word(v, true)), new.as_ref().map(|v| word(v, false))),
        _ => (None, None),
    };
    let arrow = (old.is_some() && new.is_some()).then(|| {
        let color = hand::either(c("accent-soft"), c("txt3"));
        if cfg!(windows) || hand::own() { ic(icons::ARROW, 0.75, color).into_any_element() } else { div().flex_none().font_family(mono()).font_weight(FontWeight::MEDIUM).text_size(r(0.75)).text_color(color).child("\u{2192}").into_any_element() }
    });
    let help = t(if st.streamer { "env.history.streamer" } else if shown { "env.history.hide" } else { "env.history.show" });
    let id = row.id.clone();
    let eye = div()
        .id(("history-eye", i))
        .role(Role::Button)
        .aria_label(help.clone())
        .tooltip(tip(help))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(1.5))
        .rounded(r(0.375))
        .map(|d| {
            let sign = if st.streamer { icons::LOCK } else if shown { icons::EYE_OFF } else { icons::EYE };
            // In the two themes the sign takes the colour of what it stands in, which the pointer changes.
            if hand::own() { d.text_color(if st.streamer { c("dim2") } else { c("txt2") }).child(orbiterm_ui::picture(sign).size(r(0.75))) } else { d.child(ic(sign, os(0.75, 0.875), if st.streamer { c("faint") } else { c("txt2") })) }
        })
        .when(!st.streamer, |d| {
            d.cursor(shape::pointer())
                .tab_index(0)
                .focus_visible(|s| s.bg(hand::touch(0.3)))
                .hover(|s| if hand::own() { s.text_color(hand::on()) } else { s.bg(hand::touch(0.16)) })
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(on(m, move |m| m.toggle(&id)))
        });
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.5))
        .h(r(1.875))
        .max_w(r(32.0))
        .when(!hand::own(), |d| d.pl(r(0.75)).pr(r(0.375)).rounded(r(0.5)).border_1().border_color(orbiterm_ui::hair()).bg(ca("deep", 0.45)))
        .child({
            // What comes to light is faint at first; on the Mac the dots too.
            let id = ElementId::Name(format!("history-light-{}", row.id).into());
            let words = div().flex().items_center().gap(r(0.5)).children(old).children(arrow).children(new);
            kit::anew(id, shown, Move::Out(0.2), move |k, _| words.when(k < 1.0 && (shown || cfg!(target_os = "macos")), |d| d.opacity(0.3 + 0.7 * k)).into_any_element())
        })
        .child(eye)
}

/// A shown value: it can be selected and copied, not changed. One that is too long ends in "…" until the keyboard is in it.
#[derive(IntoElement)]
struct Plain {
    id: SharedString,
    text: SharedString,
    old: bool,
}

impl RenderOnce for Plain {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = self.text.clone();
        let state = window.use_keyed_state(ElementId::Name(self.id), cx, |window, cx| {
            let mut s = InputState::new(window, cx).default_value(text);
            s.set_readonly(true, cx);
            s
        });
        let color = if hand::own() { c(if self.old { "red" } else { "green" }) } else if self.old { c("txt3") } else { c("hi") };
        let (size, room) = (r(0.75).to_pixels(window.rem_size()), r(13.0).to_pixels(window.rem_size()));
        let weight = FontWeight::MEDIUM;
        let run = TextRun { len: self.text.len(), font: Font { weight, ..font(mono()) }, color, background_color: None, underline: None, strikethrough: None };
        let width = window.text_system().shape_line(self.text, size, &[run], None).width + px(2.0);
        let cut = width > room && !state.focus_handle(cx).is_focused(window);
        div()
            .relative()
            .flex_none()
            .w(width.min(room))
            .overflow_hidden()
            .font_family(mono())
            .text_size(size)
            .font_weight(weight)
            .text_color(color)
            .child(Input::new(&state))
            .when(cut, |d| d.child(div().absolute().right_0().top_0().bottom_0().flex().items_center().bg(hand::either(mix(kit::win_bottom(), c("deep"), 0.45), kit::win_bottom())).child("\u{2026}")))
            .when(self.old, |d| d.child(div().absolute().left_0().right_0().top(relative(0.52)).h(px(1.0)).bg(ca("red", hand::either(0.6, 1.0)))))
    }
}
