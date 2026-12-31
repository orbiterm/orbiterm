//! A question: a title, a text and its buttons. In the system's own box where today's app asks with one (`system`), else over the
//! window, drawn as its pages draw it.

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac as native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as native;

use super::scope::{self, cpx};
use super::hand::{self, Looks};
use super::{backdrop::BackdropExt, c, ca, ease, em, mono, shape, system::may_show};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use std::time::Instant;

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
    /// The keyboard went over its buttons: the picked one shows it (`:focus-visible`).
    keyed: bool,
    opened: Instant,
    answer: Answer,
    focus: FocusHandle,
    /// Where the keyboard was.
    before: Option<FocusHandle>,
}

/// The questions waiting for an answer, the newest on top.
#[derive(Default)]
pub struct Questions {
    drawn: Vec<Question>,
    /// The windows the system's boxes hang on; None: it stands before the whole app.
    boxes: Vec<Option<WindowId>>,
}

struct Global_(Entity<Questions>);
impl Global for Global_ {}

pub fn init(cx: &mut App) {
    let questions = cx.new(|_| Questions::default());
    // The keys are the question's, whatever took the keyboard under it meanwhile (a file that opened, Settings by its shortcut), and before
    // the shortcuts: Tab would go on to the page under it.
    let all = questions.clone();
    cx.intercept_keystrokes(move |ev, window, cx| {
        let id = window.window_handle().window_id();
        let Some((focus, picked)) = all.read(cx).drawn.iter().rfind(|q| q.window == id).map(|q| (q.focus.clone(), q.picked)) else { return };
        let away = !focus.is_focused(window);
        if away {
            // They go back to what had them last, not to what had them when the question came.
            if let Some(had) = window.focused(cx) {
                all.update(cx, |all, _| {
                    if let Some(q) = all.drawn.iter_mut().rfind(|q| q.window == id) {
                        q.before = Some(had);
                    }
                });
            }
            window.focus(&focus, cx);
        }
        let held = ev.keystroke.modifiers;
        let by = match ev.keystroke.key.as_str() {
            _ if held.platform || held.control || held.alt => 0,
            "escape" => {
                cx.stop_propagation();
                return finish(&all, id, None, window, cx);
            }
            "enter" | "space" => {
                cx.stop_propagation();
                return finish(&all, id, Some(picked), window, cx);
            }
            "left" => -1,
            "tab" if held.shift => -1,
            "right" | "tab" => 1,
            _ => 0,
        };
        if by != 0 {
            all.update(cx, |all, cx| {
                if let Some(q) = all.drawn.iter_mut().rfind(|q| q.window == id) {
                    q.picked = (q.picked as isize + by).rem_euclid(q.buttons.len().max(1) as isize) as usize;
                    q.keyed = true;
                    cx.notify();
                }
            });
            window.refresh();
        }
        if away || by != 0 {
            cx.stop_propagation();
        }
    })
    .detach();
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
        keyed: false,
        opened: Instant::now(),
        answer: Box::new(answer),
        before: window.focused(cx),
        focus: focus.clone(),
    };
    let all = cx.global::<Global_>().0.clone();
    all.update(cx, |q, cx| {
        q.drawn.push(question);
        cx.notify();
    });
    window.focus(&focus, cx);
    window.refresh();
}

/// Yes or no: `run` runs on yes.
pub fn confirm(title: impl Into<String>, text: impl Into<String>, yes: String, window: &mut Window, cx: &mut App, run: impl FnOnce(&mut Window, &mut App) + 'static) {
    ask(title, text, yes_no(yes), window, cx, on_yes(run));
}

fn yes_no(yes: String) -> Vec<(String, Kind)> {
    vec![(t("common.cancel"), Kind::Plain), (yes, Kind::Danger)]
}

fn on_yes(run: impl FnOnce(&mut Window, &mut App) + 'static) -> impl FnOnce(Option<usize>, &mut Window, &mut App) + 'static {
    move |answer, window, cx| {
        if answer == Some(1) {
            run(window, cx);
        }
    }
}

/// Something to know, with nothing to choose.
pub fn say(title: impl Into<String>, text: impl Into<String>, window: &mut Window, cx: &mut App) {
    ask(title, text, vec![(t("common.ok"), Kind::Main)], window, cx, |_, _, _| {});
}

/// The system's box: AppKit's style and Windows' sign.
#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Warning,
    Info,
    /// An alert nobody gave a style, which is a warning on the Mac; the i on Windows.
    Plain,
}

/// A question in the system's own box, asked like a drawn one: `ask::system(Look::Warning).confirm(…)`. A hidden run draws it.
pub fn system(look: Look) -> System {
    System { look, sheet: false, careful: false, red: false, free: false, mac_only: false }
}

