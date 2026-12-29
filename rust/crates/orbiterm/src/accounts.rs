//! The Claude account of each terminal: the chip in its head and the chip's menu, the note when a limit is near or reached, and
//! the switch to another account. A switch happens only on the user's click; "after this reply" is one too.

use crate::desk::{self, Desk};
use crate::head::Facts;
use crate::hub::{Hub, HubEvent};
use crate::ui::{self, ask, c, em, icon, icons, menu, mono, one_line};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{tp, now_ms, proc, t};
use orbiterm_engine::view::SessionBrief;
use orbiterm_model::accounts::{ClaudeAccount, ClaudeAccounts, DEFAULT_ID};
use orbiterm_model::acct_chat::{self as acct, AcctAction, AcctHud, AcctMark, AcctNoteKind, AcctWindows, LowSeen, PaneBrief, SwitchEntry};
use orbiterm_term::session::{self, Launch, Session};
use orbiterm_ui::announce::{Weight, announce};
use orbiterm_ui::ask::{Kind, Look};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// What is kept for each terminal, by its session's name.
#[derive(Default)]
struct Accounts(HashMap<String, AcctHud>);
impl Global for Accounts {}

fn hud<R>(name: &str, cx: &mut App, f: impl FnOnce(&mut AcctHud) -> R) -> R {
    f(cx.default_global::<Accounts>().0.entry(name.to_owned()).or_default())
}

pub fn init(cx: &mut App) {
    cx.set_global(Accounts::default());
    let hub = Hub::global(cx);
    // After the terminals have been told which AI is in them.
    cx.subscribe(&hub, |_, event: &HubEvent, cx| {
        if matches!(event, HubEvent::State) {
            cx.defer(refresh);
        }
    })
    .detach();
}

fn brief_of(name: &str, cx: &App) -> Option<SessionBrief> {
    Hub::global(cx).read(cx).brief_in(name).cloned()
}

fn of_session(s: &Session) -> String {
    s.launch().account_dir.as_deref().map_or_else(|| DEFAULT_ID.to_owned(), ClaudeAccounts::id_of_dir)
}

/// The terminal's account, unless another company's AI runs in it.
fn current(name: &str, brief: Option<&SessionBrief>, cx: &mut App) -> Option<ClaudeAccount> {
    if brief.is_some_and(|b| b.id.starts_with("ai:")) {
        return None;
    }
    let own = of_session(&*session::named(name)?);
    let id = hud(name, cx, |h| acct::account_id(brief, &h.switching, Some(&own)));
    ClaudeAccounts::account(Some(&id))
}

/// The chips, the notes, and the switches whose reply has ended.
pub fn refresh(cx: &mut App) {
    if !ClaudeAccounts::multiple() {
        if !cx.default_global::<Accounts>().0.is_empty() {
            cx.set_global(Accounts::default());
        }
        return;
    }
    let desk = Desk::global(cx);
    let names: Vec<String> = desk.read(cx).workspaces().iter().map(|w| w.read(cx)).flat_map(|w| w.panes.iter().chain(&w.parked)).map(|p| p.view.read(cx).session().name()).collect();
    cx.default_global::<Accounts>().0.retain(|name, _| names.contains(name));
    let all = ClaudeAccounts::all();
    let left: HashMap<String, AcctWindows> = all.iter().map(|a| (a.id.clone(), AcctWindows::new(a))).collect();
    let (mut changed, mut said) = (false, Vec::new());
    for name in names {
        let brief = brief_of(&name, cx);
        run_waiting(&name, brief.as_ref(), &left, cx);
        let cur = current(&name, brief.as_ref(), cx);
        changed |= hud(&name, cx, |h| {
            let before = (h.chip.clone(), h.note.clone());
            let Some(cur) = cur else {
                (h.chip, h.note) = (None, None);
                return before != (None, None);
            };
            let of = |a: &ClaudeAccount| left.get(&a.id).copied().unwrap_or_default();
            let pending = brief.as_ref().and_then(|b| h.pending_switch.get(&b.id)).and_then(|to| all.iter().find(|a| a.id == *to));
            h.chip = Some(acct::chip_state(&cur, &of(&cur), brief.as_ref(), pending));
            if !h.settle(brief.as_ref(), now_ms())
                && let Some(b) = &brief
            {
                let showing = match h.note.as_ref().map(|n| &n.kind) {
                    Some(AcctNoteKind::Low { key, .. }) => Some(key.clone()),
                    _ => None,
                };
                let note = acct::decide_note(&cur, &of(&cur), b, &all, &of, showing.as_deref(), &h.limit_quiet, &h.low_quiet, &LowSeen::seen);
                if note != h.note
                    && let Some(AcctNoteKind::Low { key, .. }) = note.as_ref().map(|n| &n.kind)
                {
                    LowSeen::shown(key);
                }
                if note != h.note {
                    said.extend(note.as_ref().map(|n| n.announcement()));
                }
                h.note = note;
            }
            before != (h.chip.clone(), h.note.clone())
        });
    }
    said.into_iter().for_each(|s| announce(s, Weight::Next, cx));
    if changed {
        draw_again(cx);
    }
}

