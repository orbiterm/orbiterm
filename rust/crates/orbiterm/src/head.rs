//! What is drawn around a terminal: over it the AI's name, state and figures with their buttons (a slim bar in a split), under it
//! what it is doing.

use crate::home::panels::{cat_color, cat_label, waiting_text};
use crate::hub::Hub;
use crate::{accounts, native, ride, windrag, worktrees};
use crate::ui::{self, shape, c, ca, em, fmt, icon, icons, one_line};
use crate::workspace::{PaneDrag, Workspace};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, paths, t, tp};
use orbiterm_engine::view::{NativeEvent, SessionBrief};
use orbiterm_model::streamer;
use orbiterm_ui_env as env;
use std::time::Duration;

/// One terminal, as its head and foot tell it.
pub struct Facts {
    pub id: EntityId,
    pub session: String,
    pub title: String,
    pub cwd: String,
    pub brief: Option<SessionBrief>,
    pub focused: bool,
    /// The AI that was asked for and hasn't shown up yet.
    pub starting: Option<&'static str>,
    /// How wide it is drawn, in em: what matters less goes first when there is little room.
    pub width: f32,
    /// Whether its files (env) are open in place of the terminal.
    pub env_open: bool,
    /// It ended and its window stays, saying so.
    pub ended: bool,
}

impl Facts {
    pub fn status(&self) -> &str {
        if self.ended {
            return "ended";
        }
        match &self.brief {
            Some(b) => &b.status,
            None if self.starting.is_some() => "starting",
            None => "terminal",
        }
    }

}

pub fn status_color(status: &str) -> Hsla {
    c(match status {
        "busy" => "accent",
        "idle" | "terminal" => "cyan",
        "waiting" => "warn",
        _ => "ended",
    })
}

fn status_label(status: &str) -> String {
    t(match status {
        "busy" => "system.status.working",
        "idle" => "system.status.yourTurn",
        "waiting" => "system.status.needsYou",
        "starting" => "system.status.starting",
        "terminal" => "system.status.terminal",
        _ => "system.status.ended",
    })
}

/// Whether something in the head counts seconds.
pub fn ticks(f: &Facts) -> bool {
    f.brief.as_ref().is_some_and(|b| matches!(b.status.as_str(), "busy" | "idle" | "waiting") && b.status_since > 0.0)
}

pub const TICK: Duration = Duration::from_secs(1);

type Act = fn(&mut Workspace, EntityId, &mut Window, &mut Context<Workspace>);

fn act(id: EntityId, run: Act, cx: &mut Context<Workspace>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |w, _, window, cx| {
        cx.stop_propagation();
        run(w, id, window, cx);
    })
}

/// A square of the head: an icon, or a word as wide as it needs.
fn square(id: &'static str, face: Result<&'static str, String>, active: bool, dot: bool, help: String, color: Hsla) -> Stateful<Div> {
    let ink = if active { c("ink") } else { c("dim") };
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(em(1.55))
        .min_w(em(1.85))
        .when(face.is_err(), |d| d.px(em(0.5)))
        .border_1()
        .border_color(color.opacity(if active { 1.0 } else { 0.4 }))
        .when(active, |d| d.bg(color))
        .cursor_pointer()
        .text_color(ink)
        .hover(move |s| s.border_color(color).text_color(if active { c("ink") } else { c("hi") }))
        .aria_label(SharedString::from(help.clone()))
        .tooltip(ui::tip(help))
        .child(match face {
            Ok(svg) => icon(svg, 0.9, ink).into_any_element(),
            Err(word) => div().text_size(em(0.8)).font_weight(FontWeight::BOLD).child(word).into_any_element(),
        })
        .when(dot, |d| d.child(div().absolute().top(px(-2.0)).right(px(-2.0)).size(px(6.0)).rounded_full().bg(c("amber"))))
}

fn spark(values: &[i64], color: Hsla) -> Div {
    let most = values.iter().copied().max().unwrap_or(1).max(1) as f32;
    div().flex().flex_none().items_end().gap(px(1.0)).w(px(96.0)).h(px(18.0)).children(values.iter().map(|v| {
        let h = if *v > 0 { (*v as f32 / most * 16.0).max(3.0) } else { 2.0 };
        div().flex_1().h(px(h)).bg(color.opacity(if *v > 0 { 0.85 } else { 0.18 }))
    }))
}