pub struct System {
    look: Look,
    sheet: bool,
    careful: bool,
    red: bool,
    free: bool,
    mac_only: bool,
}

/// What the system's box shows. Its buttons begin with the one the Mac puts first (at the right, on top) and gives Return.
struct Asked {
    look: Look,
    title: String,
    text: String,
    buttons: Vec<String>,
    /// Windows': the one Enter takes.
    #[cfg_attr(not(windows), allow(dead_code))]
    enter: usize,
    #[cfg_attr(windows, allow(dead_code))]
    esc: Option<usize>,
    #[cfg_attr(windows, allow(dead_code))]
    sheet: bool,
    #[cfg_attr(windows, allow(dead_code))]
    red: bool,
    #[cfg_attr(not(windows), allow(dead_code))]
    free: bool,
}

impl System {
    /// The Mac's hangs on the window; else it stands before the whole app.
    pub fn sheet(mut self) -> System {
        self.sheet = true;
        self
    }

    /// Enter takes Cancel on Windows.
    pub fn careful(mut self) -> System {
        self.careful = true;
        self
    }

    /// The Mac's marks the first button as one that destroys.
    pub fn red(mut self) -> System {
        self.red = true;
        self
    }

    /// Windows' belongs to no window.
    pub fn free(mut self) -> System {
        self.free = true;
        self
    }

    /// Windows' page draws this one itself.
    pub fn mac_only(mut self) -> System {
        self.mac_only = true;
        self
    }

    /// `ask`. A drawn box has its main button at the right end, the system's list begins with it: such a row is turned round.
    pub fn ask(
        self,
        title: impl Into<String>,
        text: impl Into<String>,
        buttons: Vec<(String, Kind)>,
        window: &mut Window,
        cx: &mut App,
        answer: impl FnOnce(Option<usize>, &mut Window, &mut App) + 'static,
    ) {
        let turned = buttons.len() > 1 && buttons.last().is_some_and(|b| b.1 != Kind::Plain);
        let cancel = buttons.iter().position(|b| b.0 == t("common.cancel"));
        let mut enter = if turned { buttons.len() - 1 } else { buttons.iter().position(|b| b.1 != Kind::Plain).unwrap_or(0) };
        if cfg!(windows) && self.careful {
            enter = cancel.unwrap_or(enter);
        }
        if !may_show() || (cfg!(windows) && self.mac_only) {
            return ask_picking(title, text, buttons, enter, window, cx, answer);
        }
        let mut order: Vec<usize> = (0..buttons.len()).collect();
        if turned {
            order.reverse();
        }
        let place = |button: usize| order.iter().position(|o| *o == button);
        let asked = Asked {
            look: self.look,
            title: title.into(),
            text: text.into(),
            enter: place(enter).unwrap_or(0),
            esc: cancel.and_then(place),
            sheet: self.sheet,
            red: self.red,
            free: self.free,
            buttons: order.iter().map(|i| buttons[*i].0.clone()).collect(),
        };
        // The Mac's free box holds the whole app; a sheet and Windows' their window.
        let holds = (cfg!(windows) || self.sheet).then(|| window.window_handle().window_id());
        let all = cx.global::<Global_>().0.clone();
        all.update(cx, |q, _| q.boxes.push(holds));
        let (tell, told) = async_channel::bounded(1);
        native::show(asked, window, tell);
        window
            .spawn(cx, async move |cx| {
                let picked = told.recv().await.ok().flatten().and_then(|n| order.get(n).copied());
                all.update(cx, |q, _| {
                    if let Some(i) = q.boxes.iter().position(|b| *b == holds) {
                        q.boxes.remove(i);
                    }
                });
                // An error: the window closed while the box was open.
                let _ = cx.update(|window, cx| answer(picked, window, cx));
            })
            .detach();
    }

    /// `confirm`.
    pub fn confirm(self, title: impl Into<String>, text: impl Into<String>, yes: String, window: &mut Window, cx: &mut App, run: impl FnOnce(&mut Window, &mut App) + 'static) {
        self.ask(title, text, yes_no(yes), window, cx, on_yes(run));
    }

    /// `say`.
    pub fn say(self, title: impl Into<String>, text: impl Into<String>, window: &mut Window, cx: &mut App) {
        self.ask(title, text, vec![(t("common.ok"), Kind::Main)], window, cx, |_, _, _| {});
    }
}

/// A question waits for its answer over this window, drawn or the system's.
pub fn is_open(window: &Window, cx: &App) -> bool {
    let id = window.window_handle().window_id();
    let all = cx.global::<Global_>().0.read(cx);
    all.drawn.iter().any(|q| q.window == id) || all.boxes.iter().any(|b| b.is_none_or(|b| b == id))
}

