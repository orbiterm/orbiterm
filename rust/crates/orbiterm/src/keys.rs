//! The keys, as the user has them in Settings > Shortcuts, and the menu bar.

use crate::window::{BiggerText, DefaultText, SmallerText, ToggleChats, in_main, show_main};
use crate::workspace::*;
use crate::{accounts, cleanup, desk, joins, menustate, native, ui, worktrees};
use gpui::*;
use gpui_base::input::{Backspace, Delete, DeleteToEndOfLine, MoveDown, MoveLeft, MoveRight, MoveUp};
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
        MoveToWorktree, CreatePr, MergeWorktree, DeleteWorktree, ClaudeAccount, NewFile, ShortcutsWheel, EnvFiles, ShowViktoria, KeyboardShortcuts, WhatsNew, Tips, About, BringAllToFront, EndTerminal, SourceControl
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
    cx.on_action(|_: &MergeAllWindows, cx| {
        cx.defer(|cx| {
            let keyed = desk::Desk::global(cx).read(cx).keyed(cx);
            keyed.map_or_else(native::beep, |keyed| desk::merge_all(&keyed, cx));
        })
    });
    cx.on_action(|_: &Settings, cx| in_main(cx, joins::settings));
    cx.on_action(|_: &WhatsNew, cx| in_main(cx, joins::whats_new));
    cx.on_action(|_: &Tips, cx| in_main(cx, joins::tips));
    cx.on_action(|_: &NewFile, cx| in_main(cx, orbiterm_ui_git::fileedit::new_file));
    cx.on_action(|_: &CleanUp, cx| in_main(cx, cleanup::open));
    // There and back to the dashboard.
    cx.on_action(|_: &SourceControl, cx| {
        in_main(cx, |window, cx| {
            let front = crate::pages::frame(cx).and_then(|f| f.front_page(cx));
            if front.is_some_and(|key| key == orbiterm_ui_git::KEY) { crate::home::Home::open(window, cx) } else { orbiterm_ui_git::open(window, cx) }
        })
    });
    cx.on_action(|_: &NewTerminal, cx| in_main(cx, |window, cx| orbiterm_ui_overlay::open_picker(Default::default(), window, cx)));
    cx.on_action(|_: &NewWorktree, cx| in_main(cx, worktrees::new_of_front));
    cx.on_action(|_: &MoveToWorktree, cx| in_main(cx, worktrees::move_front));
    cx.on_action(|_: &CreatePr, cx| in_main(cx, |window, cx| worktrees::ship_front("create", window, cx)));
    cx.on_action(|_: &MergeWorktree, cx| in_main(cx, |window, cx| worktrees::ship_front("merge", window, cx)));
    cx.on_action(|_: &DeleteWorktree, cx| in_main(cx, |window, cx| worktrees::ship_front("delete", window, cx)));
    cx.on_action(|_: &Find, cx| {
        if !crate::window::find(cx) {
            cx.propagate();
        }
    });
    cx.on_action(|_: &ReloadDashboard, cx| {
        cx.refresh_windows();
        orbiterm_map::map::reload(cx);
        orbiterm_mascot::reload(cx);
    });
    cx.on_action(|_: &ShowViktoria, cx| crate::window::in_main(cx, crate::companion::toggle));
    let on_window = |cx: &mut App, act: fn(&mut Window, &mut App)| {
        cx.defer(move |cx| {
            if let Some(w) = in_front(cx) {
                let _ = w.update(cx, |_, window, cx| act(window, cx));
            }
        });
    };
    cx.on_action(move |_: &Minimize, cx| on_window(cx, |w, _| native::minimize(w)));
    cx.on_action(move |_: &Zoom, cx| on_window(cx, |w, _| w.zoom_window()));
    cx.on_action(move |_: &ToggleFullScreen, cx| {
        // A hidden run (pictures, checks) never takes a real display.
        if orbiterm_base::paths::hidden() {
            tracing::warn!("full screen asked (hidden run: not done)");
        } else {
            on_window(cx, |w, _| w.toggle_fullscreen());
        }
    });
    cx.on_action(move |_: &CloseWindow, cx| on_window(cx, desk::close_window));
    cx.on_action(move |_: &ClaudeAccount, cx| on_window(cx, accounts::menu_of_front));
    cx.on_action(move |_: &ShortcutsWheel, cx| on_window(cx, |window, cx| orbiterm_ui_overlay::open_ring(window.mouse_position(), window, cx)));
    cx.on_action(move |_: &EnvFiles, cx| on_window(cx, |window, cx| with_front(window, cx, Workspace::env_files)));
    cx.on_action(move |_: &KeyboardShortcuts, cx| on_window(cx, orbiterm_ui_settings::open_cheatsheet));
    #[cfg(target_os = "macos")]
    cx.on_action(|_: &About, _| native::about());
    // Electron's panel: the system's box with the name and the version under each other.
    #[cfg(not(target_os = "macos"))]
    cx.on_action(move |_: &About, cx| {
        on_window(cx, |window, cx| ui::ask::system(ui::ask::Look::Info).free().say(format!("Orbiterm\r\n{}", crate::server::VERSION), "", window, cx));
    });
    cx.on_action(|_: &BringAllToFront, cx| cx.defer(bring_all_to_front));
    cx.on_action(move |_: &EndTerminal, cx| on_window(cx, |window, cx| with_front(window, cx, Workspace::ask_end)));
    macro_rules! of_tabs {
        ($($action:ty)*) => { $(cx.on_action(|a: &$action, cx| to_tabs(a.boxed_clone(), cx));)* };
    }
    of_tabs!(NewTab NewTabNext ClosePane NextTab PreviousTab MoveTabLeft MoveTabRight SelectTab SplitVertically SplitHorizontally NextPane PreviousPane UndoClose);
    of_tabs!(PaneAbove PaneBelow PaneLeft PaneRight DividerUp DividerDown DividerLeft DividerRight MaximizePane MoveTabToNewWindow CopyReply SpeedRead);
    let theirs = cx.key_bindings().borrow().bindings().cloned().collect();
    cx.set_global(Theirs(theirs));
    // Which items can be used follows the engine's news, the windows and the tabs.
    let hub = crate::hub::Hub::global(cx);
    cx.subscribe(&hub, |_, event: &crate::hub::HubEvent, cx| {
        if matches!(event, crate::hub::HubEvent::State) {
            cx.defer(sync);
        }
    })
    .detach();
    let desk = desk::Desk::global(cx);
    cx.subscribe(&desk, |_, _: &desk::DeskEvent, cx| cx.defer(sync)).detach();
    bind(cx);
}

