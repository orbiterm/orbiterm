//! A question over the window: a title, a text and its buttons.

use super::{backdrop::BackdropExt, c, ca, em, mono};
use gpui::prelude::*;
use gpui::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Plain,
    /// What Enter does.
    Main,
    /// What Enter does, when it stops or deletes something.
    Danger,
}

type Answer = Box<dyn FnOnce(Option<usize>, &mut Window, &mut App)>;

struct Question {
    window: WindowId,
    title: String,
    text: String,
    buttons: Vec<(String, Kind)>,
    picked: usize,
    answer: Answer,
    focus: FocusHandle,
    /// Where the keyboard was.
    before: Option<FocusHandle>,
}

/// The questions waiting for an answer, the newest on top.
#[derive(Default)]
pub struct Questions(Vec<Question>);

struct Global_(Entity<Questions>);
impl Global for Global_ {}

pub fn init(cx: &mut App) {
    let questions = cx.new(|_| Questions::default());
    cx.set_global(Global_(questions));
}

/// Asks. `answer` gets the button's place, or None when the question was put away (Esc).
pub fn ask(
    title: impl Into<String>,
    text: impl Into<String>,
    buttons: Vec<(String, Kind)>,
    window: &mut Window,
    cx: &mut App,
    answer: impl FnOnce(Option<usize>, &mut Window, &mut App) + 'static,
) {
    let picked = buttons.iter().position(|b| b.1 != Kind::Plain).unwrap_or(0);
    ask_picking(title, text, buttons, picked, window, cx, answer)
}

/// `ask`, with the button Enter takes named (the one a system's own box takes by default).
pub fn ask_picking(
    title: impl Into<String>,
    text: impl Into<String>,
    buttons: Vec<(String, Kind)>,
    picked: usize,
    window: &mut Window,
    cx: &mut App,
    answer: impl FnOnce(Option<usize>, &mut Window, &mut App) + 'static,
) {
    let focus = cx.focus_handle();
    let question = Question {
        window: window.window_handle().window_id(),
        title: title.into(),
        text: text.into(),
        picked: picked.min(buttons.len().saturating_sub(1)),
        buttons,
        answer: Box::new(answer),
        before: window.focused(cx),
        focus: focus.clone(),
    };
    let all = cx.global::<Global_>().0.clone();
    all.update(cx, |q, cx| {
        q.0.push(question);
        cx.notify();
    });
    window.focus(&focus, cx);
    window.refresh();
}

/// Yes or no: `run` runs on yes.
pub fn confirm(title: impl Into<String>, text: impl Into<String>, yes: String, window: &mut Window, cx: &mut App, run: impl FnOnce(&mut Window, &mut App) + 'static) {
    let buttons = vec![(orbiterm_base::t("common.cancel"), Kind::Plain), (yes, Kind::Danger)];
    ask(title, text, buttons, window, cx, move |answer, window, cx| {
        if answer == Some(1) {
            run(window, cx);
        }
    });
}

/// Something to know, with nothing to choose.
pub fn say(title: impl Into<String>, text: impl Into<String>, window: &mut Window, cx: &mut App) {
    ask(title, text, vec![(orbiterm_base::t("common.ok"), Kind::Main)], window, cx, |_, _, _| {});
}

/// The question to draw over this window, if there is one.
pub fn layer(window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
    let all = cx.global::<Global_>().0.clone();
    let id = window.window_handle().window_id();
    let q = all.read(cx).0.iter().rfind(|q| q.window == id)?;
    let buttons = q.buttons.iter().enumerate().map(|(i, (label, kind))| {
        let all = all.clone();
        div()
            .id(("answer", i))
            .flex()
            .items_center()
            .h(em(2.2))
            .px(em(1.0))
            .rounded(em(0.4))
            .border_1()
            .cursor_pointer()
            .map(|d| match kind {
                Kind::Plain => d.border_color(ca("accent", 0.4)).text_color(c("txt")),
                Kind::Main => d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD),
                Kind::Danger => d.border_color(rgb(0xff5f57)).bg(rgb(0xff5f57)).text_color(rgb(0x1a0505)).font_weight(FontWeight::BOLD),
            })
            .when(i == q.picked && q.buttons.len() > 1, |d| d.shadow(vec![BoxShadow { color: c("accent-soft"), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(2.0), inset: false }]))
            .on_click(move |_, window, cx| finish(&all, id, Some(i), window, cx))
            .child(label.clone())
    });
    let keys = all.clone();
    Some(
        deferred(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(black().opacity(0.45))
                .font_family(mono())
                .child(
                    div()
                        .id("question")
                        .track_focus(&q.focus)
                        .key_context("Question")
                        .role(Role::AlertDialog)
                        .aria_label(q.title.clone())
                        .on_key_down(move |ev, window, cx| {
                            let by = match ev.keystroke.key.as_str() {
                                "escape" => return finish(&keys, id, None, window, cx),
                                "enter" | "space" => {
                                    let picked = keys.read(cx).0.iter().rfind(|q| q.window == id).map(|q| q.picked);
                                    return finish(&keys, id, picked, window, cx);
                                }
                                "left" => -1,
                                "tab" if ev.keystroke.modifiers.shift => -1,
                                "right" | "tab" => 1,
                                _ => return,
                            };
                            keys.update(cx, |all, cx| {
                                if let Some(q) = all.0.iter_mut().rfind(|q| q.window == id) {
                                    q.picked = (q.picked as isize + by).rem_euclid(q.buttons.len() as isize) as usize;
                                    cx.notify();
                                }
                            });
                            window.refresh();
                            cx.stop_propagation();
                        })
                        .w(px(420.0))
                        .max_w(relative(0.9))
                        .px(px(20.0))
                        .pt(px(18.0))
                        .pb(px(14.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(ca("accent", 0.55))
                        .bg(ca("surface", 0.8))
                        .shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.25)).blur_radius(px(24.0)), BoxShadow::new(px(0.0), px(20.0), black().opacity(0.6)).blur_radius(px(60.0))])
                        .child(div().mb(px(6.0)).text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(em(1.1)).child(q.title.clone()))
                        .when(!q.text.is_empty(), |d| d.child(div().text_color(ca("txt", 0.85)).child(q.text.clone())))
                        .child(div().mt(px(14.0)).flex().flex_wrap().justify_end().gap(px(8.0)).children(buttons))
                        .backdrop(16.0, 1.4, px(10.0)),
                )
                .backdrop(3.0, 1.0, px(0.0)),
        )
        .with_priority(3),
    )
}

fn finish(all: &Entity<Questions>, id: WindowId, answer: Option<usize>, window: &mut Window, cx: &mut App) {
    let question = all.update(cx, |all, cx| {
        cx.notify();
        let at = all.0.iter().rposition(|q| q.window == id)?;
        Some(all.0.remove(at))
    });
    let Some(q) = question else { return };
    if let Some(before) = q.before {
        window.focus(&before, cx);
    }
    window.refresh();
    (q.answer)(answer, window, cx);
}
