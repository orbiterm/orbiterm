//! The slim bar of a terminal in a split (Panes.swift, PaneTitleBar).
use super::figures::{context, counts};
use super::signs::{self, Sign};
use super::{Facts, act, env_facts, keyed, name_field};
use crate::ui::scope::cpx;
use crate::ui::{self, c, ca, fmt, hand, one_line};
use crate::workspace::{PaneDrag, SLOP, Workspace, dragged};
use crate::{accounts, marks};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_engine::view::SessionBrief;
use orbiterm_model::acct_chat::AcctMark;
use orbiterm_model::shortcuts::Shortcuts;
use orbiterm_model::streamer;

/// `rename`: the name being typed. `account`: only while the window's terminals use more than one Claude account.
pub fn bar(f: &Facts, starred: bool, rename: Option<AnyElement>, account: Option<AcctMark>, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let id = f.id;
    let own = hand::own();
    let ink = c(match (own, f.focused) {
        (false, true) => "accent-soft",
        (true, true) => "accent",
        (false, false) => "dim",
        (true, false) => "txt3",
    });
    let title = if streamer::on() { streamer::fake(if f.brief.is_some() { "title" } else { "project" }, &f.title) } else { f.title.clone() };
    let drag = PaneDrag(id, title.clone().into());
    let marked = if matches!(f.status(), "busy" | "waiting") { 19.0 } else { 8.0 } + if account.is_some() { 18.0 } else { 0.0 };
    let room = f.width * ui::TEXT - marked - 118.0;
    div()
        .id("bar")
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .h(cpx(20.0))
        .pl(cpx(if cfg!(windows) { 8.0 } else { 7.0 }))
        .pr(cpx(if cfg!(windows) { 4.0 } else { 3.0 }))
        .rounded(cpx(4.0))
        .border(cpx(1.0))
        .border_color(if own && f.focused { c("accent") } else { hand::rim(if f.focused { 0.6 } else { 0.18 }) })
        .when(!own, |d| d.bg(if f.focused { ca("accent", 0.16) } else { black().opacity(0.28) }))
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
        .drag_slop(SLOP)
        .children(dot(f.status()))
        .children(account.map(|a| accounts::tab_disc(&a, 14.0).mr(cpx(4.0))))
        .map(|d| match &rename {
            Some(_) if !cfg!(windows) => d.child(div().flex_1()),
            Some(_) => d,
            None => d.child(one_line(title).flex_1().mx(cpx(PAD)).when(f.focused, |d| d.font_weight(FontWeight::SEMIBOLD))),
        })
        .map(|d| match rename {
            Some(field) if cfg!(windows) => d.child(typed(field)),
            _ => d.child(div().flex().flex_none().h_full().items_center().children(f.brief.iter().flat_map(|b| figures(b, room))).children(buttons(f, starred, ink, cx))).children(rename.map(typed)),
        })
}

/// The field for its name: over all but its last button on the Mac, in the name's place on Windows.
fn typed(field: AnyElement) -> Div {
    let d = div().flex().items_center();
    let d = if cfg!(windows) {
        d.flex_1().min_w(cpx(40.0)).mr(cpx(4.0)).h(cpx(16.0)).px(cpx(5.0)).rounded(cpx(3.0)).border(cpx(1.0)).border_color(c("accent")).bg(black().opacity(0.45)).text_color(c("hi")).child(field)
    } else {
        d.absolute().top_0().bottom_0().left(cpx(3.0)).right(cpx(21.0)).px(cpx(2.0)).bg(black().opacity(0.55)).text_color(c("txt")).child(field)
    };
    name_field(d)
}

/// While its AI works, and going faint and back while it needs the user.
fn dot(status: &str) -> Option<Stateful<Div>> {
    let help = t(if status == "waiting" { "tabs.needsYou" } else { "tabs.working" });
    marks::dot(status, 6.0, 1600).map(|dot| div().id("dot").flex_none().mr(cpx(5.0)).tooltip(ui::tip(help)).child(dot))
}

/// Its counts and its context, in the `room` that is left of its buttons: the counts go first where the name would keep less than 70
/// points, then the bar with its number.
fn figures(b: &SessionBrief, room: f32) -> Vec<Div> {
    // As wide as so many letters of this monospace at 10 points.
    let long = |letters: usize| (letters as f32 * if cfg!(windows) { 5.86 } else { 6.18 }).floor() + 4.0;
    let size = fmt::tokens(b.ctx as f64);
    let spare = room - 70.0 - long(size.len()) - 50.0;
    if spare < 0.0 {
        return Vec::new();
    }
    let words = format!("{} {} · {} {} · {} {}", b.tools, t("chat.hud.tools"), b.web, t("chat.hud.web"), b.errors, t("chat.hud.err"));
    let told = (spare >= long(words.chars().count()).min(170.0) + 8.0).then(|| div().flex().flex_none().ml(cpx(8.0)).px(cpx(PAD)).max_w(cpx(170.0)).overflow_hidden().text_size(cpx(10.0)).child(counts(b)));
    let meter = div().flex_none().ml(cpx(8.0)).child(context(b, (36.0, 5.0)));
    let number = div().flex_none().ml(cpx(6.0 + PAD)).mr(cpx(4.0 + PAD)).text_size(cpx(10.0)).text_color(c("txt")).child(size);
    told.into_iter().chain([meter, number]).collect()
}