/// The pages Esc leaves for the dashboard. Source Control has a key of its own (`bind`), Clean Up and the profile leave by themselves.
const LEFT_BY_ESC: [&str; 6] = ["notes", "friends", "themes", orbiterm_ui_profile::leaderboard::KEY, orbiterm_ui_community::inbox::KEY, orbiterm_ui_community::roadmap::KEY];

/// Esc that nothing in the page wanted: back to the dashboard.
pub fn leave_page(ev: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    if ev.keystroke.key != "escape" || ev.keystroke.modifiers.modified() || ui::layer::has_sheet(window, cx) {
        return;
    }
    let front = crate::pages::frame(cx).and_then(|f| f.front_page(cx));
    if front.is_some_and(|key| LEFT_BY_ESC.contains(&key.as_ref())) {
        cx.stop_propagation();
        crate::home::Home::open(window, cx);
    }
}

/// `act` with the terminal at the front of this window, if there is one.
fn with_front(window: &mut Window, cx: &mut App, act: impl FnOnce(&mut Workspace, EntityId, &mut Window, &mut Context<Workspace>)) {
    if let Some(w) = desk::Desk::global(cx).read(cx).in_window(window.window_handle()) {
        w.update(cx, |w, cx| {
            if let Some(id) = w.front().map(|p| p.view.entity_id()) {
                act(w, id, window, cx);
            }
        });
    }
}

fn in_front(cx: &mut App) -> Option<AnyWindowHandle> {
    desk::Desk::global(cx).read(cx).in_front(cx)
}

