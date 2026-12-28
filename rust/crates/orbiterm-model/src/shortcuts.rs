//! The keyboard shortcuts the user can change (Settings > Shortcuts): the actions with the keys they come with, or the ones the user
//! set. Kept in the settings under "shortcuts" (action id to combo), as both apps keep them.
//!
//! A combo is its modifiers, then the key, joined by "+". The Mac's: "shift+cmd+n", modifiers in the order ctrl, opt, shift, cmd
//! (iTerm2's keys, mostly). Windows': "ctrl+shift+n", modifiers ctrl, alt, shift (Windows Terminal's way, with the Mac's keys carried
//! over as far as a terminal lets them be). "" takes the keys off an action. The Ring (shortcut wheel) can take a mouse button
//! instead of a key on the Mac: "ctrl+mouse2" (the middle one). The system's own keys (Quit, Hide, Copy, Paste, ...) and the tab keys
//! (Cmd or Ctrl and 1 to 9) stay as they are.

use orbiterm_base::{prefs, t, tp};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

static RECORDING: AtomicBool = AtomicBool::new(false);

/// Whose keys: the Mac's (Cmd, Opt) or Windows' (Ctrl, Alt).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
}

impl Platform {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") { Platform::Mac } else { Platform::Windows }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Action {
    pub id: &'static str,
    /// Short key of the group: `shortcuts.group.<group>`.
    pub group: &'static str,
    pub combo: &'static str,
}

impl Action {
    pub fn group_name(&self) -> String {
        t(&format!("shortcuts.group.{}", self.group))
    }

    pub fn title(&self) -> String {
        t(&format!("shortcuts.{}", self.id))
    }
}

const fn a(id: &'static str, group: &'static str, combo: &'static str) -> Action {
    Action { id, group, combo }
}

/// The Mac's actions, in the order of the list (Shortcuts.swift).
pub const MAC: &[Action] = &[
    // Cmd+N is VS Code's new file (Source Control's editor); a terminal takes Shift+Cmd+N, VS Code's new window.
    a("newTerminal", "chats", "shift+cmd+n"),
    a("newWorktree", "chats", "opt+shift+cmd+n"),
    a("moveToWorktree", "chats", ""),
    // Conductor's key for it; the window in front must be in a worktree.
    a("createPR", "chats", "shift+cmd+p"),
    a("newFile", "editor", "cmd+n"),
    a("newTab", "chats", "cmd+t"),
    a("newTabNext", "chats", "opt+cmd+t"),
    a("splitVertically", "chats", "cmd+d"),
    a("splitHorizontally", "chats", "shift+cmd+d"),
    // Its second way to open (the first is the trackpad's four-finger click): keys, or a mouse button with modifiers.
    a("shortcutsWheel", "chats", "ctrl+mouse2"),
    // The header's env button: the env files under the terminal's folder.
    a("envFiles", "chats", "shift+cmd+e"),
    a("copyReply", "chats", "shift+cmd+c"),
    // Speed reading (RSVP) of the last reply, over the pane; Safari's Reader key.
    a("speedRead", "chats", "shift+cmd+r"),
    a("closePane", "chats", "cmd+w"),
    a("closeWindow", "chats", "shift+cmd+w"),
    a("undoClose", "chats", "shift+cmd+t"),
    a("nextTab", "tabs", "shift+cmd+]"),
    a("previousTab", "tabs", "shift+cmd+["),
    a("moveTabLeft", "tabs", "opt+shift+cmd+["),
    a("moveTabRight", "tabs", "opt+shift+cmd+]"),
    a("moveTabToNewWindow", "tabs", ""),
    a("mergeAllWindows", "tabs", ""),
    a("nextPane", "tabs", "cmd+]"),
    a("previousPane", "tabs", "cmd+["),
    a("paneAbove", "tabs", "opt+cmd+up"),
    a("paneBelow", "tabs", "opt+cmd+down"),
    a("paneLeft", "tabs", "opt+cmd+left"),
    a("paneRight", "tabs", "opt+cmd+right"),
    a("dividerUp", "tabs", "ctrl+cmd+up"),
    a("dividerDown", "tabs", "ctrl+cmd+down"),
    a("dividerLeft", "tabs", "ctrl+cmd+left"),
    a("dividerRight", "tabs", "ctrl+cmd+right"),
    a("maximizePane", "tabs", "shift+cmd+return"),
    a("reloadDashboard", "view", "cmd+r"),
    a("chatsList", "view", "cmd+b"),
    a("biggerText", "view", "cmd+="),
    a("smallerText", "view", "cmd+-"),
    a("defaultText", "view", "cmd+0"),
    a("fullScreen", "view", "cmd+return"),
    // Every shortcut at a glance (Help > Keyboard Shortcuts): no key of its own, it's clicked. Never Cmd+?, the system's.
    a("keyboardShortcuts", "view", ""),
    // Clean Up (the app menu, below Settings): no key of its own, it is clicked.
    a("cleanUp", "view", ""),
    // iTerm2's own: find in the terminal, clear it, move through its history.
    a("find", "terminal", "cmd+f"),
    a("findNext", "terminal", "cmd+g"),
    a("findPrevious", "terminal", "shift+cmd+g"),
    a("findSelection", "terminal", "cmd+e"),
    a("clearBuffer", "terminal", "cmd+k"),
    a("scrollLineUp", "terminal", "cmd+up"),
    a("scrollLineDown", "terminal", "cmd+down"),
    a("scrollPageUp", "terminal", "cmd+pageup"),
    a("scrollPageDown", "terminal", "cmd+pagedown"),
    a("scrollTop", "terminal", "cmd+home"),
    a("scrollBottom", "terminal", "cmd+end"),
];