pub fn counts(b: &SessionBrief) -> Div {
    let n = |n: i64, color: Hsla| div().font_weight(FontWeight::SEMIBOLD).text_color(color).child(n.to_string());
    let word = |key: &str, end: &str| div().text_color(c("dim")).child(format!(" {}{end}", t(key)));
    div()
        .flex()
        .flex_none()
        .child(n(b.tools, c("txt")))
        .child(word("chat.hud.tools", " · "))
        .child(n(b.web, c("txt")))
        .child(word("chat.hud.web", " · "))
        .child(n(b.errors, c(if b.errors > 0 { "red" } else { "txt" })))
        .child(word("chat.hud.err", ""))
        .when(b.agents_running > 0, |d| d.child(div().text_color(c("violet")).font_weight(FontWeight::SEMIBOLD).child(format!(" · ⤷{}", b.agents_running))))
}

pub fn context(b: &SessionBrief, width: f32) -> Div {
    let share = if b.ctx_max > 0.0 { (b.ctx as f64 / b.ctx_max).clamp(0.0, 1.0) as f32 } else { 0.0 };
    div().flex_none().w(px(width)).h(px(6.0)).bg(white().opacity(0.08)).child(
        div().h_full().w(relative(share)).bg(linear_gradient(90.0, linear_color_stop(c("accent"), 0.0), linear_color_stop(c("amber"), 1.0))),
    )
}

/// The AI's name, or the made-up one of the streamer mode.
fn names(f: &Facts) -> (String, String) {
    const TOOLS: [&str; 9] = ["chat", "Claude", "Codex", "Antigravity", "Gemini", "OpenCode", "Aider", "Cursor", "Copilot"];
    let hidden = streamer::on();
    match &f.brief {
        Some(b) => {
            let name = if hidden && !TOOLS.contains(&b.name.as_str()) { streamer::fake("project", &b.name) } else { b.name.clone() };
            (name, if hidden { streamer::fake("title", &f.title) } else { f.title.clone() })
        }
        None => {
            let leaf = std::path::Path::new(&f.cwd).file_name().map_or_else(|| "~".into(), |n| n.to_string_lossy().into_owned());
            let name = if hidden { streamer::fake("project", &leaf) } else { leaf };
            (name, if hidden { streamer::folder(&f.cwd) } else { paths::tilde(std::path::Path::new(&f.cwd)) })
        }
    }
}

/// Something in the title row that is pressed itself: the window isn't dragged by it.
fn pressed(button: AnyElement) -> Div {
    div().flex_none().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(button)
}

