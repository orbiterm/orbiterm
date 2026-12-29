//! Streamer mode and what it is for the screens: the switch, the news of a change, and the engine's data made up the way the
//! dashboard's `Streamer` does it (for the map). The app's own screens make their texts
//! up as they draw (`orbiterm_model::streamer`). Party mode (`party.rs`) puts the names on too. Neither is kept over a restart.

use gpui::*;
use orbiterm_engine::view::{Event, FileView, LastCall, Research, SessionView, StateView};
use orbiterm_engine::model::Pending;
use orbiterm_model::streamer::{self, fake, folder};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

static STREAMER: AtomicBool = AtomicBool::new(false);

/// What a change of either mode tells: `streamer` is whether the names are made up now (streamer mode or party mode on).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModesChanged {
    pub streamer: bool,
    pub party: bool,
}

/// The thing to subscribe to (`modes::global(cx)`), for whatever has to name things again when a mode changes.
pub struct Modes;

impl EventEmitter<ModesChanged> for Modes {}

struct Global_(Entity<Modes>);
impl Global for Global_ {}

/// The one `Modes`, made at the first ask.
pub fn global(cx: &mut App) -> Entity<Modes> {
    if let Some(g) = cx.try_global::<Global_>() {
        return g.0.clone();
    }
    let modes = cx.new(|_| Modes);
    cx.set_global(Global_(modes.clone()));
    modes
}

/// What the user switched on for streamer mode itself (party mode may make the names up as well: `names_on`).
pub fn streamer_wanted() -> bool {
    STREAMER.load(Ordering::Relaxed)
}

/// Whether texts are made up now: streamer mode or party mode.
pub fn names_on() -> bool {
    streamer_wanted() || crate::party::on()
}

pub fn set_streamer(on: bool, cx: &mut App) {
    if STREAMER.swap(on, Ordering::Relaxed) != on {
        changed(cx);
    }
}

/// Either mode changed: the model's streamer flag (what the app's screens ask) follows, and the news goes out.
pub(crate) fn changed(cx: &mut App) {
    let (streamer, party) = (names_on(), crate::party::on());
    streamer::set_on(streamer);
    global(cx).update(cx, |_, cx| cx.emit(ModesChanged { streamer, party }));
    // Whatever shows a name reads it as it draws.
    cx.refresh_windows();
}

// ---------- the dashboard's Streamer, over the engine's data ----------

/// The AI tools' names stay as they are.
const KEEP: [&str; 9] = ["Claude", "Claude Code", "Codex", "Antigravity", "Gemini", "OpenCode", "Aider", "Cursor", "Copilot"];

/// The folders and waiting texts the log's status lines are made of, with their made-up ones (`Streamer.learn`).
static PARTS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

/// A folder made up, and known from then on to the log's status lines.
pub fn learn_folder(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let f = folder(path);
    PARTS.lock().insert(path.to_owned(), f.clone());
    f
}

fn wait(w: &str) -> String {
    if w.is_empty() {
        return String::new();
    }
    let f = fake("wait", w);
    PARTS.lock().insert(w.to_owned(), f.clone());
    f
}

/// Every state is read for what its status lines will say, made up or not: a line logged before the mode came on is made up too.
pub fn learn(state: &StateView) {
    for s in &state.sessions {
        learn_folder(&s.cwd);
        if let Some(w) = &s.waiting_for {
            wait(w);
        }
    }
}

/// A session's or project's name; the AI tools' own names stay.
pub fn name(n: &str) -> String {
    if n.is_empty() || KEEP.contains(&n) { n.to_owned() } else { fake("project", n) }
}

fn branch(b: &str) -> String {
    if b.is_empty() || matches!(b, "main" | "master" | "develop" | "dev" | "trunk") { b.to_owned() } else { fake("branch", b) }
}

/// A tool call's text, as its kind of call has them: a search, a page, a file, a pattern, a command...
fn label(cat: &str, tool: Option<&str>, text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let kind = match cat {
        "web" if tool.is_some_and(|n| !n.is_empty() && n != "WebSearch") => "url",
        "web" => "search",
        "browser" => "url",
        "read" | "edit" => "file",
        "search" => "grep",
        "bash" => "cmd",
        "agent" => "agent",
        "mcp" => "mcp",
        "plan" => "plan",
        _ => "title",
    };
    fake(kind, text)
}