/// The question to draw over this window, if there is one.
pub fn layer(window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
    let all = cx.global::<Global_>().0.clone();
    let id = window.window_handle().window_id();
    let q = all.read(cx).drawn.iter().rfind(|q| q.window == id)?;
    let buttons = q.buttons.iter().enumerate().map(|(i, (label, kind))| {
        let all = all.clone();
        div()
            .id(("answer", i))
            .role(Role::Button)
            .aria_label(label.clone())
            .when(i == q.picked, |d| d.aria_active_descendant())
            .relative()
            .flex()
            .items_center()
            .h(cpx(26.0))
            .px(cpx(12.0))
            .rounded(cpx(5.0))
            .border_1()
            .cursor(shape::pointer())
            .map(|d| match kind {
                _ if hand::own() => {
                    let d = d.border_color(transparent_black()).font_weight(FontWeight::BOLD);
                    let d = if *kind == Kind::Main { d.as_main_key() } else { d.text_color(if *kind == Kind::Danger { c("red") } else { c("txt2") }).as_key() };
                    let main = *kind == Kind::Main;
                    d.hover(move |s| if main { s.as_main_key_over() } else { s.as_key_over() })
                }
                Kind::Plain => d.border_color(hand::rim(0.4)).text_color(c("txt")).hover(|d| d.border_color(c("accent-soft"))),
                Kind::Main => d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD).hover(|d| d.bg(c("accent-soft"))),
                Kind::Danger => d.border_color(rgb(0xff5f57)).bg(rgb(0xff5f57)).text_color(rgb(0x1a0505)).font_weight(FontWeight::BOLD).hover(|d| d.bg(rgb(0xff7a73))),
            })
            .when(i == q.picked && q.keyed, |d| d.child(div().absolute().inset(px(-4.0)).rounded(cpx(8.0)).border_2().border_color(c("accent-soft"))))
            .on_click(move |_, window, cx| finish(&all, id, Some(i), window, cx))
            .child(label.clone())
    });
    let outside = all.clone();
    let body = div()
        .text_size(em(1.0))
        .line_height(relative(1.5))
        .child(div().mb(cpx(6.0)).truncate().text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD).text_size(em(1.1)).child(q.title.clone()))
        .when(!q.text.is_empty(), |d| d.child(div().mb(cpx(14.0)).text_color(ca("txt", 0.85)).child(q.text.clone())))
        .child(div().flex().flex_wrap().justify_end().gap(cpx(8.0)).children(buttons));
    let come = if cx.reduce_motion() { 1.0 } else { (q.opened.elapsed().as_secs_f32() / 0.15).min(1.0) };
    if come < 1.0 {
        window.request_animation_frame();
    }
    Some(
        deferred(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| finish(&outside, id, None, window, cx))
                .flex()
                .items_center()
                .justify_center()
                .bg(hand::dimmed(black().opacity(0.45)))
                .children(hand::veil())
                .font_family(mono())
                .opacity(ease::ease_out(come))
                .child(
                    div()
                        .id("question")
                        .occlude()
                        .track_focus(&q.focus)
                        .key_context("Question")
                        .role(Role::AlertDialog)
                        .aria_label(q.title.clone())
                        .when(!q.text.is_empty(), |d| d.aria_description(q.text.clone()))
                        .w(cpx(420.0))
                        .max_w(relative(0.9))
                        .px(cpx(20.0))
                        .pt(cpx(18.0))
                        .pb(cpx(14.0))
                        .rounded(cpx(10.0))
                        .border_1()
                        .border_color(hand::rim(0.55))
                        .bg(ca("surface", 0.8))
                        .as_float()
                        .shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.25)).blur_radius(px(24.0)), BoxShadow::new(px(0.0), px(20.0), black().opacity(0.6)).blur_radius(px(60.0))])
                        .child(scope::dialog(body))
                        .backdrop(16.0, 1.4, cpx(10.0)),
                )
                .backdrop(3.0, 1.0, px(0.0)),
        )
        .with_priority(3),
    )
}

fn finish(all: &Entity<Questions>, id: WindowId, answer: Option<usize>, window: &mut Window, cx: &mut App) {
    let question = all.update(cx, |all, cx| {
        cx.notify();
        let at = all.drawn.iter().rposition(|q| q.window == id)?;
        Some(all.drawn.remove(at))
    });
    let Some(q) = question else { return };
    if let Some(before) = q.before {
        window.focus(&before, cx);
    }
    window.refresh();
    (q.answer)(answer, window, cx);
}