/// Windows' actions (shortcuts.js): only the ones this app has there. The Mac's keys with Cmd as Ctrl and Opt as Alt, as far as a
/// terminal lets them be: one whose Ctrl key the shell or the AI needs takes Shift as well, and its Shift variant then Alt too. No
/// Ctrl+Alt with a letter alone: that is AltGr on many keyboards.
pub const WINDOWS: &[Action] = &[
    a("newTerminal", "chats", "ctrl+shift+n"),
    a("newFile", "editor", "ctrl+n"),
    // Antigravity approves its subagents' steps with Ctrl+K: in a terminal it runs in, the Ring's keys stay its own.
    a("shortcutsWheel", "chats", "ctrl+k"),
    // Windows Terminal's Ctrl+Shift+T, so Ctrl+T stays Claude Code's (its task list) and Codex's (its transcript).
    a("newTab", "chats", "ctrl+shift+t"),
    a("newTabNext", "chats", "ctrl+alt+shift+n"),
    a("splitVertically", "chats", "ctrl+shift+d"),
    a("splitHorizontally", "chats", "ctrl+alt+shift+d"),
    a("envFiles", "chats", "ctrl+shift+e"),
    a("closePane", "chats", "ctrl+w"),
    a("closeWindow", "chats", "ctrl+shift+w"),
    a("undoClose", "chats", "ctrl+alt+shift+t"),
    a("nextTab", "tabs", "ctrl+shift+]"),
    a("previousTab", "tabs", "ctrl+shift+["),
    a("moveTabLeft", "tabs", "ctrl+alt+shift+["),
    a("moveTabRight", "tabs", "ctrl+alt+shift+]"),
    a("moveTabToNewWindow", "tabs", ""),
    a("mergeAllWindows", "tabs", ""),
    // No keys as they come (Ctrl+] and Ctrl+[ are the terminal's, Ctrl+[ its Esc): Ctrl+Alt and an arrow do it.
    a("nextPane", "tabs", ""),
    a("previousPane", "tabs", ""),
    a("paneAbove", "tabs", "ctrl+alt+up"),
    a("paneBelow", "tabs", "ctrl+alt+down"),
    a("paneLeft", "tabs", "ctrl+alt+left"),
    a("paneRight", "tabs", "ctrl+alt+right"),
    a("dividerUp", "tabs", "ctrl+alt+shift+up"),
    a("dividerDown", "tabs", "ctrl+alt+shift+down"),
    a("dividerLeft", "tabs", "ctrl+alt+shift+left"),
    a("dividerRight", "tabs", "ctrl+alt+shift+right"),
    a("maximizePane", "tabs", "ctrl+shift+return"),
    // No keys as it comes: the Mac's Shift+Cmd+C would be Ctrl+Shift+C here, which is Copy in a terminal.
    a("copyReply", "chats", ""),
    a("speedRead", "chats", "ctrl+shift+r"),
    a("createPR", "chats", "ctrl+shift+p"),
    a("find", "terminal", "ctrl+shift+f"),
    a("findNext", "terminal", "f3"),
    a("findPrevious", "terminal", "shift+f3"),
    a("findSelection", "terminal", ""),
    a("clearBuffer", "terminal", ""),
    a("scrollLineUp", "terminal", "ctrl+shift+up"),
    a("scrollLineDown", "terminal", "ctrl+shift+down"),
    a("scrollPageUp", "terminal", "ctrl+shift+pageup"),
    a("scrollPageDown", "terminal", "ctrl+shift+pagedown"),
    a("scrollTop", "terminal", "ctrl+shift+home"),
    a("scrollBottom", "terminal", "ctrl+shift+end"),
    a("reloadDashboard", "view", "ctrl+r"),
    // The dashboard's only: in a terminal Ctrl+B stays the shell's.
    a("chatsList", "view", "ctrl+b"),
    a("biggerText", "view", "ctrl+="),
    a("smallerText", "view", "ctrl+-"),
    a("defaultText", "view", "ctrl+0"),
    a("fullScreen", "view", "f11"),
    a("keyboardShortcuts", "view", ""),
    a("cleanUp", "view", ""),
];