pub(crate) fn draw_again(cx: &mut App) {
    for w in Desk::global(cx).read(cx).workspaces() {
        w.update(cx, |_, cx| cx.notify());
    }
}

/// A switch asked for "after this reply" runs once the reply has ended.
fn run_waiting(name: &str, brief: Option<&SessionBrief>, left: &HashMap<String, AcctWindows>, cx: &mut App) {
    let pending = hud(name, cx, |h| h.pending_switch.clone());
    if pending.is_empty() {
        return;
    }
    let pane: Vec<PaneBrief> = brief.filter(|b| b.live).map(|b| PaneBrief { sid: b.id.clone(), status: b.status.clone() }).into_iter().collect();
    let (run, drop) = acct::run_pending(&pending, &pane, &|id| left.get(id).map(AcctWindows::min_left));
    hud(name, cx, |h| {
        for sid in run.iter().map(|(sid, _)| sid).chain(&drop) {
            h.pending_switch.remove(sid);
        }
    });
    if let Some((_, to)) = run.into_iter().next() {
        switch(name, &to, None, cx);
    }
}

/// Goes on in the same terminal with another account: its shell and the Claude in it end, and a new one resumes the chat with
/// the account's folder. New terminals here start with it from now on.
fn switch(name: &str, to: &str, window: Option<&mut Window>, cx: &mut App) {
    let (Some(s), Some(account)) = (session::named(name), ClaudeAccounts::account(Some(to))) else { return };
    let brief = brief_of(name, cx);
    let from = current(name, brief.as_ref(), cx);
    let dir = account.env_dir().map(Into::into);
    let folder = s.current_dir().to_string_lossy().into_owned();
    let chat = brief.as_ref().filter(|b| b.live && !b.id.starts_with("ai:")).map(|b| (b.id.clone(), if b.cwd.is_empty() { folder.clone() } else { b.cwd.clone() }, b.pid.unwrap_or(-1))).or_else(|| {
        // A Claude that has just started hasn't told of itself yet: the chat the shell was started for.
        let command = s.launch().command?;
        let id = command.iter().position(|w| w == "--resume").and_then(|at| command.get(at + 1))?.clone();
        let runs = s.pid().is_some_and(|p| !proc::children(p).is_empty());
        (command[0] == "claude" && (runs || hud(name, cx, |h| h.switching.contains_key(&id)))).then(|| (id, folder.clone(), -1))
    });
    let Some((id, cwd, pid)) = chat else {
        let again = move |s: Arc<Session>, name: String, account: ClaudeAccount, cx: &mut App| {
            if s.restart(Launch { cwd: folder.clone().into(), command: None, account_dir: dir.clone() }) {
                ClaudeAccounts::picked(&account.id, Some(&folder));
            }
            hud(&name, cx, |h| h.note = None);
            refresh(cx);
        };
        let runs = s.pid().is_some_and(|p| !proc::children(p).is_empty());
        let name = name.to_owned();
        return match window.filter(|_| runs) {
            Some(window) => {
                let (title, text, [yes, _]) = acct::restart_sheet(&account.label);
                ask::system(Look::Warning).sheet().confirm(title, text, yes, window, cx, move |_, cx| again(s, name, account, cx));
            }
            None => again(s, name, account, cx),
        };
    };
    let command = Some(vec!["claude".to_owned(), "--resume".into(), id.clone()]);
    if !s.restart(Launch { cwd: cwd.clone().into(), command, account_dir: dir }) {
        return;
    }
    ClaudeAccounts::picked(&account.id, Some(&cwd));
    let five = from.as_ref().and_then(|a| AcctWindows::new(a).five);
    hud(name, cx, |h| {
        h.switching.insert(id.clone(), pid);
        h.went_at = now_ms();
        h.note = Some(acct::went_note(&account, from.as_ref(), five, &id));
    });
    announce(acct::went_announcement(&account.label), Weight::Next, cx);
    // Until the new Claude is up; given up after half a minute.
    let name = name.to_owned();
    cx.spawn(async move |cx| {
        for _ in 0..60 {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let up = cx.update(|cx| brief_of(&name, cx).is_some_and(|b| b.live && b.id == id && b.pid.is_some_and(|p| p != pid)));
            if up {
                break;
            }
        }
        cx.update(|cx| {
            hud(&name, cx, |h| h.switching.remove(&id));
            refresh(cx);
        });
    })
    .detach();
    cx.defer(refresh);
}