/// The head of a terminal window. With two or more tabs each tab's chip tells its own figures (`tabs`), and with split panes each pane's
/// bar does and has its own buttons (`split`): the window's head then keeps what is the window's (the ChatWindow's HUDRow).
pub fn head(f: &Facts, starred: bool, titled: bool, tabs: bool, split: bool, window: &Window, cx: &mut Context<Workspace>) -> Div {
    let per_tab = tabs || split;
    let (status, now) = (f.status(), now_ms());
    let color = status_color(status);
    let (name, title) = names(f);
    let narrow = f.width < 48.0;
    let (worktree, account, ship) = (worktrees::chip(f, narrow, cx), accounts::chip(f, narrow, cx), worktrees::button(f, cx));
    let since = f.brief.as_ref().filter(|_| ticks(f)).map(|b| format!(" {}", fmt::clock(now - b.status_since)));
    let waiting = status == "waiting";
    let blink = waiting && (now / 1000.0) as i64 % 2 == 0;
    let waits_for = f.brief.as_ref().and_then(|b| b.waiting_for.as_deref()).map(|w| waiting_text(&if streamer::on() { streamer::fake("wait", w) } else { w.to_owned() }));
    let pill = div()
        .id("state")
        .flex_none()
        .px(em(0.6))
        .py(px(1.0))
        .rounded(px(3.0))
        .border_1()
        .border_color(color)
        .bg(if waiting { color } else { color.opacity(0.14) })
        .text_color(if waiting { c("ink") } else { color })
        .text_size(em(0.82))
        .font_weight(FontWeight::BOLD)
        .when(blink, |d| d.opacity(0.45))
        .when_some(waits_for, |d, w| d.tooltip(ui::tip(w)))
        .child(format!("{}{}", status_label(status), since.unwrap_or_default()));
    // MUR47: its mark in place of the hexagon, the name in stencil on the walnut.
    let stamp = shape::current().stamp.filter(|_| shape::header_ground().is_some());
    let stencil = |text: String, size: f32| div().flex_none().text_size(em(size)).when_some(shape::current().tag_font, |d, f| d.font_family(f)).child(text);
    let (hi, dim) = if stamp.is_some() { (Hsla::from(rgb(0xf3e6d8)), Hsla::from(rgb(0xf3e6d8)).opacity(0.6)) } else { (c("hi"), c("dim2")) };
    let first = div()
        .relative()
        .flex()
        .items_center()
        .gap(em(0.6))
        .h(em(2.4))
        .px(em(0.9))
        .when(titled, |d| d.pl(crate::window::title_left(window)).pr(crate::window::title_right()))
        // Windows moves a window by this area itself.
        .when(titled, |d| d.window_control_area(WindowControlArea::Drag))
        .when(titled && cfg!(target_os = "macos"), |d| {
            d.on_mouse_down(MouseButton::Left, cx.listener(|_, ev: &MouseDownEvent, window, cx| {
                if ev.click_count == 2 {
                    return window.titlebar_double_click();
                }
                windrag::moved(&cx.entity(), native::place(window), window, cx);
                ride::drag(window, cx);
            }))
        })
        .bg(linear_gradient(180.0, linear_color_stop(color.opacity(0.14), 0.0), linear_color_stop(color.opacity(0.0), 1.0)))
        .children(stamp.and_then(|_| shape::header_ground()))
        .map(|d| match stamp {
            Some(mark) => d.child(stencil(mark.into(), 1.15).text_color(c("accent"))).child(stencil(shape::upper(&fmt::clip(&name, 40)), 0.92).text_color(hi)),
            None => d.child(icon(icons::HEX, 0.95, color)).child(div().flex_none().text_color(c("accent")).font_weight(FontWeight::BOLD).child(fmt::clip(&name, 40))),
        })
        .children(worktree.map(pressed))
        .children(account.map(pressed))
        .child(div().flex_none().text_color(dim).child("·"))
        .child(one_line(title).flex_1().text_color(hi))
        .children(ship.map(pressed))
        .child(pill);

    let mut row = div().flex().items_center().gap(em(1.1)).h(em(2.25)).px(em(0.9)).bg(black().opacity(0.16)).border_t_1().border_b_1().border_color(color.opacity(0.28)).text_size(em(0.82)).text_color(c("dim"));
    row = match &f.brief {
        Some(b) => row
            .when(!per_tab, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(em(0.5))
                        .child(t("chat.hud.ctx"))
                        .child(context(b, if f.width > 56.0 { 110.0 } else { 60.0 }))
                        .child(div().text_color(c("txt")).child(if b.ctx_max > 0.0 { format!("{} / {}", fmt::tokens(b.ctx as f64), fmt::tokens(b.ctx_max)) } else { fmt::tokens(b.ctx as f64) })),
                )
            })
            .when(!b.model.is_empty() && f.width > 45.0 && !split, |d| {
                d.child(div().flex_none().child(if b.effort.is_empty() { b.model.clone() } else { format!("{} · {}", b.model, b.effort) }))
            })
            // Only Claude's is priced: another AI would show a $0 it didn't cost.
            .when(!b.id.starts_with("ai:") && !split, |d| d.child(div().flex_none().text_color(c("amber")).font_weight(FontWeight::SEMIBOLD).child(fmt::usd(b.cost))))
            .when(!per_tab, |d| d.child(counts(b)))
            .when(!b.action_name.is_empty() && !split, |d| {
                let label = if streamer::on() { streamer::call(&b.action_cat, &b.action_label) } else { b.action_label.clone() };
                d.child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .gap(em(0.4))
                        .child(div().flex_none().text_color(cat_color(&b.action_cat)).font_weight(FontWeight::BOLD).child(format!("▸ {}", b.action_name)))
                        .child(one_line(label).text_color(c("txt")))
                        .child(div().flex_none().child(fmt::duration(now - b.action_since))),
                )
            })
            .when(b.action_name.is_empty() || split, |d| d.child(div().flex_1())),
        None => {
            let text = match f.starting {
                Some(ai) => tp("chat.hud.starting", &[("ai", ai)]),
                None => tp("chat.hud.terminalIn", &[("dir", &names(f).1)]),
            };
            row.child(one_line(text).flex_1())
        }
    };
    let mut buttons = div().flex().flex_none().items_center().gap(em(0.4));
    if let Some(b) = &f.brief {
        row = row.when(!b.spark.is_empty() && f.width > 72.0 && !split, |d| d.child(spark(&b.spark, color)));
        if !split {
            buttons = buttons
                .child(square("copy-reply", Ok(icons::COPY), false, false, keyed("chat.help.copyReply", "copyReply"), color).on_click(act(f.id, Workspace::copy_reply, cx)))
                .child(square("read-reply", Err(t("chat.reader.button")), false, false, keyed("chat.help.speedRead", "speedRead"), color).on_click(act(f.id, Workspace::speed_read, cx)));
        }
    }
    let (dot, help) = env_facts(f, cx);
    if !split || f.env_open {
        buttons = buttons.child(square("env", Err("env".into()), false, dot, help, c("amber")).on_click(act(f.id, Workspace::env_files, cx)));
    }
    if f.brief.is_some() && !per_tab {
        let help = t(if starred { "chat.help.favRemove" } else { "chat.help.favAdd" });
        buttons = buttons.child(square("star", Ok(if starred { icons::STAR_FILL } else { icons::STAR }), starred, false, help, c("amber")).on_click(act(f.id, Workspace::star, cx)));
    }
    let pinned = crate::pin::is(cx.entity_id(), cx);
    buttons = buttons.child(square("pin", Ok(icons::PIN), pinned, false, t(if pinned { "chat.help.pinOff" } else { "chat.help.pinOn" }), color).on_click(act(f.id, pin, cx)));
    let end = t(if f.brief.is_some() { "chat.help.endChat" } else if cfg!(windows) { "chat.help.endTerminalWin" } else { "chat.help.endTerminal" });
    // With two or more tabs the × of each chip ends that tab, and each pane's bar has its own end: the window's would be ambiguous.
    if !per_tab {
        buttons = buttons.child(square("end", Ok(icons::POWER), false, false, end, c("red")).on_click(act(f.id, Workspace::ask_end, cx)));
    }
    div().flex_none().w_full().child(first).child(row.child(buttons))
}