/// The actions whose keys are the dashboard's only (Windows): in a terminal they stay the shell's.
pub const DASHBOARD_ONLY: &[&str] = &["chatsList", "reloadDashboard"];
/// The tab keys act only in a window with two tabs or more, the pane keys only in a split tab (Windows): elsewhere they stay the
/// shell's.
pub const TAB_ACTIONS: &[&str] = &["nextTab", "previousTab", "moveTabLeft", "moveTabRight"];
pub const PANE_ACTIONS: &[&str] = &["nextPane", "previousPane", "paneAbove", "paneBelow", "paneLeft", "paneRight", "dividerUp", "dividerDown", "dividerLeft", "dividerRight", "maximizePane"];
/// How the Ring's mouse button is set (Windows).
pub const RING_MOUSE: [&str; 3] = ["ctrl", "plain", "off"];

const KEY: &str = "shortcuts";
const FINGERS_KEY: &str = "ringFingers";
const RING_MOUSE_KEY: &str = "ringMouse";
const ESC_KEY: &str = "escClosesTerminal";

/// One row of the settings list.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub group: String,
    pub title: String,
    pub combo: String,
    pub label: String,
    pub changed: bool,
}

/// A key press, as a window reports it: the key by its name in a combo ("n", "]", "up", "f5", "return"), and the modifiers held.
#[derive(Clone, Debug, Default)]
pub struct KeyPress {
    pub key: String,
    pub ctrl: bool,
    /// Option on the Mac, Alt on Windows.
    pub alt: bool,
    pub shift: bool,
    /// Command on the Mac, the Windows key on Windows (which is never part of a shortcut).
    pub meta: bool,
}

/// What a key press does while a new shortcut is being recorded.
#[derive(Clone, Debug, PartialEq)]
pub enum Recording {
    /// Esc: nothing is changed.
    Cancel,
    /// Delete or Backspace: the keys come off.
    Clear,
    Combo(String),
    /// A press that can't be a shortcut: passed over.
    Pass,
}

pub struct Shortcuts {
    pub platform: Platform,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self { platform: Platform::current() }
    }
}

