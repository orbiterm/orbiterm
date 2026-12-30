//! The notes as tools for the AI sessions running in Orbiterm and for Claude Desktop / Dispatch outside it (Swift's NotesTools.swift,
//! Windows' notestools.js). The tools reach the notes only through the one [`Library`], never the files.

use super::agents::{owner_ai, owner_ai_pid};
use super::send::Out;
use super::tools::NOTES_ENVELOPE_NOTE;
use super::{Context, SHARED};
use crate::ai::{self, Mode};
use crate::library::{AgentError, Event, Library};
use crate::mcp::wrap::wrap;
use crate::util::{len16, pretty, sorted_compact, valid_name};
use orbiterm_base::mask::{MASK, redact_more};
use orbiterm_base::text::clip;
use parking_lot::Mutex;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

const READ_MAX: usize = 100_000;
const WRITE_MAX: usize = 20_000;

/// Who is asking: the bridge process, the terminal session hosting it (None outside Orbiterm), and the Claude access mode.
#[derive(Debug, Clone)]
pub struct Caller {
    pub peer: i32,
    pub inside_screen: Option<String>,
    pub hub_mode: String,
}

impl Caller {
    pub fn inside(&self) -> bool {
        self.inside_screen.is_some()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Need {
    Read,
    Write,
}

static ASKED: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static STAMPS: LazyLock<Mutex<HashMap<String, Vec<Instant>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// At most `limit` changes a minute for one terminal.
fn allow(screen: &str, limit: usize) -> bool {
    let mut g = STAMPS.lock();
    let now = Instant::now();
    let list = g.entry(screen.to_owned()).or_default();
    list.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
    if list.len() >= limit {
        return false;
    }
    list.push(now);
    true
}

/// What was asked, never the notes' text (when, who, which tool, how many characters).
fn log(tool: &str, caller: &Caller, ok: bool, chars: usize, note: &str) {
    let mut row = Map::new();
    row.insert("tool".into(), tool.into());
    row.insert("ai".into(), owner_ai(caller.peer).into());
    row.insert("ok".into(), ok.into());
    row.insert("chars".into(), chars.into());
    match &caller.inside_screen {
        Some(s) => row.insert("session".into(), s.clone().into()),
        None => row.insert("outside".into(), true.into()),
    };
    if !note.is_empty() {
        row.insert("note".into(), note.into());
    }
    super::append_log(&orbiterm_base::paths::data().join("notes-ai.log"), row);
}

fn no_note() -> Out {
    (false, "No note has this id. Call notes_list again.".into())
}

fn need_id() -> Out {
    (false, "Give a note id from notes_list.".into())
}

/// Notes the user hid from AI (the eye): read from the app's own copy on every call, never from an AI. Such a note is not listed, and
/// read, changed or pinned by its id it answers exactly as a note that doesn't exist.
fn hidden(ctx: &Context, id: &str) -> bool {
    ctx.library.store.hidden_ids().contains(id) || ctx.library.is_ai_hidden(id)
}

/// The switches as they are now (None: allowed). Asked again right before a change lands.
fn refusal(ctx: &Context, need: Need, caller: &Caller) -> Option<String> {
    if let Some(screen) = &caller.inside_screen {
        if !ctx.host.is_own_session(screen) {
            return Some("Notes are only for AI sessions running in this Orbiterm's own terminals.".into());
        }
    } else if caller.hub_mode == "off" || SHARED.mode() == "off" {
        // Outside Orbiterm (Claude Desktop, Dispatch): the Claude access must be on and asked at every call.
        return Some("Claude Desktop isn't connected to Orbiterm. The user can connect it in Orbiterm: Notes › AI › Claude Desktop.".into());
    }
    let mode = ai::mode();
    if mode == Mode::Off {
        tell_page(ctx, caller, Need::Read);
        return Some("The user hasn't let AI use their notes. They can allow it in Orbiterm: open Notes and click the AI button at the top (or Settings › Privacy).".into());
    }
    if need == Need::Write && mode != Mode::Write {
        tell_page(ctx, caller, Need::Write);
        return Some("The user lets AI read their notes, not change them. They can choose Read and edit in Orbiterm: Notes › AI.".into());
    }
    None
}

/// An AI reached for the notes without being allowed: the board's chip gets a dot (at most once a minute for each AI).
fn tell_page(ctx: &Context, caller: &Caller, need: Need) {
    let by = owner_ai(caller.peer);
    {
        let mut g = ASKED.lock();
        if g.get(&by).is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
            return;
        }
        g.insert(by.clone(), Instant::now());
    }
    ctx.library.announce(Event::AiAsked { by, need: if need == Need::Write { "write" } else { "read" }.into() });
}

/// Mode (Settings), who is calling, and the rate limit for changes.
fn guarded(ctx: &Context, need: Need, caller: &Caller, run: impl FnOnce() -> Out) -> Out {
    if let Some(why) = refusal(ctx, need, caller) {
        return (false, why);
    }
    if need == Need::Write && !allow(caller.inside_screen.as_deref().unwrap_or("outside"), 6) {
        return (false, "Too many changes: at most 6 a minute. Wait a little.".into());
    }
    run()
}

/// How long an AI stays in a note after its last call, in seconds: one from outside Orbiterm, and one of its sessions, which
/// leaves sooner when the session is done (`session_idle`).
const OUTSIDE_STAYS: u64 = 30;
const INSIDE_STAYS: u64 = 90;

/// An AI reached for a note: the screen that holds the note shows it as a member of the note.
fn here(ctx: &Context, id: &str, state: &str, caller: &Caller) {
    let key = owner_ai_pid(caller.peer).map(|p| p.to_string()).unwrap_or_default();
    let label = caller
        .inside_screen
        .as_deref()
        .and_then(|s| ctx.host.shell_pid(s))
        .and_then(orbiterm_base::proc::cwd)
        .and_then(|c| c.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    ctx.library.announce(Event::AiHere { id: id.to_owned(), by: owner_ai(caller.peer), state: state.to_owned(), key: key.clone(), label, ttl: if key.is_empty() { OUTSIDE_STAYS } else { INSIDE_STAYS }, blocks: Vec::new() });
}

/// An AI session is no longer at work: every screen that shows it working in a note lets it go.
pub(super) fn session_idle(library: &Library, pid: i32) {
    library.announce(Event::AiHere { id: String::new(), by: String::new(), state: "idle".into(), key: pid.to_string(), label: String::new(), ttl: 0, blocks: Vec::new() });
}

fn iso(ms: f64) -> String {
    chrono::DateTime::from_timestamp((ms / 1000.0) as i64, 0).map(|d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string()).unwrap_or_default()
}

fn rows(ctx: &Context, caller: &Caller) -> Vec<Map<String, Value>> {
    let all = ctx.library.agent_list();
    // The caller's own project, found once (asked at most every half minute); None for Claude Desktop and the like.
    let place = caller.inside_screen.as_deref().and_then(|s| ctx.host.shell_pid(s)).and_then(orbiterm_base::proc::cwd).and_then(|c| crate::projects::place(&c.to_string_lossy()));
    let tied: Vec<String> = all.iter().filter_map(|n| n.project.as_ref().map(|p| p.0.clone())).collect();
    let windows = ctx.host.note_windows();
    let dashboard_up = ctx.host.dashboard_visible();
    let mut alive: HashMap<String, bool> = HashMap::new();
    all.into_iter()
        .filter(|n| !hidden(ctx, &n.id))
        .map(|n| {
            let mut row = Map::new();
            let win = windows.get(&n.id);
            let in_window = n.in_window || win.is_some();
            let panel = n.pinned_to_dashboard;
            let mut terminal = false;
            row.insert("id".into(), n.id.clone().into());
            row.insert("version".into(), n.version.clone().into());
            row.insert("chars".into(), n.chars.into());
            // Masked before it is cut (the preview was cut at a space, so no secret is cut in it).
            row.insert("title".into(), clip(&redact_more(&n.title), 80).into());
            row.insert("preview".into(), redact_more(&n.preview).into());
            if let Some(m) = &n.shared {
                row.insert("shared".into(), true.into());
                row.insert("members".into(), m.clone().into());
            }
            // The project link is the user's own and personal: the name goes out, never the folder's path.
            match n.project.as_ref().filter(|p| !p.0.is_empty()) {
                Some((dir, name)) => {
                    row.insert("project".into(), clip(&redact_more(name), 60).into());
                    row.insert("thisProject".into(), place.as_ref().is_some_and(|p| crate::projects::covers(dir, &p.folder, &p.root, &tied)).into());
                }
                None => {
                    row.insert("project".into(), Value::Null);
                    row.insert("thisProject".into(), false.into());
                }
            }
            if let Some(session) = &n.session {
                let up = *alive.entry(session.clone()).or_insert_with(|| ctx.host.shell_pid(session).is_some());
                terminal = up;
                let label = n.session_label.as_deref().map(redact_more).unwrap_or_else(|| session.clone());
                row.insert("pinnedTo".into(), format!("{label} ({session})").into());
                row.insert("terminalRunning".into(), up.into());
                row.insert("thisTerminal".into(), (caller.inside_screen.as_deref() == Some(session.as_str())).into());
            } else {
                row.insert("pinnedTo".into(), Value::Null);
                row.insert("thisTerminal".into(), false.into());
            }
            let mut places = vec!["dashboard"];
            if terminal {
                places.insert(0, "terminal");
            }
            if in_window {
                places.insert(0, "screen");
            }
            row.insert("placement".into(), places[0].into());
            row.insert("placements".into(), places.into_iter().collect::<Vec<_>>().into());
            row.insert("shownInDashboardPanel".into(), panel.into());
            row.insert("keepOnTop".into(), if in_window { win.is_some_and(|w| w.0).into() } else { Value::Null });
            row.insert("visible".into(), if in_window { win.is_some_and(|w| w.1) } else { panel && dashboard_up }.into());
            if n.changed > 0.0 {
                row.insert("lastEdited".into(), iso(n.changed).into());
            }
            row
        })
        .collect()
}

fn b(row: &Map<String, Value>, k: &str) -> bool {
    row.get(k).and_then(Value::as_bool) == Some(true)
}

fn list_notes(ctx: &Context, asked: &str, caller: &Caller) -> Out {
    let mut list = rows(ctx, caller);
    let mut elsewhere = 0;
    // Only `all` (and the explicit this_project / this_terminal) leave the project filter; anything else, an unknown word too, is
    // narrowed to this project and the notes with no project first, for a caller inside an Orbiterm terminal.
    let known = ["all", "this_project", "this_terminal", "screen", "terminal", "dashboard", "visible", "hidden"];
    let filter = if known.contains(&asked) { asked } else { "" };
    if caller.inside() && !["all", "this_project", "this_terminal"].contains(&filter) {
        let before = list.len();
        list.retain(|r| b(r, "thisProject") || r.get("project").is_some_and(Value::is_null));
        elsewhere = before - list.len();
    }
    let has = |r: &Map<String, Value>, p: &str| r.get("placements").and_then(Value::as_array).is_some_and(|l| l.iter().any(|x| x.as_str() == Some(p)));
    match filter {
        "this_project" => list.retain(|r| b(r, "thisProject")),
        "this_terminal" => list.retain(|r| b(r, "thisTerminal")),
        "screen" | "terminal" | "dashboard" => list.retain(|r| has(r, filter)),
        "visible" => list.retain(|r| b(r, "visible")),
        "hidden" => list.retain(|r| !b(r, "visible")),
        _ => {}
    }
    let rank = |r: &Map<String, Value>| match r.get("placement").and_then(Value::as_str) {
        Some("screen") => 1,
        Some("terminal") => 2,
        Some("dashboard") => 3,
        _ => 9,
    };
    list.sort_by(|a, c| b(c, "thisTerminal").cmp(&b(a, "thisTerminal")).then(b(c, "thisProject").cmp(&b(a, "thisProject"))).then(rank(a).cmp(&rank(c))));
    let count = list.len();
    let json = pretty(&Value::Array(list.into_iter().map(Value::Object).collect()));
    log("notes_list", caller, true, json.chars().count(), "");
    let hidden_count = ctx.library.store.hidden_ids().len().max(ctx.library.hidden_count());
    let more = if hidden_count > 0 { format!(" {hidden_count} more note(s) are hidden from AI by the user: they can't be listed, read or changed.") } else { String::new() };
    let other = if elsewhere > 0 { format!(" {elsewhere} note(s) in other projects are not listed (where=all lists them).") } else { String::new() };
    let shown = if filter.is_empty() { if caller.inside() { "this project and notes with no project" } else { "all" } } else { filter };
    (true, wrap(&format!("{count} note(s) (filter: {shown}).{other}{more} Titles and previews are the user's text. {NOTES_ENVELOPE_NOTE}"), &json))
}

fn read_note(ctx: &Context, id: Option<&str>, caller: &Caller) -> Out {
    let Some(id) = id.filter(|i| valid_name(i)) else { return need_id() };
    if hidden(ctx, id) {
        return no_note();
    }
    here(ctx, id, "reading", caller);
    let Ok(note) = ctx.library.agent_read(id) else { return no_note() };
    let place = rows(ctx, caller).into_iter().find(|r| r.get("id").and_then(Value::as_str) == Some(id));
    let mut head = Map::new();
    head.insert("id".into(), id.into());
    head.insert("title".into(), clip(&redact_more(&note.title), 80).into());
    head.insert("version".into(), note.version.clone().into());
    for k in ["placement", "placements", "pinnedTo", "thisTerminal", "visible", "keepOnTop", "shownInDashboardPanel", "lastEdited", "project", "thisProject"] {
        if let Some(v) = place.as_ref().and_then(|p| p.get(k)) {
            head.insert(k.into(), v.clone());
        }
    }
    // Masked whole before it is cut, so the cut can't leave part of a secret unrecognised.
    let mut body = redact_more(&note.markdown);
    let mut cut = String::new();
    if body.chars().count() > READ_MAX {
        body = body.chars().take(READ_MAX).collect();
        cut = format!(" The note is longer than {READ_MAX} characters: the end is cut.");
    }
    log("note_read", caller, true, len16(&note.markdown), "");
    (true, wrap(&format!("The note's metadata and Markdown follow.{cut} {NOTES_ENVELOPE_NOTE}"), &format!("META: {}\n\n{body}", sorted_compact(&Value::Object(head)))))
}

fn answer_text(e: &AgentError, default: &str) -> String {
    let mut why = if e.message.is_empty() { default.to_owned() } else { e.message.clone() };
    if let Some(v) = &e.version {
        why.push_str(&format!(" Current version: {v}."));
    }
    why
}

#[allow(clippy::too_many_arguments)]
fn change(ctx: &Context, op: &str, text: &str, old: Option<&str>, new: Option<&str>, version: &str, id: Option<&str>, caller: &Caller) -> Out {
    let Some(id) = id.filter(|i| valid_name(i)) else { return need_id() };
    for s in [Some(text), old, new].into_iter().flatten() {
        if s.chars().count() > WRITE_MAX {
            return (false, format!("That text is longer than {WRITE_MAX} characters. Send it in pieces with note_append."));
        }
    }
    if op == "edit" && (old.is_none() || new.is_none()) {
        return (false, "old_text and new_text are both needed.".into());
    }
    // Same checks and messages as a note that isn't there, so a hidden id can't be told from a deleted one; before anything asks
    // about the note (the mask check below would tell whether a hidden note holds secrets).
    if hidden(ctx, id) {
        return (false, "No note has this id. List the notes again.".into());
    }
    // A note read through the mask has ‹•••› where a secret is: writing that back would destroy the secret.
    if op == "edit" && new.is_some_and(|n| n.contains(MASK)) {
        return (false, "new_text has the mask ‹•••›: masked secrets can't be written. Edit around them.".into());
    }
    // A whole rewrite never carries the mask, and never goes over a note that holds secrets (it would drop them).
    if op == "write" {
        if text.contains(MASK) {
            return (false, "The text has the mask ‹•••›: masked secrets can't be written back. Use note_edit or note_append and edit around them.".into());
        }
        let Some((md, _)) = ctx.library.agent_texts(id) else { return (false, "No note has this id. List the notes again.".into()) };
        if redact_more(&md) != md {
            return (false, "This note holds masked secrets: rewriting it whole would destroy them. Use note_edit or note_append.".into());
        }
    }
    let by = owner_ai(caller.peer);
    if let Some(why) = refusal(ctx, Need::Write, caller) {
        return (false, why);
    }
    here(ctx, id, "writing", caller);
    let r = ctx.library.agent_apply(id, op, text, old.unwrap_or(""), new.unwrap_or(""), version, &by);
    let chars = if op == "edit" { new.unwrap_or("").chars().count() } else { text.chars().count() };
    match r {
        Ok(done) => {
            log(&format!("note_{op}"), caller, true, chars, "");
            let saved = if done.saved { "" } else { " It could not be saved to disk yet; the app will retry." };
            (true, wrap(&format!("Done ({op}). The user sees it now and can undo it with ⌘Z or the Undo link on the note's strip.{saved} {NOTES_ENVELOPE_NOTE}"), &format!("NOTE: {}\nNEW VERSION: {}", clip(&redact_more(&done.title), 60), done.version)))
        }
        Err(e) => {
            log(&format!("note_{op}"), caller, false, chars, &e.code);
            (false, answer_text(&e, "The note couldn't be changed."))
        }
    }
}

fn create_note(ctx: &Context, title: Option<&str>, text: &str, in_project: bool, caller: &Caller) -> Out {
    let Some(title) = title.filter(|t| !t.trim().is_empty()) else { return (false, "title is needed.".into()) };
    if title.chars().count() > 200 || text.chars().count() > WRITE_MAX {
        return (false, format!("That is too long: the title is at most 80 characters and the text at most {WRITE_MAX}. Add the rest with note_append."));
    }
    if title.contains(MASK) || text.contains(MASK) {
        return (false, "The text has the mask ‹•••›: masked secrets can't be written.".into());
    }
    if let Some(why) = refusal(ctx, Need::Write, caller) {
        return (false, why);
    }
    // The folder comes from where the AI's own terminal is, never from the AI's words.
    let mut linked = String::new();
    let mut project: Option<(String, String)> = None;
    if in_project {
        let place = caller.inside_screen.as_deref().and_then(|s| ctx.host.shell_pid(s)).and_then(orbiterm_base::proc::cwd).and_then(|c| crate::projects::place(&c.to_string_lossy()));
        match place.filter(|p| !crate::projects::broad(&p.root)) {
            Some(p) => {
                let name = crate::projects::project_name(&p.root);
                linked = format!(" It is linked to the project {}.", clip(&redact_more(&name), 60));
                project = Some((p.root, name));
            }
            None => linked = " It has no project: you don't run in a project's folder (a terminal in the home folder or a broad folder like Documents is no project).".into(),
        }
    }
    let by = owner_ai(caller.peer);
    let r = ctx.library.agent_create(title, text, &by, project.as_ref().map(|(d, n)| (d.as_str(), n.as_str())));
    let chars = title.chars().count() + text.chars().count();
    match r {
        Ok((id, name, version, saved)) => {
            log("note_create", caller, true, chars, "");
            let saved = if saved { "" } else { " It could not be saved to disk yet; the app will retry." };
            (true, wrap(&format!("Created. It is first on the notes board (placement dashboard), not opened or pinned yet.{linked}{saved} The user can undo it. {NOTES_ENVELOPE_NOTE}"), &format!("ID: {id}\nTITLE: {}\nVERSION: {version}", clip(&redact_more(&name), 80))))
        }
        Err(e) => {
            log("note_create", caller, false, chars, &e.code);
            (false, answer_text(&e, "The note couldn't be created."))
        }
    }
}

fn pin_dashboard(ctx: &Context, id: Option<&str>, unpin: bool, caller: &Caller) -> Out {
    let tool = if unpin { "note_unpin" } else { "note_pin" };
    let mut want: Option<&str> = None;
    if !unpin {
        let Some(id) = id.filter(|i| valid_name(i)) else { return need_id() };
        if hidden(ctx, id) {
            return no_note();
        }
        want = Some(id);
    }
    if let Some(why) = refusal(ctx, Need::Write, caller) {
        return (false, why);
    }
    let r = ctx.library.agent_pin(want, unpin, &owner_ai(caller.peer));
    match r {
        Err(e) => {
            log(tool, caller, false, 0, &e.code);
            match e.code.as_str() {
                "busy" => (false, "The user is typing in the dashboard's note right now. Try again in a few seconds.".into()),
                "locked" => (false, "The note pinned to the dashboard now is not one you may change, so it stays pinned. The user can pin another note themselves.".into()),
                _ => no_note(),
            }
        }
        Ok((nid, title, unchanged)) => {
            log(tool, caller, true, 0, "");
            // A note the user hid from AI is never named here: the app's own list decides, again.
            let name = if hidden(ctx, &nid) { "a note".to_owned() } else { clip(&redact_more(&title), 80) };
            if unchanged {
                return (true, wrap(&if unpin { format!("Nothing to change: the panel already shows the first note on the board. {NOTES_ENVELOPE_NOTE}") } else { format!("That note is already pinned to the dashboard. {NOTES_ENVELOPE_NOTE}") }, &format!("NOTE: {name}")));
            }
            let label = if unpin { format!("Unpinned: the dashboard's panel now shows the board's first note. The user can undo it. {NOTES_ENVELOPE_NOTE}") } else { format!("Pinned: the dashboard's Notes panel now shows this note (shownInDashboardPanel). The user can undo it. {NOTES_ENVELOPE_NOTE}") };
            (true, wrap(&label, &format!("NOTE: {name}")))
        }
    }
}

fn window_note(ctx: &Context, id: Option<&str>, open: bool, keep_on_top: Option<bool>, caller: &Caller) -> Out {
    let Some(id) = id.filter(|i| valid_name(i)) else { return need_id() };
    if hidden(ctx, id) {
        return no_note();
    }
    if let Some(why) = refusal(ctx, Need::Write, caller) {
        return (false, why);
    }
    let tool = if open { "note_show" } else { "note_hide" };
    let busy = (false, "The user is typing in that note right now. Try again in a few seconds.".to_owned());
    // A window being typed in isn't closed or re-layered under the user's keys: it waits for a pause (as note_edit does). Nor is
    // the dashboard's own note taken out to a window of its own.
    let in_window = ctx.host.note_windows().contains_key(id);
    let moves = if in_window { !open || keep_on_top.is_some() } else { open };
    if moves && ctx.library.on_screen(id) && !ctx.library.pause() {
        return busy;
    }
    let title = match ctx.library.agent_window(id) {
        Ok(t) => t,
        Err(_) => {
            log(tool, caller, false, 0, "not_found");
            return no_note();
        }
    };
    // The note checked here; the window itself is the app's (a note hidden meanwhile is checked once more).
    if hidden(ctx, id) {
        return no_note();
    }
    if let Some(why) = refusal(ctx, Need::Write, caller) {
        return (false, why);
    }
    let was_open = ctx.host.note_windows().contains_key(id);
    if open {
        ctx.host.present_note(id, keep_on_top);
    } else {
        ctx.host.close_note(id);
    }
    log(tool, caller, true, 0, "");
    let name = clip(&redact_more(&title), 80);
    let said = if open {
        format!("Opened on the user's screen without taking the keyboard{}.", if keep_on_top == Some(true) { ", floating above all apps" } else { "" })
    } else if was_open {
        "Closed the note's window; the note stays on the board.".to_owned()
    } else {
        "It had no window open.".to_owned()
    };
    (true, wrap(&format!("{said} {NOTES_ENVELOPE_NOTE}"), &format!("NOTE: {name}")))
}

fn pin_terminal(ctx: &Context, id: Option<&str>, pinned: bool, caller: &Caller) -> Out {
    let (Some(id), Some(screen)) = (id.filter(|i| valid_name(i)), caller.inside_screen.as_deref()) else { return need_id() };
    if hidden(ctx, id) {
        return no_note();
    }
    let folder = ctx.host.shell_pid(screen).and_then(orbiterm_base::proc::cwd).and_then(|c| c.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| screen.to_owned());
    let label = format!("{folder} ({})", owner_ai(caller.peer));
    if let Some(why) = refusal(ctx, Need::Write, caller) {
        return (false, why);
    }
    if ctx.library.agent_session(id, if pinned { screen } else { "" }, if pinned { &label } else { "" }).is_err() {
        return no_note();
    }
    log("note_pin_terminal", caller, true, 0, "");
    if pinned { (true, wrap(&format!("Pinned to this terminal. notes_list where=this_terminal finds it. {NOTES_ENVELOPE_NOTE}"), &format!("TERMINAL: {label}"))) } else { (true, "Let go: the note is no longer pinned to a terminal.".into()) }
}

/// Runs a notes tool: the arguments as the AI gave them.
pub fn run(ctx: &Context, tool: &str, args: &Map<String, Value>, caller: &Caller) -> Out {
    let s = |k: &str| args.get(k).and_then(Value::as_str);
    let flag = |k: &str| args.get(k).and_then(Value::as_bool);
    match tool {
        "notes_list" => guarded(ctx, Need::Read, caller, || list_notes(ctx, s("where").unwrap_or(""), caller)),
        "note_read" => guarded(ctx, Need::Read, caller, || read_note(ctx, s("id"), caller)),
        "note_append" => guarded(ctx, Need::Write, caller, || match s("text") {
            Some(t) => change(ctx, "append", t, None, None, "", s("id"), caller),
            None if s("id").is_some_and(valid_name) => (false, "text is needed.".into()),
            None => need_id(),
        }),
        "note_edit" => guarded(ctx, Need::Write, caller, || change(ctx, "edit", "", s("old_text"), s("new_text"), "", s("id"), caller)),
        "note_write" => guarded(ctx, Need::Write, caller, || match s("text") {
            Some(t) => change(ctx, "write", t, None, None, s("version").unwrap_or(""), s("id"), caller),
            None if s("id").is_some_and(valid_name) => (false, "text is needed.".into()),
            None => need_id(),
        }),
        "note_pin_terminal" => guarded(ctx, Need::Write, caller, || pin_terminal(ctx, s("id"), flag("pinned").unwrap_or(true), caller)),
        "note_create" => guarded(ctx, Need::Write, caller, || create_note(ctx, s("title"), s("text").unwrap_or(""), flag("project").unwrap_or(false), caller)),
        "note_pin" => guarded(ctx, Need::Write, caller, || pin_dashboard(ctx, s("id"), false, caller)),
        "note_unpin" => guarded(ctx, Need::Write, caller, || pin_dashboard(ctx, None, true, caller)),
        "note_show" => guarded(ctx, Need::Write, caller, || window_note(ctx, s("id"), true, flag("keepOnTop"), caller)),
        "note_hide" => guarded(ctx, Need::Write, caller, || window_note(ctx, s("id"), false, None, caller)),
        _ => (false, "Unknown tool, or turned off in Orbiterm.".into()),
    }
}