/// The room a label of the Mac's keeps on both sides of its words.
const PAD: f32 = if cfg!(windows) { 0.0 } else { 2.0 };
/// How large the star and the copy sign are, and how far off the middle: the Mac's are a size larger than those of the window's head.
const STAR: (f32, f32, f32) = if cfg!(windows) { (13.5, 0.0, 0.0) } else { (14.9, -0.6, -0.1) };
const COPY: (f32, f32, f32) = if cfg!(windows) { (14.0, 0.0, 0.0) } else { (15.2, 0.0, 0.4) };

enum Face {
    /// Its side, and how far right and down of the middle it is.
    Sign(Sign, (f32, f32, f32)),
    Word(String),
}

/// A button of the bar, with a light ground under the pointer; in the two themes with a hand of their own only its sign lights up.
fn small(id: &'static str, wide: Option<f32>, face: Face, help: String, color: Hsla) -> Stateful<Div> {
    let over = if id == "close" { c("red") } else { hand::on() };
    div()
        .id(id)
        .group(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h_full()
        .map(|d| match wide {
            Some(wide) => d.w(cpx(wide)),
            None if cfg!(windows) => d.w(cpx(30.0)),
            None => d.px(cpx(2.5)).mr(cpx(2.0)),
        })
        .text_size(cpx(10.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .cursor_pointer()
        .hover(|s| if hand::own() { s.text_color(over) } else { s.bg(hand::touch(0.2)) })
        .aria_label(SharedString::from(help.clone()))
        .tooltip(ui::tip(help))
        .map(|d| match face {
            Face::Sign(sign, _) if hand::own() => d.child(sign.draw(color).group_hover(id, |s| s.text_color(over))),
            Face::Sign(sign, (side, x, y)) => d.child(sign.draw(color).relative().left(cpx(x)).top(cpx(y)).size(cpx(side))),
            Face::Word(word) => d.child(word),
        })
}

fn buttons(f: &Facts, starred: bool, ink: Hsla, cx: &mut Context<Workspace>) -> Vec<Stateful<Div>> {
    let (id, soft) = (f.id, c(hand::either("accent-soft", "txt3")));
    let mut all = Vec::new();
    if f.brief.is_some() {
        all.push(small("read", None, Face::Word(t("tabs.readButton")), keyed("tabs.speedRead", "speedRead"), soft).on_click(act(id, Workspace::speed_read, cx)));
        all.push(small("copy", Some(18.0), Face::Sign(signs::COPY, COPY), t("tabs.copyReply"), soft).on_click(act(id, Workspace::copy_reply, cx)));
        if cfg!(windows) {
            all.reverse();
        }
    }
    let env = env_facts(f, cx);
    let (word, wide) = if env.dot { (hand::either("env•", "env*"), 30.0) } else { ("env", 26.0) };
    let keys = Shortcuts::default();
    let more = if env.unsaved { format!(" {}", t("tabs.envUnsaved")) } else { String::new() };
    let help = format!("{} ({}).{more}", t("tabs.envFiles"), keys.label(&keys.combo("envFiles")));
    all.push(small("env", Some(wide), Face::Word(word.into()), help, hand::either(c("amber"), hand::on())).on_click(act(id, Workspace::env_files, cx)));
    if f.brief.is_some() {
        let (sign, help, color) = if starred { (signs::STAR_FILL, "tabs.favorite.remove", hand::either(ui::mix(c("amber"), white(), 0.2), hand::on())) } else { (signs::STAR, "tabs.favorite.add", soft) };
        all.push(small("star", Some(18.0), Face::Sign(sign, STAR), t(help), color).on_click(act(id, Workspace::star, cx)));
    }
    let help = t(if cfg!(windows) { "chat.help.endSeveral" } else { "tabs.endChat" });
    all.push(small("close", Some(16.0), Face::Word("×".into()), help, ink).text_size(cpx(12.0)).font_weight(FontWeight::MEDIUM).on_click(act(id, Workspace::ask_close_pane, cx)));
    all
}