/// A key or a menu of the tabs, while something beside them has the keyboard (the chats' search): they take it all the same.
fn to_tabs(action: Box<dyn Action>, cx: &mut App) {
    cx.defer(move |cx| {
        let Some(active) = in_front(cx) else { return };
        let Some(tabs) = desk::Desk::global(cx).read(cx).in_window(active) else {
            // From a friend's chat too the Mac's keys go through the windows of terminals.
            let is = |a: &dyn Action| action.partial_eq(a);
            if cfg!(target_os = "macos") && (is(&PreviousTab) || is(&PreviousPane)) {
                desk::next_window(-1, cx);
            } else if cfg!(target_os = "macos") && [&NextTab as &dyn Action, &NextPane, &PaneAbove, &PaneBelow, &PaneLeft, &PaneRight].into_iter().any(is) {
                desk::next_window(1, cx);
            }
            return;
        };
        let _ = active.update(cx, |_, window, cx| {
            if !ui::layer::has_sheet(window, cx) && !ui::ask::is_open(window, cx) {
                tabs.focus_handle(cx).dispatch_action(action.as_ref(), window, cx);
            }
        });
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
        // A key without a context outranks a field's own (it counts as the deepest): a text field that takes Cmd+Return (the
        // commit box, a ship sheet's description) would never see it. As in the web page: the field first, else the menu.
        // In the main window the key counts at the window's own depth, so a field's Return binding comes first and the
        // full screen only when the field lets it pass; elsewhere it counts outside fields.
        // The file editor has some of the panes' keys for itself (lines in and out, cursors above and below).
        if id == "fullScreen" {
            Some("Main || !Input")
        } else if PANE_ACTIONS.contains(&id) {
            Some("!(mode == editor)")
        } else {
            None
        }
    } else if id == "shortcutsWheel" {
        // Antigravity approves its subagents' steps with Ctrl+K: while it runs in a terminal that key is its own (the Ring is
        // still the middle mouse button away).
        Some("!Agy")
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
    add("cmd-q", "ctrl-q", Quit.boxed_clone(), None);
    add("cmd-m", "ctrl-m", Minimize.boxed_clone(), None);
    add("cmd-h", "", Hide.boxed_clone(), None);
    add("alt-cmd-h", "", HideOthers.boxed_clone(), None);
    add("cmd-c", "ctrl-shift-c", Copy.boxed_clone(), terminal);
    add("cmd-v", "ctrl-shift-v", Paste.boxed_clone(), terminal);
    add("cmd-a", "ctrl-shift-a", SelectAll.boxed_clone(), terminal);
    // The window's own Tab (the next control) and Windows' Ctrl+C (the page's text) stay out of a terminal: they are its program's.
    for (on_mac, on_windows) in [("tab", "tab"), ("shift-tab", "shift-tab"), ("", "ctrl-c")] {
        add(on_mac, on_windows, NoAction.boxed_clone(), Some("Terminal && !Input"));
    }
    // A worktree's sheet goes round its own controls, its fields too.
    for key in ["tab", "shift-tab"] {
        for context in ["WorktreeSheet", "WorktreeSheet > Input"] {
            add(key, key, NoAction.boxed_clone(), Some(context));
        }
    }
    add("ctrl-shift-g", "ctrl-shift-g", SourceControl.boxed_clone(), Some("Main && !Terminal"));
    // Esc goes back to the dashboard, but not from a file or a message being written.
    add("escape", "escape", SourceControl.boxed_clone(), Some("SourceControl && !Input"));
    // The pages' text (orbiterm_ui::select); Copy comes with gpui_base for a whole window.
    add("cmd-a", "ctrl-a", SelectAll.boxed_clone(), Some("Main && !Terminal"));
    add("", "ctrl-f", Find.boxed_clone(), Some("!Terminal"));
    add("", "ctrl-tab", NextTab.boxed_clone(), Some("tabs"));
    add("", "ctrl-shift-tab", PreviousTab.boxed_clone(), Some("tabs"));
    for n in 1..=9 {
        add(&format!("cmd-{n}"), &format!("ctrl-{n}"), SelectTab(n).boxed_clone(), if mac { None } else { Some("tabs") });
    }
    // A layout that keeps the terminals in the main window has keys of its own: Herdr T3's, where they are free here. Windows'
    // are behind Ctrl+Alt+Shift: Ctrl+Alt with a letter types a sign on many keyboards.
    {
        use orbiterm_ui_layouts::{Details, GoHome, GoTo, NextAgent, PreviousAgent, SettleFront, ToggleLists, UndoPut};
        let dock = Some("Dock");
        add("cmd-p", "ctrl-alt-shift-p", GoTo.boxed_clone(), dock);
        add("cmd-shift-h", "ctrl-alt-shift-h", GoHome.boxed_clone(), dock);
        add("cmd-shift-l", "ctrl-alt-shift-l", ToggleLists.boxed_clone(), dock);
        add("cmd-shift-s", "ctrl-alt-shift-s", SettleFront.boxed_clone(), dock);
        add("cmd-shift-z", "ctrl-alt-shift-z", UndoPut.boxed_clone(), dock);
        add("cmd-shift-b", "ctrl-alt-shift-b", Details.boxed_clone(), dock);
        add("ctrl-alt-r", "ctrl-alt-shift-r", CleanUp.boxed_clone(), dock);
        // The Mac's ⌘] and ⌘[ get there from a tab with one terminal (`Workspace::step_pane`).
        add("", "ctrl-alt-shift-j", NextAgent.boxed_clone(), dock);
        add("", "ctrl-alt-shift-k", PreviousAgent.boxed_clone(), dock);
    }
    for a in keys.actions() {
        if let (Some(k), Some(action)) = (keystroke(&keys.combo(a.id)), action(a.id)) {
            all.push((k, action, context(a.id)));
        }
    }
    // The keys every text field of a Mac knows (⌃A and ⌃E are there already), but for those the user has a shortcut on.
    if mac {
        let fields: [(&str, Box<dyn Action>); 7] = [
            ("ctrl-b", Box::new(MoveLeft)),
            ("ctrl-f", Box::new(MoveRight)),
            ("ctrl-p", Box::new(MoveUp)),
            ("ctrl-n", Box::new(MoveDown)),
            ("ctrl-d", Box::new(Delete)),
            ("ctrl-h", Box::new(Backspace)),
            ("ctrl-k", Box::new(DeleteToEndOfLine)),
        ];
        for (key, action) in fields {
            if !all.iter().any(|(k, ..)| k == key) {
                all.push((key.to_owned(), action, Some("Input")));
            }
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
    rebuild(cx);
}

/// What the menus were made for: they are made again when it is not so any more.
struct Shown(menustate::State);
impl Global for Shown {}

fn rebuild(cx: &mut App) {
    let now = menustate::now(cx);
    cx.set_global(Shown(now.clone()));
    cx.set_menus(menus(&now, cx));
    native::name_menus(&t("menu.title.window"), &t("menu.title.help"));
}

/// The menus' items can or can't be used: after the news of the engine, the windows and the tabs.
pub fn sync(cx: &mut App) {
    let now = menustate::now(cx);
    if cx.try_global::<Shown>().is_some_and(|s| s.0 == now) {
        return;
    }
    rebuild(cx);
}

fn bring_all_to_front(cx: &mut App) {
    native::bring_all_to_front();
    #[cfg(windows)]
    {
        let active = cx.active_window();
        let others = cx.windows().into_iter().filter(|w| Some(*w) != active && !crate::corner::is(*w, cx)).chain(active);
        for w in others.collect::<Vec<_>>() {
            let _ = w.update(cx, |_, window, _| {
                if window.is_visible() {
                    window.activate_window();
                }
            });
        }
    }
    #[cfg(not(windows))]
    let _ = cx;
}

pub fn menus(now: &menustate::State, cx: &App) -> Vec<Menu> {
    let items = Items { now, cx };
    if cfg!(windows) { items.on_windows() } else { items.on_mac() }
}

fn m(key: &str) -> SharedString {
    t(&format!("menu.{key}")).into()
}

fn menu(name: SharedString, items: Vec<MenuItem>) -> Menu {
    Menu { name, items, disabled: false }
}

/// What the menus are made of, as things stand now.
struct Items<'a> {
    now: &'a menustate::State,
    cx: &'a App,
}

impl Items<'_> {
    /// The items named after a shortcut's action; "-" is a line.
    fn of(&self, ids: &[&str]) -> Vec<MenuItem> {
        let item = |id: &&str| if *id == "-" { Some(MenuItem::separator()) } else { self.item(id) };
        ids.iter().filter_map(item).collect()
    }

    fn item(&self, id: &str) -> Option<MenuItem> {
        let now = self.now;
        let word = match id {
            // Windows says left and right where the Mac says before and after.
            "nextPane" | "previousPane" | "paneLeft" | "paneRight" if cfg!(windows) => format!("{id}.win"),
            "biggerText" if cfg!(windows) => "zoomIn".into(),
            "smallerText" if cfg!(windows) => "zoomOut".into(),
            "defaultText" if cfg!(windows) => "actualSize".into(),
            "fullScreen" if cfg!(windows) => "toggleFullScreen".into(),
            id => id.to_owned(),
        };
        let disabled = match id {
            // Windows' items are always on: they do nothing when there is nothing to move.
            "moveTabToNewWindow" => cfg!(target_os = "macos") && !now.tab_out,
            "mergeAllWindows" => cfg!(target_os = "macos") && !now.merge_all,
            "moveToWorktree" => !now.to_worktree,
            "createPR" => !now.create,
            "copyReply" => cfg!(windows) && !now.reply,
            "speedRead" | "clearBuffer" => cfg!(windows) && !now.terminal,
            id if id.starts_with("find") || id.starts_with("scroll") => cfg!(windows) && !now.terminal,
            _ => false,
        };
        Some(MenuItem::Action { name: m(&word), action: action(id)?, os_action: None, checked: false, disabled })
    }

    fn ship(&self) -> [MenuItem; 2] {
        let now = self.now;
        let item = |name: SharedString, action: Box<dyn Action>, on: bool| MenuItem::Action { name, action, os_action: None, checked: false, disabled: !on };
        [item(now.merge_title.clone().into(), MergeWorktree.boxed_clone(), now.merge), item(m("deleteWorktree"), DeleteWorktree.boxed_clone(), now.delete)]
    }

    fn viktoria(&self) -> MenuItem {
        // Not downloaded yet, it leads to her card, which has the button.
        let here = crate::companion::asset(self.cx).is_none_or(|a| a == orbiterm_ui_settings::MascotAsset::Ready);
        MenuItem::action(m(if here { "showViktoria" } else { "getViktoria" }), ShowViktoria).checked(here && orbiterm_mascot::stored_enabled())
    }

    /// With one Claude account there is nothing to pick.
    fn account(&self) -> Option<MenuItem> {
        self.now.accounts.then(|| MenuItem::action(m("claudeAccount"), ClaudeAccount))
    }

    /// Windows' own five menus: no app menu, and what the Mac has under Chat is in File.
    fn on_windows(&self) -> Vec<Menu> {
        let mut file = self.of(&["newFile", "newTerminal", "newTab", "newTabNext", "splitVertically", "splitHorizontally", "shortcutsWheel"]);
        file.extend([MenuItem::action(m("dashboard"), Dashboard), MenuItem::action(m("settings"), Settings)]);
        file.extend(self.of(&["cleanUp", "-", "createPR"]));
        file.extend(self.ship());
        file.extend(self.of(&["-", "closePane", "closeWindow", "undoClose", "-"]));
        // The terminals go on in the session host after a quit: the second ends them too. No key: it ends running work.
        file.extend([MenuItem::action(m("quit.win"), Quit), MenuItem::action(m("quitEndAll"), QuitEndAll)]);
        let mut edit = vec![
            MenuItem::os_action(m("undo"), gpui_base::input::Undo, OsAction::Undo),
            MenuItem::os_action(m("redo"), gpui_base::input::Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action(m("cut"), gpui_base::input::Cut, OsAction::Cut),
            MenuItem::os_action(m("copy"), Copy, OsAction::Copy),
            MenuItem::os_action(m("paste"), Paste, OsAction::Paste),
            MenuItem::os_action(m("selectAll"), SelectAll, OsAction::SelectAll),
        ];
        edit.extend(self.of(&["-", "copyReply", "speedRead", "-", "find", "findNext", "findPrevious", "findSelection", "-", "clearBuffer"]));
        let mut view = self.of(&["chatsList"]);
        view.push(self.viktoria());
        view.extend(self.of(&[
            "reloadDashboard", "-", "biggerText", "smallerText", "defaultText", "-", "fullScreen", "-", "scrollLineUp", "scrollLineDown", "scrollPageUp", "scrollPageDown", "scrollTop", "scrollBottom",
        ]));
        let mut window = vec![MenuItem::action(m("minimize"), Minimize)];
        window.extend(self.of(&["envFiles"]));
        window.extend(self.account());
        // The terminal's End, asked first as its button.
        window.push(MenuItem::action(m("endTerminal"), EndTerminal));
        window.extend(self.of(&[
            "-", "nextTab", "previousTab", "moveTabLeft", "moveTabRight", "moveTabToNewWindow", "mergeAllWindows", "-", "nextPane", "previousPane", "paneAbove", "paneBelow", "paneLeft", "paneRight",
            "dividerUp", "dividerDown", "dividerLeft", "dividerRight", "maximizePane", "-",
        ]));
        window.push(MenuItem::action(m("bringAllToFront"), BringAllToFront));
        let mut help = self.of(&["keyboardShortcuts", "-"]);
        help.push(MenuItem::action(m("about"), About));
        vec![menu(m("title.file"), file), menu(m("title.edit"), edit), menu(m("title.view"), view), menu(m("title.window"), window), menu(m("title.help"), help)]
    }

    fn on_mac(&self) -> Vec<Menu> {
        let mut chat = self.of(&["newTerminal", "newWorktree", "moveToWorktree"]);
        chat.extend(self.account());
        chat.extend(self.of(&["-", "createPR"]));
        chat.extend(self.ship());
        chat.extend(self.of(&["-", "newFile", "newTab", "newTabNext", "splitVertically", "splitHorizontally", "shortcutsWheel", "-", "closePane", "closeWindow", "undoClose"]));
        let mut edit = vec![MenuItem::os_action(m("cut"), gpui_base::input::Cut, OsAction::Cut), MenuItem::os_action(m("copy"), Copy, OsAction::Copy)];
        edit.extend(self.of(&["envFiles", "copyReply", "speedRead"]));
        edit.extend([MenuItem::os_action(m("paste"), Paste, OsAction::Paste), MenuItem::os_action(m("selectAll"), SelectAll, OsAction::SelectAll)]);
        edit.extend(self.of(&["-", "find", "findNext", "findPrevious", "findSelection", "-", "clearBuffer"]));
        let mut view = vec![MenuItem::action(m("dashboard"), Dashboard)];
        view.extend(self.of(&["reloadDashboard", "chatsList"]));
        view.push(self.viktoria());
        view.extend(self.of(&["-", "biggerText", "smallerText", "defaultText", "-", "fullScreen", "-", "scrollLineUp", "scrollLineDown", "scrollPageUp", "scrollPageDown", "scrollTop", "scrollBottom"]));
        let mut window = vec![MenuItem::action(m("minimize"), Minimize), MenuItem::action(m("zoom"), Zoom)];
        window.extend(self.of(&[
            "-", "nextTab", "previousTab", "moveTabLeft", "moveTabRight", "moveTabToNewWindow", "mergeAllWindows", "nextPane", "previousPane", "paneAbove", "paneBelow", "paneLeft", "paneRight",
            "dividerUp", "dividerDown", "dividerLeft", "dividerRight", "maximizePane",
        ]));
        window.extend((1..=9usize).map(|n| MenuItem::action(tp("menu.selectTab", &[("n", &n.to_string())]), SelectTab(n))));
        window.extend([MenuItem::separator(), MenuItem::action(m("bringAllToFront"), BringAllToFront)]);
        let mut help = vec![MenuItem::action(m("whatsNew"), WhatsNew), MenuItem::action(m("tips"), Tips)];
        help.extend(self.of(&["keyboardShortcuts"]));
        let app = vec![
            MenuItem::action(m("about"), About),
            MenuItem::separator(),
            MenuItem::action(m("settings"), Settings),
            MenuItem::action(m("cleanUp"), CleanUp),
            MenuItem::separator(),
            MenuItem::action(m("hide"), Hide),
            MenuItem::action(m("hideOthers"), HideOthers),
            MenuItem::separator(),
            MenuItem::action(m("quit"), Quit),
        ];
        vec![
            menu("Orbiterm".into(), app),
            menu(m("title.chat"), chat),
            menu(m("title.edit"), edit),
            menu(m("title.view"), view),
            menu(m("title.window"), window),
            menu(m("title.help"), help),
        ]
    }
}
