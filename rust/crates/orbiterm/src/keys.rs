//! The keys, as the user has them in Settings > Shortcuts, and the menu bar.

use crate::window::{BiggerText, DefaultText, SmallerText, ToggleChats, in_main, show_main};
use crate::workspace::*;
use crate::{accounts, cleanup, desk, joins, ui, worktrees};
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_model::shortcuts::{DASHBOARD_ONLY, PANE_ACTIONS, Platform, Shortcuts, TAB_ACTIONS, split};
use orbiterm_term::terminal::{
    ClearBuffer, Copy, Find, FindNext, FindPrevious, FindSelection, Paste, ScrollLineDown, ScrollLineUp, ScrollPageDown, ScrollPageUp, ScrollToBottom, ScrollToTop, SelectAll,
};
use std::rc::Rc;

actions!(
    app,
    [
        Quit, QuitEndAll, Hide, HideOthers, Minimize, Zoom, ToggleFullScreen, CloseWindow, MergeAllWindows, Dashboard, ReloadDashboard, Settings, CleanUp, NewTerminal, NewWorktree,
        MoveToWorktree, CreatePr, MergeWorktree, DeleteWorktree, ClaudeAccount, NewFile, ShortcutsWheel, EnvFiles, ShowViktoria, KeyboardShortcuts, WhatsNew, Tips
    ]
);

/// The bindings the parts of the app brought before ours: text fields, the editors.
struct Theirs(Vec<KeyBinding>);
impl Global for Theirs {}

/// After every other part has bound its own keys.
pub fn init(cx: &mut App) {
    // A window that is being updated can't be asked for something else at the same time.
    cx.on_action(|_: &Quit, cx| cx.defer(|cx| crate::quit::quit(false, cx)));
    cx.on_action(|_: &QuitEndAll, cx| cx.defer(crate::quit::quit_ending_all));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &Dashboard, cx| cx.defer(show_main));
    cx.on_action(|_: &MergeAllWindows, cx| cx.defer(desk::merge_all));
    cx.on_action(|_: &Settings, cx| in_main(cx, |window, cx| orbiterm_ui_settings::open_settings(None, window, cx)));
    cx.on_action(|_: &WhatsNew, cx| in_main(cx, joins::whats_new));
    cx.on_action(|_: &Tips, cx| in_main(cx, joins::tips));
    cx.on_action(|_: &NewFile, cx| in_main(cx, orbiterm_ui_git::fileedit::new_file));
    cx.on_action(|_: &CleanUp, cx| in_main(cx, cleanup::open));
    cx.on_action(|_: &NewTerminal, cx| in_main(cx, |window, cx| orbiterm_ui_overlay::open_picker(Default::default(), window, cx)));
    cx.on_action(|_: &NewWorktree, cx| in_main(cx, worktrees::new_of_front));
    cx.on_action(|_: &MoveToWorktree, cx| in_main(cx, worktrees::move_front));
    cx.on_action(|_: &CreatePr, cx| in_main(cx, |window, cx| worktrees::ship_front("create", window, cx)));
    cx.on_action(|_: &MergeWorktree, cx| in_main(cx, |window, cx| worktrees::ship_front("merge", window, cx)));
    cx.on_action(|_: &DeleteWorktree, cx| in_main(cx, |window, cx| worktrees::ship_front("delete", window, cx)));
    // The Edit menu's own, where a text field or a note has the keyboard: a terminal takes them itself.
    cx.on_action(|_: &Copy, cx| to_text(gpui_base::input::Copy.boxed_clone(), cx));
    cx.on_action(|_: &Paste, cx| to_text(gpui_base::input::Paste.boxed_clone(), cx));
    cx.on_action(|_: &SelectAll, cx| to_text(gpui_base::input::SelectAll.boxed_clone(), cx));
    cx.on_action(|_: &Find, cx| {
        if !crate::window::find(cx) {
            cx.propagate();
        }
    });
    cx.on_action(|_: &ReloadDashboard, cx| {
        cx.refresh_windows();
        orbiterm_web::map::reload(cx);
        orbiterm_web::mascot::reload(cx);
    });
    cx.on_action(|_: &ShowViktoria, cx| crate::window::in_main(cx, crate::companion::toggle));
    let on_window = |cx: &mut App, act: fn(&mut Window, &mut App)| {
        cx.defer(move |cx| {
            if let Some(w) = cx.active_window() {
                let _ = w.update(cx, |_, window, cx| act(window, cx));
            }
        });
    };
    cx.on_action(move |_: &Minimize, cx| on_window(cx, |w, _| w.minimize_window()));
    cx.on_action(move |_: &Zoom, cx| on_window(cx, |w, _| w.zoom_window()));
    cx.on_action(move |_: &ToggleFullScreen, cx| on_window(cx, |w, _| w.toggle_fullscreen()));
    cx.on_action(move |_: &CloseWindow, cx| on_window(cx, desk::close_window));
    cx.on_action(move |_: &ClaudeAccount, cx| on_window(cx, accounts::menu_of_front));
    cx.on_action(move |_: &ShortcutsWheel, cx| on_window(cx, |window, cx| orbiterm_ui_overlay::open_ring(window.mouse_position(), window, cx)));
    cx.on_action(move |_: &EnvFiles, cx| {
        on_window(cx, |window, cx| {
            let front = desk::Desk::global(cx).read(cx).front(cx);
            if let Some(w) = front {
                w.update(cx, |w, cx| {
                    if let Some(id) = w.front().map(|p| p.view.entity_id()) {
                        w.env_files(id, window, cx);
                    }
                });
            }
        });
    });
    cx.on_action(move |_: &KeyboardShortcuts, cx| on_window(cx, orbiterm_ui_settings::open_cheatsheet));
    macro_rules! of_tabs {
        ($($action:ty)*) => { $(cx.on_action(|a: &$action, cx| to_tabs(a.boxed_clone(), cx));)* };
    }
    of_tabs!(NewTab NewTabNext ClosePane NextTab PreviousTab MoveTabLeft MoveTabRight SelectTab SplitVertically SplitHorizontally NextPane PreviousPane UndoClose);
    of_tabs!(PaneAbove PaneBelow PaneLeft PaneRight DividerUp DividerDown DividerLeft DividerRight MaximizePane MoveTabToNewWindow CopyReply SpeedRead);
    let theirs = cx.key_bindings().borrow().bindings().cloned().collect();
    cx.set_global(Theirs(theirs));
    bind(cx);
}

