//! A share's history (Swift EnvHistoryView): who changed what, by day, newest first. A value stays masked until its eye is
//! pressed, and can't be shown at all while the streamer mode is on.

use crate::kit::{self, Kind, MARK, Orbit, Size, Step, btn, ic, r};
use crate::icons;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_env::kit::day_text;
use orbiterm_env::history::{Day, HistoryFilter, HistoryModel, HistoryRow, HistoryState, Value};
use orbiterm_env::types::EnvPerson;
use orbiterm_ui::{c, ca, mono, one_line, shape, tip};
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
        return quiet(div()).child(ic(icons::PERSON_OFF, 1.75, c("txt3"))).child(div().text_size(r(0.875)).text_color(c("txt2")).child(t("env.history.gone"))).into_any_element();
    }
    if !st.loaded {
        return div()
            .flex()
            .items_center()
            .justify_center()
            .gap(r(0.5))
            .py(r(2.5))
            .text_color(c("txt3"))
            .child(kit::spinner("history-spin", 0.875, c("txt3"), cx))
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
                .child(Orbit { letter, variant, width: 15.0, ember: true, ..Default::default() }.draw(cx).mb(r(1.25)))
                .child(div().flex().justify_center().text_size(r(1.375)).font_weight(FontWeight::BOLD).text_color(c("hi")).child(crate::track::tight(t("env.history.empty.title"), -0.02)))
                .child(div().max_w(r(26.0)).pt(r(0.5)).text_size(r(0.875)).line_height(relative(1.5)).text_color(c("txt2")).child(t("env.history.empty.text")))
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

fn timeline(m: &Model, st: &HistoryState, cx: &mut App) -> AnyElement {
    let mut out: Vec<AnyElement> = Vec::new();
    let mut before: Option<Day> = None;
    for (i, row) in st.rows.iter().enumerate() {
        if before != Some(row.day) {
            out.push(kit::section(day(row.day), None, false, true).pt(r(if before.is_none() { 0.25 } else { 1.25 })).pb(r(0.625)).px(r(0.25)).into_any_element());
            before = Some(row.day);
        }
        let last = st.rows.get(i + 1).is_none_or(|next| next.day != row.day);
        out.push(entry(m, st, i, row, last, cx));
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
        .border_color(kit::hair2())
        .bg(ca("deep", 0.42))
        .text_color(c("txt2"))
        .child(div().pt(r(0.1)).child(ic(icons::EYE_OFF, 0.9375, c("txt2"))))
        .child(div().flex_1().min_w_0().child(kit::rich(&line, vec![kit::strong(&t("env.history.streamer.title"), c("hi"))])))
}

/// What a line is about, when it isn't a value: its icon and colour.
fn system(row: &HistoryRow) -> Option<(&'static str, Hsla, bool)> {
    Some(match row.key {
        "joined" => (icons::PERSON_ADD, c("accent-soft"), false),
        "created" => (icons::SYNC, c("accent-soft"), false),
        "admin_on" | "admin_off" | "admin_off_self" => (icons::SHIELD, c("amber"), false),
        "invite_expired" => (icons::CLOCK, c("txt3"), true),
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
        kit::strong(&who(&row.actor), c("hi")),
        kit::strong(&who(&row.target), c("hi")),
        kit::name_tag(row.name.as_deref().unwrap_or_default(), false),
        kit::code(row.path.as_deref().unwrap_or_default(), c("txt2")),
    ];
    kit::rich(&tp(&row.text.key, &args), spans)
}

fn clock(at: Option<f64>, full: bool) -> String {
    use chrono::{Local, TimeZone, Timelike};
    let Some(d) = at.and_then(|at| Local.timestamp_opt(at as i64, 0).single()) else { return String::new() };
    let time = format!("{:02}:{:02}", d.hour(), d.minute());
    if !full {
        return time;
    }
    use chrono::Datelike;
    format!("{} {time}:{:02}", day(Day::Date { year: d.year(), month: d.month(), day: d.day() }), d.second())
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
            .border_color(if *faint { c("faint") } else { kit::hair2() })
            .bg(ca("deep", 0.5))
            .child(ic(svg, 0.9375, *color)),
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
    let question = row.confirming.then(|| {
        let (title, text) = if deleted { ("env.history.restore.title.deleted", "env.history.restore.text.deleted") } else { ("env.history.restore.title", "env.history.restore.text") };
        let id = row.id.clone();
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
        .draw(on(m, |m| m.confirm(None)), on(m, move |m| m.restore(&id)))
        .mt(r(0.5))
    });
    let (time, full) = (clock(row.at, false), clock(row.at, true));
    div()
        .relative()
        .flex()
        .gap(r(0.875))
        .py(r(0.625))
        .pl(r(0.25))
        .pr(r(0.5))
        .rounded(r(0.75))
        .when(row.restored, |d| d.bg(ca("accent", 0.22)))
        // The thread of a day: from under this line's face to the next one's.
        .when(!last, |d| {
            d.child(
                div()
                    .absolute()
                    .left(r(1.25))
                    .top(r(2.75))
                    .bottom(r(-0.625))
                    .w(px(1.0))
                    .bg(linear_gradient(180.0, linear_color_stop(kit::hair2(), 0.0), linear_color_stop(kit::hair2().opacity(0.0), 1.0))),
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
                        .child(div().flex_1().min_w_0().line_height(r(1.25)).text_color(if sys.is_some() { c("txt2") } else { c("txt") }).child(sentence(row)))
                        // On the first line of a sentence that wraps.
                        .child(div().id(("history-time", i)).flex_none().line_height(r(1.25)).text_size(r(0.75)).text_color(c("txt3")).when(!full.is_empty(), |d| d.aria_label(full.clone()).tooltip(tip(full))).child(time)),
                )
                .children(value)
                .children(question),
        )
        .into_any_element()
}

/// The value of a change: dots until the eye is pressed, then the old one struck through and the new.
fn value_box(m: &Model, st: &HistoryState, i: usize, row: &HistoryRow, v: &Value) -> Div {
    let shown = matches!(v, Value::Shown { .. });
    let masked = |n: usize| div().id(ElementId::Name(format!("history-mask-{i}-{n}").into())).role(Role::Label).aria_label(t("env.history.masked")).flex_none().font_family(mono()).text_size(r(0.625)).text_color(c("txt3")).child(crate::track::tight("\u{2022}".repeat(10), 0.3)).into_any_element();
    let word = |v: &Option<String>, old: bool| match v {
        Some(v) => one_line(v.replace(['\n', '\r'], "\u{21b5}"))
            .max_w(r(13.0))
            .font_family(mono())
            .text_size(r(0.75))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if old { c("txt3") } else { c("hi") })
            .when(old, |d| d.line_through())
            .into_any_element(),
        None => div().flex_none().text_size(r(0.75)).text_color(c("txt3")).child(t("env.history.notKept")).into_any_element(),
    };
    let (old, new) = match v {
        Value::Hidden { old, new } => (old.then(|| masked(0)), new.then(|| masked(1))),
        Value::Shown { old, new } => (old.as_ref().map(|v| word(v, true)), new.as_ref().map(|v| word(v, false))),
        _ => (None, None),
    };
    let arrow = (old.is_some() && new.is_some()).then(|| ic(icons::ARROW, 0.75, c("accent-soft")));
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
        .child(ic(if st.streamer { icons::LOCK } else if shown { icons::EYE_OFF } else { icons::EYE }, 0.875, if st.streamer { c("faint") } else { c("txt2") }))
        .when(!st.streamer, |d| {
            d.cursor(shape::pointer())
                .tab_index(0)
                .focus_visible(|s| s.bg(ca("accent", 0.3)))
                .hover(|s| s.bg(ca("accent", 0.16)))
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
        .pl(r(0.75))
        .pr(r(0.375))
        .rounded(r(0.5))
        .border_1()
        .border_color(orbiterm_ui::hair())
        .bg(ca("deep", 0.45))
        .children(old)
        .children(arrow)
        .children(new)
        .child(eye)
}