fn wait_for_end(name: &str, sid: &str, to: &str, cx: &mut App) {
    hud(name, cx, |h| {
        h.pending_switch.insert(sid.to_owned(), to.to_owned());
    });
    refresh(cx);
}

/// The menu's pick. While Claude answers, a question first: switching now stops the reply.
fn pick(name: &str, to: &str, window: &mut Window, cx: &mut App) {
    let brief = brief_of(name, cx);
    let Some(account) = ClaudeAccounts::account(Some(to)) else { return };
    if current(name, brief.as_ref(), cx).is_some_and(|a| a.id == to) {
        return;
    }
    let (name, to) = (name.to_owned(), to.to_owned());
    match brief.filter(|b| b.live && matches!(b.status.as_str(), "busy" | "waiting")) {
        Some(b) => {
            let (title, text, [after, now, cancel]) = acct::pick_sheet(&account.label);
            let buttons = vec![(after, Kind::Main), (now, Kind::Plain), (cancel, Kind::Plain)];
            ask::system(Look::Plain).sheet().ask(title, text, buttons, window, cx, move |answer, window, cx| match answer {
                Some(0) => wait_for_end(&name, &b.id, &to, cx),
                Some(1) => switch(&name, &to, Some(window), cx),
                _ => {}
            });
        }
        None => switch(&name, &to, Some(window), cx),
    }
}

/// The chip's menu: every account with what it has left, and the switch for when the reply ends.
pub fn open_menu(name: &str, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let brief = brief_of(name, cx);
    let Some(cur) = current(name, brief.as_ref(), cx) else { return };
    let all = ClaudeAccounts::all();
    let pending = brief.as_ref().and_then(|b| hud(name, cx, |h| h.pending_switch.get(&b.id).cloned()));
    let working = brief.as_ref().is_some_and(|b| b.live && matches!(b.status.as_str(), "busy" | "waiting"));
    let mut items = vec![menu::Item::Head(t("claudeAccounts.menu.title").into())];
    for row in acct::menu_rows(&all, &cur.id, pending.as_deref(), &AcctWindows::new) {
        let name = name.to_owned();
        let disc = menu::Picture::Disc { initial: row.mark.initial.clone().into(), color: row.mark.rgb() };
        items.push(menu::Item::choice(row.title, row.subtitle, row.current, move |window, cx| pick(&name, &row.id, window, cx)).picture(disc));
    }
    let later = |title: String, to: String| {
        let (name, sid) = (name.to_owned(), brief.as_ref().map(|b| b.id.clone()).unwrap_or_default());
        menu::Item::new(title, move |_, cx| wait_for_end(&name, &sid, &to, cx))
    };
    let entries = acct::switch_entries(&all, &cur.id, working, pending.as_deref());
    if !entries.is_empty() {
        items.push(menu::Item::Separator);
    }
    for e in entries {
        let name = name.to_owned();
        let drop_it = move |name: &str, cx: &mut App| {
            hud(name, cx, |h| h.pending_switch.clear());
            refresh(cx);
        };
        match e {
            SwitchEntry::CancelSwitch { title } => items.push(menu::Item::new(title, move |_, cx| drop_it(&name, cx))),
            SwitchEntry::ContinueNow { title, to } => items.push(menu::Item::new(title, move |window, cx| {
                drop_it(&name, cx);
                switch(&name, &to, Some(window), cx);
            })),
            SwitchEntry::SwitchEnd { title, to } => items.push(later(title, to)),
            SwitchEntry::SwitchWhen { title, options } => {
                items.push(menu::Item::Under { label: title.into(), items: options.into_iter().map(|(label, to)| later(label, to)).collect() });
            }
        }
    }
    items.push(menu::Item::Separator);
    let settings = |key: &str| menu::Item::new(t(key), |window, cx| orbiterm_ui_settings::open_settings(Some("claude"), window, cx));
    items.extend([settings("claudeAccounts.menu.add"), settings("claudeAccounts.menu.manage")]);
    desk::with(name, window, cx, |w, _, window, cx| w.show_menu(items, at, window, cx));
}