/// A key or a menu of the tabs, while something beside them has the keyboard (the chats' search): they take it all the same.
fn to_tabs(action: Box<dyn Action>, cx: &mut App) {
    cx.defer(move |cx| {
        let Some(active) = cx.active_window() else { return };
        let Some(tabs) = desk::Desk::global(cx).read(cx).in_window(active) else { return };
        let _ = active.update(cx, |_, window, cx| {
            if !ui::layer::has_sheet(window, cx) && ui::ask::layer(window, cx).is_none() {
                tabs.focus_handle(cx).dispatch_action(action.as_ref(), window, cx);
            }
        });
    });
}

fn to_text(action: Box<dyn Action>, cx: &mut App) {
    cx.defer(move |cx| {
        if let Some(active) = cx.active_window() {
            let _ = active.update(cx, |_, window, cx| window.dispatch_action(action, cx));
        }
    });
}

/// The action with this id in the list of shortcuts.
fn action(id: &str) -> Option<Box<dyn Action>> {
    Some(match id {
        "newTerminal" => NewTerminal.boxed_clone(),
        "newWorktree" => NewWorktree.boxed_clone(),
        "moveToWorktree" => MoveToWorktree.boxed_clone(),
        "createPR" => CreatePr.boxed_clone(),
        "newFile" => NewFile.boxed_clone(),
        "newTab" => NewTab.boxed_clone(),
        "newTabNext" => NewTabNext.boxed_clone(),
        "splitVertically" => SplitVertically.boxed_clone(),
        "splitHorizontally" => SplitHorizontally.boxed_clone(),
        "shortcutsWheel" => ShortcutsWheel.boxed_clone(),
        "envFiles" => EnvFiles.boxed_clone(),
        "copyReply" => CopyReply.boxed_clone(),
        "speedRead" => SpeedRead.boxed_clone(),
        "closePane" => ClosePane.boxed_clone(),
        "closeWindow" => CloseWindow.boxed_clone(),
        "undoClose" => UndoClose.boxed_clone(),
        "nextTab" => NextTab.boxed_clone(),
        "previousTab" => PreviousTab.boxed_clone(),
        "moveTabLeft" => MoveTabLeft.boxed_clone(),
        "moveTabRight" => MoveTabRight.boxed_clone(),
        "moveTabToNewWindow" => MoveTabToNewWindow.boxed_clone(),
        "mergeAllWindows" => MergeAllWindows.boxed_clone(),
        "nextPane" => NextPane.boxed_clone(),
        "previousPane" => PreviousPane.boxed_clone(),
        "paneAbove" => PaneAbove.boxed_clone(),
        "paneBelow" => PaneBelow.boxed_clone(),
        "paneLeft" => PaneLeft.boxed_clone(),
        "paneRight" => PaneRight.boxed_clone(),
        "dividerUp" => DividerUp.boxed_clone(),
        "dividerDown" => DividerDown.boxed_clone(),
        "dividerLeft" => DividerLeft.boxed_clone(),
        "dividerRight" => DividerRight.boxed_clone(),
        "maximizePane" => MaximizePane.boxed_clone(),
        "reloadDashboard" => ReloadDashboard.boxed_clone(),
        "chatsList" => ToggleChats.boxed_clone(),
        "biggerText" => BiggerText.boxed_clone(),
        "smallerText" => SmallerText.boxed_clone(),
        "defaultText" => DefaultText.boxed_clone(),
        "fullScreen" => ToggleFullScreen.boxed_clone(),
        "keyboardShortcuts" => KeyboardShortcuts.boxed_clone(),
        "cleanUp" => CleanUp.boxed_clone(),
        "find" => Find.boxed_clone(),
        "findNext" => FindNext.boxed_clone(),
        "findPrevious" => FindPrevious.boxed_clone(),
        "findSelection" => FindSelection.boxed_clone(),
        "clearBuffer" => ClearBuffer.boxed_clone(),
        "scrollLineUp" => ScrollLineUp.boxed_clone(),
        "scrollLineDown" => ScrollLineDown.boxed_clone(),
        "scrollPageUp" => ScrollPageUp.boxed_clone(),
        "scrollPageDown" => ScrollPageDown.boxed_clone(),
        "scrollTop" => ScrollToTop.boxed_clone(),
        "scrollBottom" => ScrollToBottom.boxed_clone(),
        _ => return None,
    })
}

