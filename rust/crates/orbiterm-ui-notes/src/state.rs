//! The notes the screens share: the library, the sharing over it, who is signed in, the AIs at work in a note, and what the
//! library tells, passed on as events.

use crate::transfer::Files;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_cloud::social;
use orbiterm_notes::library::{Event, Library};
use orbiterm_notes::store::Store;
use orbiterm_notes::sync::Sharing;
use orbiterm_ui::{layer, modes};
use orbiterm_ui::online::{self, Online, OnlineEvent};
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

pub enum NotesEvent {
    /// The list, its order, a name, a pin or a window changed.
    Board,
    /// A note's blocks changed from outside the editor.
    Changed(String),
    Saved(bool),
    Deleted(String),
    /// Out of a shared note: its title and why ("removed", "unshared", "left").
    Gone { id: String, title: String, why: String },
    AiAsked { by: String, need: String },
    /// An AI came to work in a note, waits in it, or went.
    AiHere,
    /// The note belongs to another account than the one signed in.
    OtherAccount(String),
    /// The sharing arrived, or another account signed in.
    Online,
    /// The notes friends invited this account to.
    Invites,
}

/// An AI at work in a note.
#[derive(Clone)]
pub struct AiHere {
    pub id: String,
    pub by: String,
    /// Its terminal's name.
    pub label: String,
    key: String,
    pub since: Instant,
    last: Instant,
    ttl: Duration,
    /// Its change waits for a pause in the user's typing, until then.
    pub waits: Option<Instant>,
    /// The blocks it waits to change.
    pub blocks: Vec<String>,
}

/// Who is signed in.
#[derive(Clone, PartialEq)]
pub struct Me {
    pub id: String,
    pub name: String,
}