/// A button's help with its shortcut: the Mac's text carries its own glyphs; Windows says it in its own words and keys.
fn keyed(key: &str, action: &str) -> String {
    if !cfg!(windows) {
        return t(key);
    }
    let keys = orbiterm_model::shortcuts::Shortcuts::default();
    let label = keys.label(&keys.combo(action));
    let text = t(&format!("{key}.win"));
    if label.is_empty() { text } else { format!("{text} ({label})") }
}

/// Whether the env button has a dot (edits not saved, a friend's change not looked at), and what it says.
fn env_facts(f: &Facts, cx: &App) -> (bool, String) {
    // Open, the button goes back to the terminal.
    if f.env_open {
        return (false, t(if cfg!(windows) { "env.tip.back" } else { "chat.help.envBack" }));
    }
    let (unsaved, unseen) = (env::unsaved(&f.cwd, cx), env::unseen(&f.cwd, cx));
    let more = if unsaved { t("chat.help.envUnsaved") } else { String::new() };
    // Windows names its own keys (Ctrl+Shift+E), as env.js does.
    (unsaved || unseen, format!("{}{more}", t(if cfg!(windows) { "env.tip.open" } else { "chat.help.env" })))
}

/// The slim bar of a terminal in a split.
pub fn bar(f: &Facts, starred: bool, rename: Option<AnyElement>, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let id = f.id;
    let status = f.status();
    let ink = c(if f.focused { "accent-soft" } else { "dim" });
    let title = if streamer::on() { streamer::fake(if f.brief.is_some() { "title" } else { "project" }, &f.title) } else { f.title.clone() };
    let small = |name: &'static str, face: Result<&'static str, String>, help: String, color: Hsla| {
        div()
            .id(name)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h_full()
            .px(em(0.3))
            .cursor_pointer()
            .text_color(color)
            .hover(|s| s.bg(ca("accent", 0.2)))
            .aria_label(SharedString::from(help.clone()))
            .tooltip(ui::tip(help))
            .map(|d| match face {
                Ok(svg) => d.child(icon(svg, 0.9, color)),
                Err(word) => d.text_size(em(0.8)).font_weight(FontWeight::SEMIBOLD).child(word),
            })
    };
    let env = env_facts(f, cx).0;
    let env_help = {
        let keys = orbiterm_model::shortcuts::Shortcuts::default();
        let unsaved = if env::unsaved(&f.cwd, cx) { format!(" {}", t("tabs.envUnsaved")) } else { String::new() };
        format!("{} ({}).{unsaved}", t("tabs.envFiles"), keys.label(&keys.combo("envFiles")))
    };
    let pinned = crate::pin::is(cx.entity_id(), cx);
    let chips = [worktrees::chip(f, true, cx), accounts::chip(f, true, cx)].map(|c| c.filter(|_| f.width > 34.0));
    let drag = PaneDrag(id, title.clone().into());
    div()
        .id("bar")
        .flex()
        .flex_none()
        .items_center()
        .gap(em(0.4))
        .w_full()
        .h(em(1.75))
        .pl(em(0.6))
        .rounded(px(4.0))
        .border_1()
        .border_color(ca("accent", if f.focused { 0.6 } else { 0.18 }))
        .bg(if f.focused { ca("accent", 0.16) } else { black().opacity(0.28) })
        .text_color(ink)
        .text_size(em(0.85))
        .on_click(cx.listener(move |w, ev: &ClickEvent, window, cx| {
            w.focus_pane(id, window, cx);
            if ev.click_count() == 2 {
                w.start_rename(id, false, window, cx);
            }
        }))
        .on_mouse_down(MouseButton::Right, cx.listener(move |w, ev: &MouseDownEvent, window, cx| w.pane_menu(id, ev.position, window, cx)))
        .on_drag(drag, |d, _, _, cx| cx.new(|_| PaneDrag(d.0, d.1.clone())))
        .when(matches!(status, "busy" | "waiting"), |d| {
            d.child(div().id("dot").flex_none().size(px(6.0)).rounded_full().bg(status_color(status)).tooltip(ui::tip(t(if status == "busy" { "tabs.working" } else { "tabs.needsYou" }))))
        })
        .map(|d| match rename {
            Some(field) => d.child(div().flex_1().min_w_0().child(field)),
            None => d.child(one_line(title).flex_1().when(f.focused, |d| d.font_weight(FontWeight::SEMIBOLD))),
        })
        .children(chips.into_iter().flatten())
        .when_some(f.brief.as_ref(), |d, b| {
            d.when(f.width > 37.0, |d| d.child(div().flex().flex_none().max_w(em(16.0)).overflow_hidden().child(counts(b))))
                .when(f.width > 27.0, |d| d.child(context(b, 36.0)))
                .child(div().flex_none().text_color(c("txt")).child(fmt::tokens(b.ctx as f64)))
                .child(small("read", Err(t("tabs.readButton")), keyed("tabs.speedRead", "speedRead"), c("accent-soft")).on_click(act(id, Workspace::speed_read, cx)))
                .child(small("copy", Ok(icons::COPY), t("tabs.copyReply"), c("accent-soft")).on_click(act(id, Workspace::copy_reply, cx)))
        })
        .child(small("env", Err(if env { "env•".into() } else { "env".into() }), env_help, c("amber")).on_click(act(id, Workspace::env_files, cx)))
        .when(f.brief.is_some(), |d| {
            let help = t(if starred { "tabs.favorite.remove" } else { "tabs.favorite.add" });
            d.child(small("star", Ok(if starred { icons::STAR_FILL } else { icons::STAR }), help, c(if starred { "amber" } else { "accent-soft" })).on_click(act(id, Workspace::star, cx)))
        })
        .child(small("pin", Ok(icons::PIN), t(if pinned { "tabs.unpin" } else { "tabs.pin" }), c(if pinned { "accent" } else { "accent-soft" })).on_click(act(id, pin, cx)))
        .child(small("close", Ok(icons::CLOSE), t(if cfg!(windows) { "chat.help.endSeveral" } else { "tabs.endChat" }), ink).on_click(act(id, Workspace::ask_close_pane, cx)))
}