/// The Mac's hangs beside the pointer, its marks under it.
fn near(at: Point<Pixels>) -> Point<Pixels> {
    point((at.x - px(20.0)).max(px(8.0)), at.y + px(6.0))
}

fn color(m: &AcctMark) -> Hsla {
    let (r, g, b) = m.rgb();
    rgb(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)).into()
}

fn disc(m: &AcctMark, size: f32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(em(size))
        .rounded_full()
        .bg(color(m))
        .border_1()
        .border_color(black().opacity(0.35))
        .text_color(c("ink"))
        .font_weight(FontWeight::EXTRA_BOLD)
        .child(div().text_size(em(size * 0.6)).child(m.initial.clone()))
}

/// The account's letter alone, for a tab.
pub fn on_tab(session: &str, cx: &App) -> Option<AnyElement> {
    let state = cx.try_global::<Accounts>()?.0.get(session)?.chip.as_ref()?;
    let label = tp("tabs.claudeAccount", &[("label", &state.mark.label)]);
    Some(div().id("account").flex_none().tooltip(ui::tip(label)).child(disc(&state.mark, 1.15)).into_any_element())
}

/// The chip in a terminal's head: the account, and what matters of it now.
pub fn chip(f: &Facts, compact: bool, cx: &mut App) -> Option<AnyElement> {
    let state = cx.try_global::<Accounts>()?.0.get(&f.session)?.chip.clone()?;
    let (hue, name) = (color(&state.mark), f.session.clone());
    let line = move || div().w(px(1.0)).h(em(0.9)).bg(hue.opacity(0.38));
    let edge = if state.out { c("red").opacity(0.7) } else { hue.opacity(0.55) };
    let place = menu::ButtonPlace::default();
    let under = place.clone();
    let chip = div()
        .id(ElementId::from(SharedString::from(format!("acct-{name}"))))
        .relative()
        .child(place.mark())
        .flex()
        .flex_none()
        .items_center()
        .gap(em(0.4))
        .h(em(1.7))
        .pl(em(0.2))
        .pr(em(0.5))
        .rounded_full()
        .border_1()
        .map(|d| if state.pending.is_some() { d.border_dashed() } else { d })
        .border_color(edge)
        .bg(if state.out { c("red").opacity(0.10) } else { hue.opacity(0.10) })
        .hover(move |s| s.bg(hue.opacity(0.20)))
        .cursor_pointer()
        .font_family(mono())
        .text_size(em(0.85))
        .aria_label(SharedString::from(state.spoken()))
        .tooltip(ui::tip(t("claudeAccounts.chip.help")))
        .on_click(move |ev, window, cx| {
            cx.stop_propagation();
            open_menu(&name, if cfg!(windows) { under.below(px(2.0)) } else { near(ev.position()) }, window, cx);
        })
        .child(disc(&state.mark, 1.25));
    let chip = if compact { chip } else { chip.child(div().text_color(hue).font_weight(FontWeight::SEMIBOLD).child(state.mark.label.clone())) };
    let chip = match (&state.pending, state.out, state.low_number()) {
        (Some(to), ..) => chip.child(line()).child(div().text_color(c("txt")).child("→")).child(disc(to, 1.1)).when(!compact, |d| d.child(div().text_color(c("dim")).child(t("claudeAccounts.chip.after")))),
        (_, true, _) if !compact => chip.child(line()).child(div().text_color(c("red")).font_weight(FontWeight::BOLD).child(t("claudeAccounts.chip.limit"))),
        (_, _, Some(n)) if !compact => chip.child(line()).child(div().text_color(c("red")).font_weight(FontWeight::BOLD).child(format!("{n}%"))),
        _ => chip,
    };
    Some(chip.child(icon(icons::CHEVRON_DOWN, 0.6, hue)).into_any_element())
}