fn is_fkey(k: &str) -> bool {
    k.strip_prefix('f').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A combo as parts: the modifiers and the key ("cmd++" is the plus key).
pub fn split(combo: &str) -> (Vec<&str>, &str) {
    let mut parts: Vec<&str> = combo.split('+').collect();
    if parts.len() >= 2 && parts.last() == Some(&"") {
        parts.pop();
        let n = parts.len() - 1;
        parts[n] = "+";
    }
    let key = parts.pop().unwrap_or("");
    (parts, key)
}

fn mouse_button(key: &str) -> Option<u32> {
    key.strip_prefix("mouse").and_then(|n| n.parse::<u32>().ok()).filter(|n| *n >= 2)
}

fn is_mouse(combo: &str) -> bool {
    combo.rsplit('+').next().is_some_and(|k| mouse_button(k).is_some())
}

impl Shortcuts {
    pub fn new(platform: Platform) -> Self {
        Self { platform }
    }

    pub fn actions(&self) -> &'static [Action] {
        match self.platform {
            Platform::Mac => MAC,
            Platform::Windows => WINDOWS,
        }
    }

    pub fn action(&self, id: &str) -> Option<&'static Action> {
        self.actions().iter().find(|a| a.id == id)
    }

    fn saved() -> BTreeMap<String, String> {
        match prefs::get(KEY) {
            Some(Value::Object(m)) => m.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_owned()))).collect(),
            _ => BTreeMap::new(),
        }
    }

    fn put(all: &BTreeMap<String, String>) {
        prefs::set(KEY, Value::Object(all.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect::<Map<_, _>>()));
    }

    /// The keys an action has now: the user's, else the ones it comes with.
    pub fn combo(&self, id: &str) -> String {
        Self::saved().get(id).cloned().or_else(|| self.action(id).map(|a| a.combo.to_owned())).unwrap_or_default()
    }

    /// Keys the system or the app keeps for itself, with what they do.
    fn reserved(&self, combo: &str) -> Option<String> {
        match self.platform {
            Platform::Mac => {
                let key = match combo {
                    "cmd+q" => "quit",
                    "cmd+h" => "hide",
                    "opt+cmd+h" => "hideOthers",
                    "cmd+c" => "copy",
                    "cmd+v" => "paste",
                    "cmd+a" => "selectAll",
                    "cmd+m" => "minimize",
                    "cmd+," => "settings",
                    _ => return self.tab_digit(combo, "cmd+"),
                };
                Some(t(&format!("shortcuts.reserved.{key}")))
            }
            Platform::Windows => {
                let key = match combo {
                    "ctrl+c" => "copy",
                    "ctrl+v" => "paste",
                    "ctrl+x" => "cut",
                    "ctrl+a" => "selectAll",
                    "ctrl+z" => "undo",
                    "ctrl+y" => "redo",
                    "ctrl+shift+c" => "copyTerm",
                    "ctrl+shift+v" => "pasteTerm",
                    "ctrl+q" => "quit",
                    "ctrl+m" => "minimize",
                    "ctrl+shift+i" => "devtools",
                    "alt+f4" => "altF4",
                    "alt+space" => "altSpace",
                    "alt+tab" => "altTab",
                    "ctrl+esc" => "start",
                    "ctrl+shift+esc" => "taskManager",
                    "ctrl+alt+delete" => "windows",
                    "ctrl+tab" => "nextTab",
                    "ctrl+shift+tab" => "prevTab",
                    _ => return self.tab_digit(combo, "ctrl+"),
                };
                Some(t(&format!("shortcuts.reserved.{key}")))
            }
        }
    }

    /// Cmd or Ctrl and 1 to 9: a window's tabs.
    fn tab_digit(&self, combo: &str, prefix: &str) -> Option<String> {
        let n = combo.strip_prefix(prefix)?;
        (n.len() == 1 && matches!(n.as_bytes()[0], b'1'..=b'9')).then(|| tp("shortcuts.reserved.tab", &[("n", n)]))
    }

    /// Whether a combo is one a key press could have made (Windows' page sends back what it recorded).
    fn valid(&self, combo: &str) -> bool {
        if self.platform == Platform::Mac {
            return true;
        }
        let (mods, key) = split(combo);
        let mut last = -1i32;
        for m in &mods {
            let Some(i) = ["ctrl", "alt", "shift"].iter().position(|x| x == m) else { return false };
            if (i as i32) <= last {
                return false;
            }
            last = i as i32;
        }
        let known = key.len() == 1 && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            || key.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| (1..=24).contains(&n))
            || WIN_KEYS.contains(&key)
            || ["-", "=", "[", "]", "\\", ";", "'", ",", ".", "/", "`"].contains(&key);
        known && (mods.contains(&"ctrl") || mods.contains(&"alt") || is_fkey(key))
    }

    /// Sets an action's keys ("" for none): None, or why not (another action has them, or the system does).
    pub fn set(&self, id: &str, combo: &str) -> Option<String> {
        let Some(action) = self.action(id) else { return Some(t("shortcuts.err.unknown")) };
        match self.platform {
            Platform::Mac => {
                if is_mouse(combo) && id != "shortcutsWheel" {
                    return Some(t("shortcuts.err.mouseOnlyRing"));
                }
            }
            Platform::Windows => {
                if combo.contains("mouse") {
                    return Some(t("shortcuts.err.mouseRow"));
                }
                if !combo.is_empty() && !self.valid(combo) {
                    return Some(t("shortcuts.err.notShortcut"));
                }
            }
        }
        if !combo.is_empty() && !is_mouse(combo) {
            if let Some(what) = self.reserved(combo) {
                return Some(tp("shortcuts.err.reserved", &[("key", &self.label(combo)), ("what", &what)]));
            }
            if let Some(other) = self.actions().iter().find(|x| x.id != id && self.combo(x.id) == combo) {
                return Some(tp("shortcuts.err.taken", &[("key", &self.label(combo)), ("what", &crate::util::lower(&other.title()))]));
            }
        }
        let mut all = Self::saved();
        if combo == action.combo {
            all.remove(id);
        } else {
            all.insert(id.to_owned(), combo.to_owned());
        }
        Self::put(&all);
        None
    }

    /// Back to the keys an action comes with, or (None) everything: the keys, the Esc swap and the Ring's trackpad click (Mac) or
    /// mouse button (Windows).
    pub fn reset(&self, id: Option<&str>) {
        match id {
            Some(id) => {
                let mut all = Self::saved();
                all.remove(id);
                Self::put(&all);
            }
            None => {
                Self::put(&BTreeMap::new());
                prefs::set(ESC_KEY, false);
                // The Ring's own setting goes back with "reset all" (its own row has its own arrow), not with the keys row's.
                prefs::remove(if self.platform == Platform::Mac { FINGERS_KEY } else { RING_MOUSE_KEY });
            }
        }
    }

    // ---------- the Ring ----------

    /// While Settings waits for a shortcut's new keys or mouse button, a press is that and opens nothing.
    pub fn set_recording(on: bool) {
        RECORDING.store(on, Ordering::Relaxed);
    }

    pub fn recording() -> bool {
        RECORDING.load(Ordering::Relaxed)
    }

    /// The fingers that open the Ring with a trackpad click (Mac): 4 (it came so), 3, or 0 for none.
    pub fn ring_fingers() -> i64 {
        let n = prefs::number(FINGERS_KEY).map_or(4, |n| n as i64);
        if [0, 3, 4].contains(&n) { n } else { 4 }
    }

    pub fn set_ring_fingers(n: i64) {
        if n == 4 {
            prefs::remove(FINGERS_KEY);
        } else if n == 0 || n == 3 {
            prefs::set(FINGERS_KEY, n);
        }
    }

    /// The Ring's mouse button (Windows): "ctrl" (as it came), "plain" or "off".
    pub fn ring_mouse() -> String {
        prefs::string(RING_MOUSE_KEY).filter(|m| RING_MOUSE.contains(&m.as_str())).unwrap_or_else(|| "ctrl".into())
    }

    pub fn set_ring_mouse(mode: &str) {
        if RING_MOUSE.contains(&mode) {
            if mode == "ctrl" { prefs::remove(RING_MOUSE_KEY) } else { prefs::set(RING_MOUSE_KEY, mode) }
        }
    }

    /// How the Ring opens now, for its caption: the trackpad click or the mouse button, and the keys set, or where else to find it.
    pub fn ring_hint(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        match self.platform {
            Platform::Mac => {
                if Self::ring_fingers() > 0 {
                    parts.push(tp("shortcuts.ring.fingers", &[("n", &Self::ring_fingers().to_string())]));
                }
            }
            Platform::Windows => match Self::ring_mouse().as_str() {
                "ctrl" => parts.push(t("shortcuts.key.ctrlMiddle")),
                "plain" => parts.push(t("shortcuts.key.middle")),
                _ => {}
            },
        }
        let l = self.label(&self.combo("shortcutsWheel"));
        if !l.is_empty() {
            parts.push(l);
        }
        if !parts.is_empty() {
            return parts.join(&t("shortcuts.ring.or"));
        }
        match self.platform {
            Platform::Mac => format!("{} \u{203a} {}", t("menu.title.chat"), t("menu.shortcutsWheel")),
            Platform::Windows => format!("{} \u{203a} {}", t("menu.title.file"), t("menu.shortcutsWheel")),
        }
    }

    // ---------- Esc closes too ----------

    /// Off until the user turns it on and confirms what Esc still does in Claude, Codex and vim.
    pub fn esc_closes() -> bool {
        prefs::bool(ESC_KEY, false)
    }

    pub fn set_esc_closes(on: bool) {
        prefs::set(ESC_KEY, on);
    }

    // ---------- the list ----------

    pub fn list(&self) -> Vec<Row> {
        self.actions()
            .iter()
            .map(|a| {
                let c = self.combo(a.id);
                Row { id: a.id.into(), group: a.group_name(), title: a.title(), label: self.label(&c), changed: c != a.combo, combo: c }
            })
            .collect()
    }

    /// What Settings' page reads: `{shortcuts, ringFingers | ringMouse, escClose}`.
    pub fn state(&self) -> Value {
        let rows: Vec<Value> = self.list().into_iter().map(|r| json!({"id": r.id, "group": r.group, "title": r.title, "combo": r.combo, "label": r.label, "changed": r.changed})).collect();
        match self.platform {
            Platform::Mac => json!({"shortcuts": rows, "ringFingers": Self::ring_fingers(), "escClose": Self::esc_closes()}),
            Platform::Windows => json!({"shortcuts": rows, "ringMouse": Self::ring_mouse(), "escClose": Self::esc_closes()}),
        }
    }

    // ---------- combos ----------

    /// How a combo reads: the Mac's glyphs (ctrl, opt, shift, cmd and the key: Cmd+T, Shift+Cmd+], Opt+Cmd+Up) or a mouse button, or
    /// Windows' words (Ctrl+Shift+N, Alt+F4).
    pub fn label(&self, combo: &str) -> String {
        if combo.is_empty() {
            return String::new();
        }
        let (mods, key) = split(combo);
        match self.platform {
            Platform::Mac => {
                let glyph = |m: &str| match m {
                    "ctrl" => "\u{2303}",
                    "opt" => "\u{2325}",
                    "shift" => "\u{21e7}",
                    _ => "\u{2318}",
                };
                let m: String = ["ctrl", "opt", "shift", "cmd"].iter().filter(|x| mods.contains(x)).map(|x| glyph(x)).collect();
                if let Some(n) = mouse_button(key) {
                    let name = match n {
                        2 => t("shortcuts.key.middle"),
                        3 => t("shortcuts.key.back"),
                        4 => t("shortcuts.key.forward"),
                        n => tp("shortcuts.key.mouse", &[("n", &(n + 1).to_string())]),
                    };
                    return if m.is_empty() { name } else { format!("{m} + {name}") };
                }
                let k = match key {
                    "up" => "\u{2191}".to_owned(),
                    "down" => "\u{2193}".to_owned(),
                    "left" => "\u{2190}".to_owned(),
                    "right" => "\u{2192}".to_owned(),
                    "return" => "\u{21a9}".to_owned(),
                    "tab" => "\u{21e5}".to_owned(),
                    "space" => t("shortcuts.key.space"),
                    "pageup" => "\u{21de}".to_owned(),
                    "pagedown" => "\u{21df}".to_owned(),
                    "home" => "\u{2196}".to_owned(),
                    "end" => "\u{2198}".to_owned(),
                    k => k.to_uppercase(),
                };
                format!("{m}{k}")
            }
            Platform::Windows => {
                let names = [("ctrl", "Ctrl"), ("alt", "Alt"), ("shift", "Shift")];
                let mut out: Vec<String> = names.iter().filter(|(k, _)| mods.contains(k)).map(|(_, n)| (*n).to_owned()).collect();
                out.push(win_key_label(key));
                out.join("+")
            }
        }
    }

    /// Windows' menu accelerator for a combo ("Ctrl+Shift+N"), None for no keys.
    pub fn accelerator(combo: &str) -> Option<String> {
        if combo.is_empty() {
            return None;
        }
        let (mods, key) = split(combo);
        let names = [("ctrl", "Ctrl"), ("alt", "Alt"), ("shift", "Shift")];
        let mut out: Vec<String> = names.iter().filter(|(k, _)| mods.contains(k)).map(|(_, n)| (*n).to_owned()).collect();
        out.push(
            match key {
                "up" => "Up",
                "down" => "Down",
                "left" => "Left",
                "right" => "Right",
                "pageup" => "PageUp",
                "pagedown" => "PageDown",
                "home" => "Home",
                "end" => "End",
                "return" => "Return",
                "tab" => "Tab",
                "space" => "Space",
                "insert" => "Insert",
                "delete" => "Delete",
                "plus" => "numadd",
                "numsub" => "numsub",
                "esc" => "Escape",
                k => return Some(format!("{}{}{}", out.join("+"), if out.is_empty() { "" } else { "+" }, k.to_uppercase())),
            }
            .to_owned(),
        );
        Some(out.join("+"))
    }

    /// The combo a key press makes, or None when it can't be a shortcut: on the Mac none without Cmd, Ctrl or Opt (the F keys
    /// excepted); on Windows none with the Windows key and none without Ctrl or Alt (the F keys excepted).
    pub fn combo_of(&self, p: &KeyPress) -> Option<String> {
        if p.key.is_empty() {
            return None;
        }
        let mut parts: Vec<&str> = Vec::new();
        match self.platform {
            Platform::Mac => {
                if p.ctrl { parts.push("ctrl") }
                if p.alt { parts.push("opt") }
                if p.shift { parts.push("shift") }
                if p.meta { parts.push("cmd") }
                if !(p.ctrl || p.alt || p.meta || is_fkey(&p.key) && p.key.len() > 1) {
                    return None;
                }
            }
            Platform::Windows => {
                if p.meta {
                    return None;
                }
                if p.ctrl { parts.push("ctrl") }
                if p.alt { parts.push("alt") }
                if p.shift { parts.push("shift") }
                if !(p.ctrl || p.alt || is_fkey(&p.key)) {
                    return None;
                }
            }
        }
        parts.push(&p.key);
        Some(parts.join("+"))
    }

    /// The combo a mouse button makes with the modifiers held (Mac; not the left or right button: they're the mouse's own).
    pub fn mouse_combo(button: u32, p: &KeyPress) -> Option<String> {
        if button < 2 {
            return None;
        }
        let mut parts: Vec<String> = Vec::new();
        if p.ctrl { parts.push("ctrl".into()) }
        if p.alt { parts.push("opt".into()) }
        if p.shift { parts.push("shift".into()) }
        if p.meta { parts.push("cmd".into()) }
        parts.push(format!("mouse{button}"));
        Some(parts.join("+"))
    }

    /// Whether this mouse press opens the Ring (its second way, when that's a mouse button), not while a shortcut is being recorded.
    pub fn wheel_opens(&self, button: u32, p: &KeyPress, recording: bool) -> bool {
        !recording && Self::mouse_combo(button, p).is_some_and(|c| c == self.combo("shortcutsWheel"))
    }

    /// What a key press means while a new shortcut is recorded: Esc cancels, Delete or Backspace takes the keys off, keys that can't
    /// be a shortcut are passed over (ten seconds at most is the window's timer).
    pub fn record(&self, p: &KeyPress) -> Recording {
        let plain = !p.ctrl && !p.alt && !p.shift && !p.meta;
        if plain && (p.key == "esc") {
            Recording::Cancel
        } else if plain && (p.key == "delete" || p.key == "backspace") {
            Recording::Clear
        } else {
            self.combo_of(p).map_or(Recording::Pass, Recording::Combo)
        }
    }

    // ---------- what the windows need (Windows) ----------

    /// A tab or pane key for a terminal window: (action id, needs two tabs rather than a split tab). Ctrl+1 to Ctrl+9 are a window's
    /// tabs ("tab3") and Ctrl+Tab and Ctrl+Shift+Tab the next and the previous one, with the tab keys' rule.
    pub fn window_key(&self, combo: &str) -> Option<(String, bool)> {
        if combo.is_empty() || self.platform != Platform::Windows {
            return None;
        }
        match combo {
            "ctrl+tab" => return Some(("nextTab".into(), true)),
            "ctrl+shift+tab" => return Some(("previousTab".into(), true)),
            _ => {}
        }
        if let Some(n) = combo.strip_prefix("ctrl+").filter(|n| n.len() == 1 && matches!(n.as_bytes()[0], b'1'..=b'9')) {
            return Some((format!("tab{n}"), true));
        }
        self.actions().iter().find(|a| (TAB_ACTIONS.contains(&a.id) || PANE_ACTIONS.contains(&a.id)) && self.combo(a.id) == combo).map(|a| (a.id.to_owned(), TAB_ACTIONS.contains(&a.id)))
    }

    /// What a terminal page needs: the combos the app takes there (not the tab and pane keys: the app takes those before the page when
    /// the window has something for them), the Ring's, the close key's, the Esc swap, and the speed reader's key as the user reads it.
    pub fn for_terminal(&self) -> Value {
        let app: Vec<String> = self
            .actions()
            .iter()
            .filter(|a| !DASHBOARD_ONLY.contains(&a.id) && !TAB_ACTIONS.contains(&a.id) && !PANE_ACTIONS.contains(&a.id))
            .map(|a| self.combo(a.id))
            .filter(|c| !c.is_empty())
            .collect();
        json!({"app": app, "ring": self.combo("shortcutsWheel"), "closePane": self.combo("closePane"), "escClose": Self::esc_closes(),
               "readLabel": self.label(&self.combo("speedRead"))})
    }
}

const WIN_KEYS: [&str; 22] = [
    "up", "down", "left", "right", "pageup", "pagedown", "home", "end", "return", "tab", "space", "insert", "delete", "plus", "numsub", "esc", "-", "=", "[", "]", "\\", ";",
];

fn win_key_label(key: &str) -> String {
    match key {
        "up" => "Up".into(),
        "down" => "Down".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "pageup" => "PgUp".into(),
        "pagedown" => "PgDn".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "return" => "Enter".into(),
        "tab" => "Tab".into(),
        // Key names as printed on the keycaps of the user's keyboard follow its language; only Space is spelled out here.
        "space" => t("shortcuts.key.space"),
        "insert" => "Insert".into(),
        "delete" => "Delete".into(),
        "plus" => "Num +".into(),
        "numsub" => "Num -".into(),
        "esc" => "Esc".into(),
        k => k.to_uppercase(),
    }
}
