//! The keys and the menu bar.

use crate::window::{BiggerText, DefaultText, SmallerText, ToggleChats};
use crate::workspace::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_term::terminal::{ClearBuffer, Copy, Find, FindNext, FindPrevious, Paste, ScrollPageDown, ScrollPageUp, ScrollToBottom, ScrollToTop, SelectAll};

actions!(app, [Quit, Hide, HideOthers, Minimize, Zoom, ToggleFullScreen]);

pub fn init(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| crate::quit::quit(false, cx));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    let on_window = |cx: &mut App, act: fn(&mut Window)| {
        if let Some(w) = cx.active_window() {
            let _ = w.update(cx, |_, window, _| act(window));
        }
    };
    cx.on_action(move |_: &Minimize, cx| on_window(cx, |w| w.minimize_window()));
    cx.on_action(move |_: &Zoom, cx| on_window(cx, |w| w.zoom_window()));
    cx.on_action(move |_: &ToggleFullScreen, cx| on_window(cx, |w| w.toggle_fullscreen()));
    bind(cx);
    cx.set_menus(menus());
}

/// A shortcut as the app writes it for the Mac, in Windows' own form there: the terminal keeps Ctrl+letter for the
/// program, so the app's keys take Ctrl+Shift.
fn key(mac: &'static str, windows: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { windows }
}

fn bind(cx: &mut App) {
    macro_rules! keys {
        ($(($mac:literal, $win:literal, $action:expr, $context:expr)),* $(,)?) => {
            cx.bind_keys([$(KeyBinding::new(key($mac, $win), $action, $context)),*])
        };
    }
    let terminal = Some("Terminal");
    keys![
        ("cmd-q", "ctrl-shift-q", Quit, None),
        ("cmd-m", "alt-f9", Minimize, None),
        ("cmd-enter", "f11", ToggleFullScreen, None),
        ("cmd-t", "ctrl-shift-t", NewTab, None),
        ("alt-cmd-t", "ctrl-alt-t", NewTabNext, None),
        ("cmd-w", "ctrl-shift-w", ClosePane, None),
        ("shift-cmd-t", "ctrl-alt-shift-t", UndoClose, None),
        ("cmd-d", "alt-shift-=", SplitVertically, None),
        ("shift-cmd-d", "alt-shift--", SplitHorizontally, None),
        ("shift-cmd-]", "ctrl-tab", NextTab, None),
        ("shift-cmd-[", "ctrl-shift-tab", PreviousTab, None),
        ("alt-shift-cmd-[", "ctrl-shift-pageup", MoveTabLeft, None),
        ("alt-shift-cmd-]", "ctrl-shift-pagedown", MoveTabRight, None),
        ("cmd-]", "ctrl-alt-]", NextPane, None),
        ("cmd-[", "ctrl-alt-[", PreviousPane, None),
        ("alt-cmd-up", "alt-up", PaneAbove, None),
        ("alt-cmd-down", "alt-down", PaneBelow, None),
        ("alt-cmd-left", "alt-left", PaneLeft, None),
        ("alt-cmd-right", "alt-right", PaneRight, None),
        ("ctrl-cmd-up", "alt-shift-up", DividerUp, None),
        ("ctrl-cmd-down", "alt-shift-down", DividerDown, None),
        ("ctrl-cmd-left", "alt-shift-left", DividerLeft, None),
        ("ctrl-cmd-right", "alt-shift-right", DividerRight, None),
        ("shift-cmd-enter", "ctrl-shift-enter", MaximizePane, None),
        ("cmd-b", "ctrl-shift-b", ToggleChats, None),
        ("cmd-=", "ctrl-=", BiggerText, None),
        ("cmd--", "ctrl--", SmallerText, None),
        ("cmd-0", "ctrl-0", DefaultText, None),
        ("cmd-c", "ctrl-shift-c", Copy, terminal),
        ("cmd-v", "ctrl-shift-v", Paste, terminal),
        ("cmd-a", "ctrl-shift-a", SelectAll, terminal),
        ("cmd-f", "ctrl-shift-f", Find, terminal),
        ("cmd-g", "f3", FindNext, terminal),
        ("shift-cmd-g", "shift-f3", FindPrevious, terminal),
        ("cmd-k", "ctrl-shift-k", ClearBuffer, terminal),
        ("cmd-pageup", "shift-pageup", ScrollPageUp, terminal),
        ("cmd-pagedown", "shift-pagedown", ScrollPageDown, terminal),
        ("cmd-home", "ctrl-shift-home", ScrollToTop, terminal),
        ("cmd-end", "ctrl-shift-end", ScrollToBottom, terminal),
    ];
    const MAC: [&str; 9] = ["cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9"];
    const WINDOWS: [&str; 9] =
        ["ctrl-alt-1", "ctrl-alt-2", "ctrl-alt-3", "ctrl-alt-4", "ctrl-alt-5", "ctrl-alt-6", "ctrl-alt-7", "ctrl-alt-8", "ctrl-alt-9"];
    cx.bind_keys((0..9).map(|i| KeyBinding::new(key(MAC[i], WINDOWS[i]), SelectTab(i + 1), None)));
}