/// A combo of the settings as GPUI writes it. None: no keys, or a mouse button.
fn keystroke(combo: &str) -> Option<String> {
    let (mods, key) = split(combo);
    if key.is_empty() || key.starts_with("mouse") {
        return None;
    }
    let key = match key {
        "return" => "enter",
        "esc" => "escape",
        "plus" => "+",
        "numsub" => "-",
        k => k,
    };
    let mods = mods.iter().map(|m| if *m == "opt" { "alt-" } else if *m == "cmd" { "cmd-" } else if *m == "ctrl" { "ctrl-" } else { "shift-" });
    Some(mods.collect::<String>() + key)
}

/// Where an action's keys count. On Windows a terminal keeps Ctrl and a letter for the program in it wherever the app has
/// nothing to do with it.
fn context(id: &str) -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        None
    } else if DASHBOARD_ONLY.contains(&id) {
        Some("!Terminal")
    } else if TAB_ACTIONS.contains(&id) {
        Some("tabs")
    } else if PANE_ACTIONS.contains(&id) {
        Some("split")
    } else {
        None
    }
}

/// The keys as they are set now, and the menus that show them.
pub fn bind(cx: &mut App) {
    let keys = Shortcuts::new(Platform::current());
    let mut all: Vec<(String, Box<dyn Action>, Option<&str>)> = Vec::new();
    let mac = cfg!(target_os = "macos");
    let mut add = |on_mac: &str, on_windows: &str, action: Box<dyn Action>, context| {
        all.push(((if mac { on_mac } else { on_windows }).to_owned(), action, context));
    };
    let terminal = Some("Terminal");
    add("cmd-q", "ctrl-shift-q", Quit.boxed_clone(), None);
    add("cmd-m", "alt-f9", Minimize.boxed_clone(), None);
    add("cmd-h", "", Hide.boxed_clone(), None);
    add("alt-cmd-h", "", HideOthers.boxed_clone(), None);
    add("cmd-c", "ctrl-shift-c", Copy.boxed_clone(), terminal);
    add("cmd-v", "ctrl-shift-v", Paste.boxed_clone(), terminal);
    add("cmd-a", "ctrl-shift-a", SelectAll.boxed_clone(), terminal);
    add("", "ctrl-f", Find.boxed_clone(), Some("!Terminal"));
    add("", "ctrl-tab", NextTab.boxed_clone(), Some("tabs"));
    add("", "ctrl-shift-tab", PreviousTab.boxed_clone(), Some("tabs"));
    for n in 1..=9 {
        add(&format!("cmd-{n}"), &format!("ctrl-{n}"), SelectTab(n).boxed_clone(), if mac { None } else { Some("tabs") });
    }
    for a in keys.actions() {
        if let (Some(k), Some(action)) = (keystroke(&keys.combo(a.id)), action(a.id)) {
            all.push((k, action, context(a.id)));
        }
    }
    let bindings: Vec<KeyBinding> = all
        .into_iter()
        .filter(|(k, ..)| !k.is_empty())
        .filter_map(|(k, action, context)| {
            let context = context.and_then(|c| KeyBindingContextPredicate::parse(c).ok()).map(Rc::new);
            KeyBinding::load(&k, action, context, false, None, cx).inspect_err(|e| tracing::warn!("a shortcut can't be used: {k}: {e}")).ok()
        })
        .collect();
    let theirs = cx.global::<Theirs>().0.clone();
    cx.clear_key_bindings();
    cx.bind_keys(theirs);
    cx.bind_keys(bindings);
    cx.set_menus(menus(cx));
}