/// The pin: the window keeps above every other app's.
fn pin(_: &mut Workspace, _: EntityId, window: &mut Window, cx: &mut Context<Workspace>) {
    crate::pin::toggle(cx.entity_id(), window, cx);
    cx.notify();
}

/// The line under the terminals: what the AI in front is doing, and its last calls.
pub fn foot(f: &Facts, hub: &Hub) -> Div {
    let (status, now) = (f.status(), now_ms());
    let color = status_color(status);
    let text = match status {
        "busy" => t("chat.status.working"),
        "idle" => t("chat.status.idle"),
        "waiting" => {
            let what = f.brief.as_ref().and_then(|b| b.waiting_for.as_deref()).map(|w| waiting_text(&if streamer::on() { streamer::fake("wait", w) } else { w.to_owned() }));
            format!("{}{}", t("chat.status.waiting"), what.map(|w| format!(" · {w}")).unwrap_or_default())
        }
        "starting" => tp("chat.status.starting", &[("ai", f.starting.unwrap_or("claude"))]),
        "terminal" => t("chat.status.terminal"),
        _ => t("chat.status.ended"),
    };
    let chips = f.brief.as_ref().into_iter().flat_map(|b| hub.calls_of(&b.id)).map(|(at, e)| chip(e, now - at < 1400.0));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(em(0.8))
        .w_full()
        .h(em(2.0))
        .px(em(0.9))
        .overflow_hidden()
        .bg(black().opacity(0.2))
        .border_t_1()
        .border_color(color.opacity(0.3))
        .text_size(em(0.82))
        .child(div().flex_none().text_color(color).font_weight(FontWeight::SEMIBOLD).when(status == "waiting" && (now / 1000.0) as i64 % 2 == 0, |d| d.opacity(0.35)).child(text))
        // The newest at the right end; the oldest go off at the left.
        .child(div().flex().flex_1().min_w_0().overflow_hidden().justify_end().gap(em(0.45)).children(chips))
}