fn act(name: &str, action: AcctAction, window: &mut Window, cx: &mut App) {
    if let Some(to) = hud(name, cx, |h| acct::note_action(h, &action)) {
        switch(name, &to, Some(window), cx);
    }
    refresh(cx);
    draw_again(cx);
}

/// The note under a terminal's head: a limit is near or reached, or the chat went on with another account.
pub fn note(name: &str, width: f32, cx: &mut App) -> Option<AnyElement> {
    let note = cx.try_global::<Accounts>()?.0.get(name)?.note.clone()?;
    let (tint, face, to) = match &note.kind {
        AcctNoteKind::Limit { to, .. } => (c("red"), icons::BELL, to.as_ref()),
        AcctNoteKind::Low { to, .. } => (c("amber"), icons::BELL, Some(to)),
        AcctNoteKind::Went { .. } => (c("accent"), icons::TICK, None),
        AcctNoteKind::Switching { .. } => (c("accent"), icons::RESTART, None),
    };
    let buttons = note.buttons().into_iter().enumerate().map(|(i, (title, action))| {
        let name = name.to_owned();
        let mark = matches!(action, AcctAction::ContinueWith { .. }).then_some(to).flatten().cloned();
        let main = mark.is_some();
        strip_button(("acct-note", i), title, main, if main { None } else { note.not_now_help() })
            .when_some(mark, |d, m| d.child(disc(&m, 1.2)))
            .on_click(move |_, window, cx| act(&name, action.clone(), window, cx))
    });
    let tail = if width < 34.0 { String::new() } else { note.tail_text() };
    Some(strip(tint, face, note.main_text(), tail, note.spoken()).children(buttons).into_any_element())
}

/// A line under a terminal's head with what there is to say, and its buttons after it.
pub(crate) fn strip(tint: Hsla, face: &'static str, main: String, rest: String, spoken: String) -> Stateful<Div> {
    div()
        .id(ElementId::from(SharedString::from(format!("note-{main}"))))
        .flex()
        .flex_none()
        .items_center()
        .gap(em(0.7))
        .w_full()
        .px(em(0.9))
        .py(em(0.35))
        .bg(tint.opacity(0.08))
        .border_t_1()
        .border_b_1()
        .border_color(tint.opacity(0.35))
        .aria_label(SharedString::from(spoken))
        .child(icon(face, 1.0, tint))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .gap(em(0.4))
                .child(div().flex_none().max_w_full().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(main))
                .child(one_line(rest.trim().to_owned()).text_color(c("txt2"))),
        )
}

/// A button of such a line; its label comes last, so a mark can go before it.
pub(crate) fn strip_button(id: impl Into<ElementId>, title: String, main: bool, help: Option<String>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .flex_row_reverse()
        .items_center()
        .gap(em(0.4))
        .h(em(1.9))
        .px(em(if main { 0.8 } else { 0.5 }))
        .rounded(em(0.45))
        .cursor_pointer()
        .text_color(c(if main { "accent-soft" } else { "txt3" }))
        .when(main, |d| d.border_1().border_color(c("accent")).font_weight(FontWeight::SEMIBOLD))
        .hover(move |s| if main { s.text_color(c("hi")).bg(c("accent").opacity(0.14)) } else { s.text_color(c("hi")) })
        .aria_label(SharedString::from(title.clone()))
        .when_some(help, |d, h| d.tooltip(ui::tip(h)))
        .child(title)
}

/// How many Claude chats run under an account: one with some can't be removed.
pub fn running(account: &str, cx: &App) -> usize {
    let own = |b: &&SessionBrief| b.live && !b.id.starts_with("ai:") && (if b.account.is_empty() { DEFAULT_ID } else { &b.account }) == account;
    Hub::global(cx).read(cx).chats.briefs.values().filter(own).count()
}

/// Chat > Claude Account…, for the terminal in front.
pub fn menu_of_front(window: &mut Window, cx: &mut App) {
    let desk = Desk::global(cx);
    let Some(w) = desk.read(cx).front(cx) else { return };
    let Some(name) = w.read(cx).front().map(|p| p.view.read(cx).session().name()) else { return };
    let at = window.mouse_position();
    let place = Bounds::new(Point::default(), window.viewport_size());
    let at = if place.contains(&at) { at } else { point(px(180.0), px(80.0)) };
    let at = if cfg!(windows) { at } else { near(at) };
    if ClaudeAccounts::multiple() {
        open_menu(&name, at, window, cx);
    }
}