fn menus() -> Vec<Menu> {
    let m = |key: &str| SharedString::from(t(&format!("menu.{key}")));
    let menu = |name: SharedString, items: Vec<MenuItem>| Menu { name, items, disabled: false };
    vec![
        menu("Orbiterm".into(), vec![
            MenuItem::action(m("hide"), Hide),
            MenuItem::action(m("hideOthers"), HideOthers),
            MenuItem::separator(),
            MenuItem::action(m("quit"), Quit),
        ]),
        menu(m("title.chat"), vec![
            MenuItem::action(m("newTab"), NewTab),
            MenuItem::action(m("newTabNext"), NewTabNext),
            MenuItem::separator(),
            MenuItem::action(m("splitVertically"), SplitVertically),
            MenuItem::action(m("splitHorizontally"), SplitHorizontally),
            MenuItem::separator(),
            MenuItem::action(m("closePane"), ClosePane),
            MenuItem::action(m("undoClose"), UndoClose),
        ]),
        menu(m("title.edit"), vec![
            MenuItem::action(m("copy"), Copy),
            MenuItem::action(m("paste"), Paste),
            MenuItem::action(m("selectAll"), SelectAll),
            MenuItem::separator(),
            MenuItem::action(m("find"), Find),
            MenuItem::action(m("findNext"), FindNext),
            MenuItem::action(m("findPrevious"), FindPrevious),
            MenuItem::separator(),
            MenuItem::action(m("clearBuffer"), ClearBuffer),
        ]),
        menu(m("title.view"), vec![
            MenuItem::action(m("chatsList"), ToggleChats),
            MenuItem::separator(),
            MenuItem::action(m("biggerText"), BiggerText),
            MenuItem::action(m("smallerText"), SmallerText),
            MenuItem::action(m("defaultText"), DefaultText),
            MenuItem::separator(),
            MenuItem::action(m("fullScreen"), ToggleFullScreen),
            MenuItem::separator(),
            MenuItem::action(m("scrollPageUp"), ScrollPageUp),
            MenuItem::action(m("scrollPageDown"), ScrollPageDown),
            MenuItem::action(m("scrollTop"), ScrollToTop),
            MenuItem::action(m("scrollBottom"), ScrollToBottom),
        ]),
        menu(m("title.window"), {
            let mut items = vec![
                MenuItem::action(m("minimize"), Minimize),
                MenuItem::action(m("zoom"), Zoom),
                MenuItem::separator(),
                MenuItem::action(m("nextTab"), NextTab),
                MenuItem::action(m("previousTab"), PreviousTab),
                MenuItem::action(m("moveTabLeft"), MoveTabLeft),
                MenuItem::action(m("moveTabRight"), MoveTabRight),
                MenuItem::separator(),
                MenuItem::action(m("nextPane"), NextPane),
                MenuItem::action(m("previousPane"), PreviousPane),
                MenuItem::action(m("maximizePane"), MaximizePane),
                MenuItem::separator(),
            ];
            items.extend((1..=9usize).map(|n| MenuItem::action(tp("menu.selectTab", &[("n", &n.to_string())]), SelectTab(n))));
            items
        }),
    ]
}