pub struct Notes {
    pub lib: Arc<Library>,
    pub sharing: Option<Arc<Sharing>>,
    pub files: Option<Arc<dyn Files>>,
    pub me: Option<Me>,
    /// The API's views of the notes this account is invited to.
    pub invites: Vec<Value>,
    pub ai: Option<AiHere>,
    /// An AI asked for more than it may: who, "read" or "write", when.
    pub asked: Option<(String, String, f64)>,
    seen: Option<(Option<bool>, Option<String>, Option<i64>)>,
    asked_ends: Option<Task<()>>,
    /// Lets an AI that went quiet go.
    ai_ends: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<NotesEvent> for Notes {}

struct Handle(Entity<Notes>);
impl Global for Handle {}

/// Why there are no notes to show.
struct NotOpened(String);
impl Global for NotOpened {}

pub(crate) fn not_opened(cx: &App) -> String {
    cx.try_global::<NotOpened>().map_or_else(String::new, |e| tp("notes.unsaved.title", &[("error", &e.0)]))
}

struct Streamer(bool);
impl Global for Streamer {}

/// Streamer mode: the notes' names and lines are not on the screen. Follows the app's own switch (`modes`) by itself.
pub fn set_streamer(on: bool, cx: &mut App) {
    if streamer(cx) != on {
        cx.set_global(Streamer(on));
        cx.refresh_windows();
    }
}

pub(crate) fn streamer(cx: &App) -> bool {
    cx.try_global::<Streamer>().is_some_and(|s| s.0)
}

/// The note goes to a window of its own, or is back.
pub(crate) fn set_out(id: &str, out: bool, cx: &mut App) {
    if let Some(n) = global(cx) {
        n.update(cx, |n, cx| {
            n.lib.set_out(id, out);
            cx.emit(NotesEvent::Board);
        });
    }
}

/// Opens the notes of this app (its own folder) once; the screens ask for them with `global`. Sharing comes later
/// (`set_sharing`): the notes are here before the server is.
pub fn init(cx: &mut App) -> Option<Entity<Notes>> {
    if let Some(n) = global(cx) {
        return Some(n);
    }
    // The older app's notes could not be brought: a new notebook in their place would hide them for good.
    let opened = match orbiterm_notes::takeover::failed() {
        Some(why) => Err(why),
        None => Library::open(Store::open_default()).map_err(|e| e.to_string()),
    };
    match opened {
        Ok(lib) => Some(install(lib, None, cx)),
        Err(why) => {
            tracing::error!("the notes could not be opened: {why}");
            cx.set_global(NotOpened(why));
            None
        }
    }
}

/// The notes the app holds (and the sharing over them, when it has a server already).
pub fn install(lib: Arc<Library>, sharing: Option<Arc<Sharing>>, cx: &mut App) -> Entity<Notes> {
    // Tab indents in the note: the window's own Tab (the next control) stays out of it.
    cx.bind_keys(["tab", "shift-tab"].map(|k| KeyBinding::new(k, NoAction, Some("NoteEditor"))));
    let rx = lib.events();
    let notes = cx.new(|cx| {
        cx.spawn(async move |this: WeakEntity<Notes>, cx| {
            while let Ok(ev) = rx.recv().await {
                if this.update(cx, |n, cx| n.take(ev, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Notes { lib, sharing: None, files: None, me: None, invites: Vec::new(), ai: None, asked: None, asked_ends: None, seen: None, ai_ends: None, _subs: Vec::new() }
    });
    cx.set_global(Handle(notes.clone()));
    set_streamer(modes::names_on(), cx);
    let modes = modes::global(cx);
    cx.subscribe(&modes, |_, m: &modes::ModesChanged, cx| set_streamer(m.streamer, cx)).detach();
    if let Some(s) = sharing {
        set_sharing(s, cx);
    }
    notes
}

/// The line to the server is up: the notes that are shared get theirs, and notes can be shared.
pub fn set_sharing(sharing: Arc<Sharing>, cx: &mut App) {
    let Some(notes) = global(cx) else { return };
    let online = Online::global(cx);
    notes.update(cx, |n, cx| {
        n.sharing = Some(sharing);
        if let Some(online) = online {
            n._subs = vec![cx.subscribe(&online, |n, _, ev: &OnlineEvent, cx| match ev {
                OnlineEvent::State => n.look_who(cx),
                OnlineEvent::Live(v) if matches!(v.get("type").and_then(Value::as_str), Some("hello" | "note.invite" | "note.invite_gone" | "note.added")) => n.load_invites(cx),
                _ => {}
            })];
            n.look_who(cx);
        }
        cx.emit(NotesEvent::Online);
    });
}

/// How the files of shared notes get to the server and back.
pub fn set_files(files: Arc<dyn Files>, cx: &mut App) {
    if let Some(n) = global(cx) {
        n.update(cx, |n, cx| {
            n.files = Some(files);
            cx.emit(NotesEvent::Online);
        });
    }
}

impl Notes {
    fn take(&mut self, ev: Event, cx: &mut Context<Self>) {
        match ev {
            Event::Board => cx.emit(NotesEvent::Board),
            Event::Changed { id } => {
                // A change landed: the AI that waited, or worked, is done with it.
                if self.ai.as_ref().is_some_and(|a| a.id == id) && self.lib.last_ai().is_some_and(|a| a.id == id && now_ms() - a.at < 3000.0) {
                    self.ai = None;
                    cx.emit(NotesEvent::AiHere);
                }
                cx.emit(NotesEvent::Changed(id));
            }
            Event::Saved(ok) => cx.emit(NotesEvent::Saved(ok)),
            Event::Deleted { id } => cx.emit(NotesEvent::Deleted(id)),
            Event::SharedGone { id, title, why } => {
                if let Some(text) = gone_text(&title, &why) {
                    layer::toast(text, cx);
                }
                cx.emit(NotesEvent::Gone { id, title, why });
            }
            Event::AiAsked { by, need } => {
                let by = if by.is_empty() { t("notes.ai.anAi") } else { by.chars().take(24).collect() };
                self.asked = Some((by.clone(), need.clone(), now_ms()));
                // Told of for an hour, unless the board's AI card was opened before.
                self.asked_ends = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(3600)).await;
                    let _ = this.update(cx, |n, cx| {
                        n.asked = None;
                        cx.emit(NotesEvent::Board);
                    });
                }));
                cx.emit(NotesEvent::AiAsked { by, need });
            }
            Event::AiHere { id, by, state, key, label, ttl, blocks } => self.ai_here(id, by, &state, key, label, ttl, blocks, cx),
            Event::OtherAccount { id } => {
                layer::toast(t("notes.share.otherAccount"), cx);
                cx.emit(NotesEvent::OtherAccount(id));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ai_here(&mut self, id: String, by: String, state: &str, key: String, label: String, ttl: u64, blocks: Vec<String>, cx: &mut Context<Self>) {
        let now = Instant::now();
        match state {
            "idle" => {
                if self.ai.take_if(|a| (id.is_empty() || a.id == id) && (key.is_empty() || a.key == key)).is_none() {
                    return;
                }
            }
            "waiting" => {
                let Some(a) = self.ai.as_mut().filter(|a| a.id == id) else { return };
                a.waits = Some(now + Duration::from_secs(ttl));
                a.blocks = blocks;
                a.last = now;
            }
            _ => {
                // A call without a name of its own (the wait for a pause in the typing) keeps the one it had.
                let was = self.ai.as_ref().filter(|a| a.id == id && a.by == by);
                let since = was.map_or(now, |a| a.since);
                let (key, label) = if key.is_empty() { was.map(|a| (a.key.clone(), a.label.clone())).unwrap_or((key, label)) } else { (key, label) };
                self.ai = Some(AiHere { id, by, label, key, since, last: now, ttl: Duration::from_secs(ttl.clamp(5, 90)), waits: None, blocks: Vec::new() });
            }
        }
        self.ai_ends = self.ai.as_ref().map(|a| {
            let left = a.ttl;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(left).await;
                let _ = this.update(cx, |n, cx| {
                    n.ai = None;
                    cx.emit(NotesEvent::AiHere);
                });
            })
        });
        cx.emit(NotesEvent::AiHere);
    }

    /// Whether another account signed in, or this one got a name: who it is is asked once then.
    fn look_who(&mut self, cx: &mut Context<Self>) {
        let Some(online) = Online::global(cx) else { return };
        let s = &online.read(cx).state;
        let now = (s.registered, s.hacker_name.clone(), s.tag);
        if self.seen.as_ref() == Some(&now) {
            return;
        }
        let signed_in = now.0 == Some(true);
        self.seen = Some(now);
        if !signed_in {
            self.set_me(None, cx);
            return;
        }
        let got = online::ask(cx, social::snapshot);
        cx.spawn(async move |this, cx| {
            let got = got.await;
            let _ = this.update(cx, |n, cx| match got {
                Ok(v) => n.set_people(&v, cx),
                // Asked again when the connection changes.
                Err(_) => n.seen = None,
            });
        })
        .detach();
        self.load_invites(cx);
    }

    /// Somebody signed in from the share sheet: who it is is asked again.
    pub(crate) fn signed_in(&mut self, cx: &mut Context<Self>) {
        self.seen = None;
        self.look_who(cx);
        self.load_invites(cx);
    }

    /// `GET v1/social`'s answer: who this is.
    pub(crate) fn set_people(&mut self, v: &Value, cx: &mut Context<Self>) {
        let text = |k: &str| v.get("me").and_then(|m| m.get(k)).map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_owned)).unwrap_or_default();
        let id = text("id");
        self.set_me((!id.is_empty()).then(|| Me { id, name: text("name") }), cx);
    }

    fn set_me(&mut self, me: Option<Me>, cx: &mut Context<Self>) {
        if self.me == me {
            return;
        }
        if let Some(s) = &self.sharing {
            s.set_account(me.as_ref().map(|m| m.id.clone()));
        }
        self.me = me;
        if self.me.is_none() {
            self.invites.clear();
        }
        cx.emit(NotesEvent::Online);
    }

    pub(crate) fn load_invites(&mut self, cx: &mut Context<Self>) {
        let got = online::ask(cx, social::notes);
        cx.spawn(async move |this, cx| {
            let Ok(v) = got.await else { return };
            let list: Vec<Value> = v.get("notes").and_then(Value::as_array).into_iter().flatten().filter(|n| n.get("pending") == Some(&Value::Bool(true))).cloned().collect();
            let _ = this.update(cx, |n, cx| {
                if n.invites != list {
                    n.invites = list;
                    cx.emit(NotesEvent::Invites);
                }
            });
        })
        .detach();
    }
}

pub fn global(cx: &App) -> Option<Entity<Notes>> {
    cx.try_global::<Handle>().map(|h| h.0.clone())
}

pub fn library(cx: &App) -> Option<Arc<Library>> {
    global(cx).map(|n| n.read(cx).lib.clone())
}

pub fn sharing(cx: &App) -> Option<Arc<Sharing>> {
    global(cx).and_then(|n| n.read(cx).sharing.clone())
}

pub fn files(cx: &App) -> Option<Arc<dyn Files>> {
    global(cx).and_then(|n| n.read(cx).files.clone())
}

/// The account's id.
pub fn me(cx: &App) -> Option<String> {
    global(cx).and_then(|n| n.read(cx).me.as_ref().map(|m| m.id.clone()))
}

/// How many editors hold each note's document in this app.
static HELD: LazyLock<Mutex<HashMap<String, usize>>> = LazyLock::new(Mutex::default);

pub(crate) fn hold(id: &str) {
    *HELD.lock().entry(id.to_owned()).or_default() += 1;
}

/// True when that was the last one.
pub(crate) fn let_go(id: &str) -> bool {
    let mut held = HELD.lock();
    let Some(n) = held.get_mut(id) else { return true };
    *n -= 1;
    if *n == 0 {
        held.remove(id);
        return true;
    }
    false
}

/// What is said when a shared note left this computer.
pub(crate) fn gone_text(title: &str, why: &str) -> Option<String> {
    crate::known(&format!("notes.gone.{why}"))?;
    Some(tp(&format!("notes.gone.{why}"), &[("title", title)]))
}

/// How long `ago` says the same of a time.
pub(crate) fn ago_holds(at: f64) -> Option<Duration> {
    let ms = (now_ms() - at).max(0.0);
    let step = match ms {
        ..3_600_000.0 => 60_000.0,
        ..86_400_000.0 => 3_600_000.0,
        _ => return None,
    };
    Some(Duration::from_millis((step - ms % step) as u64 + 50))
}

/// "just now", "5 min ago", "2 h ago", else the date.
pub fn ago(at: f64) -> String {
    let s = ((now_ms() - at) / 1000.0).max(0.0);
    let count = |n: f64| [("count", (n as i64).to_string())];
    let say = |key: &str, n: f64| tp(key, &count(n).each_ref().map(|(k, v)| (*k, v.as_str())));
    match s {
        ..60.0 => t("common.time.now"),
        ..3600.0 => say("common.time.min", s / 60.0),
        ..86400.0 => say("common.time.hour", s / 3600.0),
        _ => orbiterm_ui::fmt::day_at(at),
    }
}