fn menus(cx: &App) -> Vec<Menu> {
    let m = |key: &str| SharedString::from(t(&format!("menu.{key}")));
    let menu = |name: SharedString, items: Vec<MenuItem>| Menu { name, items, disabled: false };
    // The items named after a shortcut's action; "-" is a line.
    let of = |ids: &[&str]| -> Vec<MenuItem> {
        ids.iter()
            .filter_map(|id| match *id {
                "-" => Some(MenuItem::separator()),
                id => Some(MenuItem::Action { name: m(id), action: action(id)?, os_action: None, checked: false, disabled: false }),
            })
            .collect()
    };
    let mut chat = of(&["newTerminal", "newWorktree", "moveToWorktree", "-", "createPR"]);
    chat.extend([MenuItem::action(m("mergeInto"), MergeWorktree), MenuItem::action(m("deleteWorktree"), DeleteWorktree), MenuItem::separator(), MenuItem::action(m("claudeAccount"), ClaudeAccount)]);
    chat.extend(of(&["-", "newFile", "newTab", "newTabNext", "splitVertically", "splitHorizontally", "shortcutsWheel", "-", "closePane", "closeWindow", "undoClose"]));
    let mut edit = vec![MenuItem::os_action(m("cut"), gpui_base::input::Cut, OsAction::Cut), MenuItem::os_action(m("copy"), Copy, OsAction::Copy)];
    edit.extend(of(&["envFiles", "copyReply", "speedRead"]));
    edit.extend([MenuItem::os_action(m("paste"), Paste, OsAction::Paste), MenuItem::os_action(m("selectAll"), SelectAll, OsAction::SelectAll)]);
    edit.extend(of(&["-", "find", "findNext", "findPrevious", "findSelection", "-", "clearBuffer"]));
    let mut view = vec![MenuItem::action(m("dashboard"), Dashboard)];
    view.extend(of(&["reloadDashboard", "chatsList"]));
    // Not downloaded yet, it leads to her card, which has the button.
    let here = crate::companion::asset(cx).is_none_or(|a| a == orbiterm_ui_settings::MascotAsset::Ready);
    view.push(MenuItem::action(m(if here { "showViktoria" } else { "getViktoria" }), ShowViktoria).checked(here && orbiterm_web::mascot::stored_enabled()));
    view.extend(of(&["-", "biggerText", "smallerText", "defaultText", "-", "fullScreen", "-", "scrollLineUp", "scrollLineDown", "scrollPageUp", "scrollPageDown", "scrollTop", "scrollBottom"]));
    let mut window = vec![MenuItem::action(m("minimize"), Minimize), MenuItem::action(m("zoom"), Zoom)];
    window.extend(of(&[
        "-", "nextTab", "previousTab", "moveTabLeft", "moveTabRight", "moveTabToNewWindow", "mergeAllWindows", "nextPane", "previousPane", "paneAbove", "paneBelow", "paneLeft", "paneRight",
        "dividerUp", "dividerDown", "dividerLeft", "dividerRight", "maximizePane",
    ]));
    window.extend((1..=9usize).map(|n| MenuItem::action(tp("menu.selectTab", &[("n", &n.to_string())]), SelectTab(n))));
    let mut help = vec![MenuItem::action(m("whatsNew"), WhatsNew), MenuItem::action(m("tips"), Tips)];
    help.extend(of(&["keyboardShortcuts"]));
    vec![
        menu("Orbiterm".into(), vec![
            MenuItem::action(m("settings"), Settings),
            MenuItem::action(m("cleanUp"), CleanUp),
            MenuItem::separator(),
            MenuItem::action(m("hide"), Hide),
            MenuItem::action(m("hideOthers"), HideOthers),
            MenuItem::separator(),
            MenuItem::action(m("quit"), Quit),
        ]
        .into_iter()
        // The terminals go on in the session host after a quit: this one ends them too. No key: it ends running work.
        .chain(cfg!(windows).then(|| MenuItem::action(m("quitEndAll"), QuitEndAll)))
        .collect()),
        menu(m("title.chat"), chat),
        menu(m("title.edit"), edit),
        menu(m("title.view"), view),
        menu(m("title.window"), window),
        menu(m("title.help"), help),
    ]
}
