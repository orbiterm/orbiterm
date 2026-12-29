//! The slim bar of a terminal in a split (Panes.swift, PaneTitleBar).
use super::figures::{context, counts};
use super::signs::{self, Sign};
use super::{Facts, act, env_facts, keyed, pin, status_color};
use crate::ui::scope::cpx;
use crate::ui::{self, c, ca, fmt, one_line};
use crate::workspace::{PaneDrag, Workspace, dragged};
use crate::{accounts, worktrees};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_model::shortcuts::Shortcuts;
use orbiterm_model::streamer;
use std::time::Duration;

pub fn bar(f: &Facts, starred: bool, rename: Option<AnyElement>, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let id = f.id;
    let ink = c(if f.focused { "accent-soft" } else { "dim" });
    let title = if streamer::on() { streamer::fake(if f.brief.is_some() { "title" } else { "project" }, &f.title) } else { f.title.clone() };
    let chips = [worktrees::chip(f, true, cx), accounts::chip(f, true, cx)].map(|c| c.filter(|_| f.width > 34.0));
    let drag = PaneDrag(id, title.clone().into());
    div()
        .id("bar")
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .h(cpx(20.0))
        .pl(cpx(7.0))
        .pr(cpx(3.0))
        .rounded(cpx(4.0))
        .border(cpx(1.0))
        .border_color(ca("accent", if f.focused { 0.6 } else { 0.18 }))
        .bg(if f.focused { ca("accent", 0.16) } else { black().opacity(0.28) })
        .font_family(ui::sysmono())
        .text_size(cpx(10.5))
        .text_color(ink)
        .on_click(cx.listener(move |w, ev: &ClickEvent, window, cx| {
            w.focus_pane(id, window, cx);
            if ev.click_count() == 2 {
                w.start_rename(id, false, window, cx);
            }
        }))
        .on_mouse_down(MouseButton::Right, cx.listener(move |w, ev: &MouseDownEvent, window, cx| w.pane_menu(id, ev.position, window, cx)))
        .on_drag(drag, |_, _, _, cx| dragged(cx))
        .children(dot(f.status()))
        .map(|d| match rename {
            Some(field) => d.child(div().flex_1().min_w_0().child(field)),
            None => d.child(one_line(title).flex_1().when(f.focused, |d| d.font_weight(FontWeight::SEMIBOLD))),
        })
        .children(chips.into_iter().flatten().map(|chip| div().flex_none().ml(cpx(5.0)).child(chip)))
        .children(figures(f))
        .children(buttons(f, starred, ink, cx))
}

/// While its AI works, and going faint and back while it needs the user.
fn dot(status: &str) -> Option<AnyElement> {
    let color = status_color(status);
    let dot = move |k: f32, help: &str| div().id("dot").flex_none().mr(cpx(5.0)).size(cpx(6.0)).rounded_full().bg(color.opacity(k)).tooltip(ui::tip(t(help))).into_any_element();
    match status {
        "busy" => Some(dot(1.0, "tabs.working")),
        "waiting" => Some(ui::motion::blinking(Duration::from_millis(1600), 0.3, move |k| dot(k, "tabs.needsYou")).into_any_element()),
        _ => None,
    }
}

/// Its counts, then its context: the counts go first when it is narrow, then the bar with its number.
fn figures(f: &Facts) -> Vec<Div> {
    let (Some(b), width) = (&f.brief, f.width * ui::TEXT) else { return Vec::new() };
    let mut all = Vec::new();
    if width > 480.0 {
        all.push(div().flex().flex_none().ml(cpx(8.0)).max_w(cpx(170.0)).overflow_hidden().text_size(cpx(10.0)).child(counts(b)));
    }
    if width > 300.0 {
        all.push(div().flex_none().ml(cpx(8.0)).child(context(b, 36.0).h(cpx(5.0))));
        all.push(div().flex_none().ml(cpx(6.0)).mr(cpx(4.0)).text_size(cpx(10.0)).text_color(c("txt")).child(fmt::tokens(b.ctx as f64)));
    }
    all
}

enum Face {
    Sign(Sign),
    Word(String),
}

/// A button of the bar, with a light ground under the pointer.
fn small(id: &'static str, wide: Option<f32>, face: Face, help: String, color: Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h_full()
        .map(|d| match wide {
            Some(wide) => d.w(cpx(wide)),
            None => d.px(cpx(2.0)),
        })
        .text_size(cpx(10.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .cursor_pointer()
        .hover(|s| s.bg(ca("accent", 0.2)))
        .aria_label(SharedString::from(help.clone()))
        .tooltip(ui::tip(help))
        .map(|d| match face {
            Face::Sign(sign) => d.child(sign.draw(color)),
            Face::Word(word) => d.child(word),
        })
}

fn buttons(f: &Facts, starred: bool, ink: Hsla, cx: &mut Context<Workspace>) -> Vec<Stateful<Div>> {
    let (id, soft) = (f.id, c("accent-soft"));
    let mut all = Vec::new();
    if f.brief.is_some() {
        all.push(small("read", None, Face::Word(t("tabs.readButton")), keyed("tabs.speedRead", "speedRead"), soft).on_click(act(id, Workspace::speed_read, cx)));
        all.push(small("copy", Some(18.0), Face::Sign(signs::COPY), t("tabs.copyReply"), soft).on_click(act(id, Workspace::copy_reply, cx)));
    }
    let env = env_facts(f, cx);
    let (word, wide) = if env.dot { ("env•", 30.0) } else { ("env", 26.0) };
    let keys = Shortcuts::default();
    let more = if env.unsaved { format!(" {}", t("tabs.envUnsaved")) } else { String::new() };
    let help = format!("{} ({}).{more}", t("tabs.envFiles"), keys.label(&keys.combo("envFiles")));
    all.push(small("env", Some(wide), Face::Word(word.into()), help, c("amber")).on_click(act(id, Workspace::env_files, cx)));
    if f.brief.is_some() {
        let (sign, help, color) = if starred { (signs::STAR_FILL, "tabs.favorite.remove", ui::mix(c("amber"), white(), 0.2)) } else { (signs::STAR, "tabs.favorite.add", soft) };
        all.push(small("star", Some(18.0), Face::Sign(sign), t(help), color).on_click(act(id, Workspace::star, cx)));
    }
    // Windows' bar has the window's pin too.
    if cfg!(windows) {
        let pinned = crate::pin::is(cx.entity_id(), cx);
        let (sign, help, color) = if pinned { (signs::PIN_FILL, "tabs.unpin", c("accent")) } else { (signs::PIN, "tabs.pin", soft) };
        all.push(small("pin", Some(18.0), Face::Sign(sign), t(help), color).on_click(act(id, pin, cx)));
    }
    let help = t(if cfg!(windows) { "chat.help.endSeveral" } else { "tabs.endChat" });
    all.push(small("close", Some(16.0), Face::Word("×".into()), help, ink).text_size(cpx(12.0)).font_weight(FontWeight::MEDIUM).on_click(act(id, Workspace::ask_close_pane, cx)));
    all
}