/// A result's few words (200, exit 1) stay; anything longer, an error with a path in it, is made up too.
fn meta(m: &str) -> String {
    let short = m.chars().count() <= 16 && m.chars().all(|c| c.is_ascii_alphanumeric() || " _.:%()#-".contains(c));
    if m.is_empty() || short { m.to_owned() } else { fake("meta", m) }
}

fn call(p: &Pending) -> Pending {
    Pending { l: label(&p.c, Some(&p.n), &p.l), ..p.clone() }
}

/// A session as a screen may show it while the names are made up; its ids stay.
pub fn made_up_session(s: &SessionView) -> SessionView {
    let mut s = s.clone();
    s.name = name(&s.name);
    s.title = fake("title", &s.title);
    s.last_prompt = fake("title", &s.last_prompt);
    s.cwd = learn_folder(&s.cwd);
    s.branch = branch(&s.branch);
    if let Some(wt) = &mut s.wt {
        wt.main = learn_folder(&wt.main);
        wt.top = learn_folder(&wt.top);
        wt.branch = branch(&wt.branch);
        wt.sub = name(&wt.sub);
    }
    s.waiting_for = s.waiting_for.as_deref().map(wait);
    s.pending = s.pending.iter().map(call).collect();
    s.last = s.last.as_ref().map(call);
    for a in &mut s.agents {
        a.desc = fake("agent", &a.desc);
        a.pending = a.pending.iter().map(call).collect();
        a.last = a.last.as_ref().map(call);
    }
    s
}

/// The engine's day with every project, chat, file and command made up (`Streamer.state`). A file keeps its own path as its key
/// (rows, collisions, a cleared panel's counts): only what is shown changes.
pub fn made_up_state(raw: &StateView) -> StateView {
    let mut s = raw.clone();
    s.sessions = raw.sessions.iter().map(made_up_session).collect();
    s.research = raw
        .research
        .iter()
        .map(|r| Research {
            l: fake(if r.kind == "search" { "search" } else { "url" }, &r.l),
            hosts: r.hosts.iter().map(|h| fake("host", h)).collect(),
            m: meta(&r.m),
            ..r.clone()
        })
        .collect();
    s.files = raw.files.iter().map(|f| FileView { short: fake("file", &f.p), ..f.clone() }).collect();
    s.last_by_cat = raw.last_by_cat.iter().map(|(c, v)| (c.clone(), LastCall { l: label(c, None, &v.l), ..v.clone() })).collect();
    s
}

/// A log line made up (`Streamer.event`). The show's own lines are made up already.
pub fn made_up_event(e: &Event) -> Event {
    if e.s.starts_with(crate::party::PREFIX) {
        return e.clone();
    }
    let mut e = e.clone();
    let text = e.l.clone().unwrap_or_default();
    match e.k.as_str() {
        "tool" => {
            let cat = match &e.c {
                Some(orbiterm_engine::view::EventC::Cat(c)) => c.clone(),
                _ => String::new(),
            };
            e.l = e.l.as_ref().map(|l| label(&cat, e.n.as_deref(), l));
            e.m = e.m.as_deref().map(meta);
        }
        "result" => e.m = e.m.as_deref().map(meta),
        "say" | "sys" => e.l = e.l.as_ref().map(|l| fake("reply", l)),
        "state" => {
            // Longest first, so a folder inside another is not cut in two.
            let mut parts: Vec<(String, String)> = PARTS.lock().iter().map(|(a, b)| (a.clone(), b.clone())).collect();
            parts.sort_by_key(|(real, _)| std::cmp::Reverse(real.len()));
            let mut out = text;
            for (real, made) in parts {
                if out.contains(&real) {
                    out = out.replace(&real, &made);
                }
            }
            e.l = Some(out);
        }
        // A prompt, or whatever else has words.
        _ => e.l = e.l.as_ref().filter(|l| !l.is_empty()).map(|l| fake("title", l)),
    }
    e
}