fn chip(e: &NativeEvent, fresh: bool) -> Div {
    let cat = e.cat.as_deref().unwrap_or("");
    let (tag, color) = match e.kind.as_str() {
        "prompt" => (t("app.log.you"), c("accent-soft")),
        "say" => (if e.sid.starts_with("ai:") { t("app.log.reply") } else { "claude".into() }, c("txt2")),
        "tool" => (cat_label(cat), cat_color(cat)),
        other => (other.to_owned(), c("lavender")),
    };
    let text = if streamer::on() { streamer::call(cat, &e.label) } else { e.label.clone() };
    div()
        .flex()
        .flex_none()
        .gap(em(0.4))
        .max_w(px(230.0))
        .overflow_hidden()
        .px(em(0.5))
        .border_1()
        .border_color(color)
        .when(fresh, |d| d.bg(color.opacity(0.18)))
        .text_size(em(0.9))
        .child(div().flex_none().text_color(color).font_weight(FontWeight::BOLD).child(tag))
        .child(one_line(fmt::clip(&text, 42)).text_color(c("txt")))
}

/// The last reply of the AI in a terminal, all of it, from its own record. Reads files: off the window's thread.
pub fn last_reply(hub: &Hub, b: &SessionBrief) -> impl FnOnce() -> Option<String> + Send + 'static + use<> {
    let (engine, id, name) = (hub.engine.clone(), b.id.clone(), b.name.clone());
    let chat = b.conv_id.clone().unwrap_or_else(|| b.id.clone());
    move || {
        if !id.starts_with("ai:") {
            return orbiterm_engine::last_reply::text(&chat);
        }
        let path = engine.log_path_of_other(&id)?;
        match name.as_str() {
            "Codex" => orbiterm_notes::mcp::reply::codex(&path),
            "Antigravity" => orbiterm_notes::mcp::reply::agy(&path),
            "Cursor" => orbiterm_notes::mcp::reply::cursor(&path),
            _ => None,
        }
    }
}

/// Whether the chat in a terminal is starred in the list.
pub fn starred(b: Option<&SessionBrief>, hub: &Hub) -> bool {
    let stars = hub.chats.favorites();
    b.is_some_and(|b| b.conv_id.as_ref().is_some_and(|c| stars.contains(c)) || stars.contains(&b.id))
}
