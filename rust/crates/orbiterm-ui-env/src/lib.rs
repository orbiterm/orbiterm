//! Orbiterm's env screens: the editor over a terminal, the hub of shares and invites, the share sheet and the history. All the
//! rules live in `orbiterm-env`; this crate draws them and gives them the app's server line.
//!
//! The app calls `init`, then `editor` (the view over a pane), `open_hub`, `invite`, `side_row`, `unsaved`, `unseen`, `dirty` and
//! `ask_save`, `set_active` and `kick`, and tells the screens where terminals open with `set_host`. The folders of the app's
//! terminals, the profile's name and the streamer mode are followed here.

mod client;
mod clipboard;
mod editor;
mod history;
mod hub;
mod icons;
mod kit;
mod link;
mod people;
mod sheet;
mod side;
mod text;
mod track;

pub use client::{CloudEnv, Own};
pub use editor::{Closed, EnvEditor};
pub use hub::HubPage;
pub use orbiterm_env::EnvSync;
pub use orbiterm_env::hub::Feed;
pub use side::{SideFeed, side_row};

use gpui::*;
use orbiterm_base::t;
use orbiterm_env::actions::ShareOpen;
use orbiterm_env::{EnvClient, EnvEvent};
use orbiterm_ui::hub::{Hub, HubEvent};
use orbiterm_ui::online::{Online, OnlineEvent};
use orbiterm_ui::{ask, modes};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// What the screens need from the app's windows: showing a project's env over its terminal.
pub trait Host {
    /// Opens the env view of the project at `folder` over the terminal that is in it (a new terminal when none is).
    fn open_env(&self, folder: &str, window: &mut Window, cx: &mut App);
}

struct Env {
    sync: Arc<EnvSync>,
    /// Counts `Changed`: the screens observe it.
    rev: u64,
    host: Option<Rc<dyn Host>>,
    editors: Vec<WeakEntity<EnvEditor>>,
    own: Arc<Mutex<Own>>,
    side: Entity<SideFeed>,
    /// The file that was open in a folder over a terminal, by the terminal's session and the folder: it opens again there.
    last: HashMap<(String, String), String>,
}

struct Global_(Entity<Env>);
impl Global for Global_ {}

fn env(cx: &App) -> Entity<Env> {
    cx.global::<Global_>().0.clone()
}

/// The panel the screens read: for the app's own calls, and for a program that draws the screens.
pub fn sync(cx: &App) -> Arc<EnvSync> {
    env(cx).read(cx).sync.clone()
}

pub(crate) fn rev_source(cx: &App) -> Entity<Env> {
    env(cx)
}

fn editors(cx: &App) -> Vec<Entity<EnvEditor>> {
    env(cx).read(cx).editors.iter().filter_map(WeakEntity::upgrade).collect()
}

/// Takes the app's server line (signed in with `Online`) and starts the env panel. Call it once, after `Online::init`.
pub fn init(replaces: bool, cx: &mut App) {
    let own: Arc<Mutex<Own>> = Arc::default();
    let hub = Hub::global(cx);
    let engine = hub.read(cx).engine.clone();
    own.lock().open_folders = hub.read(cx).shell_dirs();
    let mine = own.clone();
    cx.subscribe(&hub, move |hub, event: &HubEvent, cx| {
        if matches!(event, HubEvent::State) {
            let dirs = hub.read(cx).shell_dirs();
            let mut own = mine.lock();
            if own.open_folders != dirs {
                own.open_folders = dirs;
            }
        }
    })
    .detach();
    let line: Arc<dyn EnvClient> = match Online::global(cx) {
        Some(online) => {
            let name = |online: &Entity<Online>, own: &Mutex<Own>, cx: &App| {
                let state = &online.read(cx).state;
                let mut own = own.lock();
                (own.name, own.tag) = (state.hacker_name.clone(), state.tag);
            };
            name(&online, &own, cx);
            let mine = own.clone();
            cx.subscribe(&online, move |online, event: &OnlineEvent, cx| {
                if matches!(event, OnlineEvent::State) {
                    name(&online, &mine, cx);
                }
            })
            .detach();
            Arc::new(CloudEnv { client: online.read(cx).cloud.client().clone(), own: own.clone(), recent: Box::new(move |n| engine.recent_folders(n).into_iter().map(|f| f.0).collect()) })
        }
        None => Arc::new(Offline),
    };
    init_with(line, own, replaces, cx);
}

/// The same with a line of the caller's own (a program that draws the screens without a server).
pub fn init_with(line: Arc<dyn EnvClient>, own: Arc<Mutex<Own>>, replaces: bool, cx: &mut App) {
    orbiterm_env::streamer::set_on(modes::names_on());
    let (sync, events) = EnvSync::new(line);
    if let Some(online) = Online::global(cx) {
        let live = sync.clone();
        cx.subscribe(&online, move |_, event: &OnlineEvent, _| {
            // The line carries every kind of news; only the env's (and "hello": it is up again) are this panel's.
            if let OnlineEvent::Live(v) = event
                && v["type"].as_str().is_some_and(|k| k == "hello" || k.starts_with("env."))
            {
                live.handle_live(&v.to_string());
            }
        })
        .detach();
    }
    let side = cx.new(|_| SideFeed::default());
    let env = cx.new(|cx| {
        cx.spawn(async move |this: WeakEntity<Env>, cx| {
            while let Ok(EnvEvent::Changed) = events.recv().await {
                let heard = this.update(cx, |env: &mut Env, cx| {
                    env.rev += 1;
                    let sync = env.sync.clone();
                    env.side.update(cx, |side, cx| side.look(&sync, cx));
                    cx.notify();
                });
                if heard.is_err() {
                    break;
                }
            }
        })
        .detach();
        Env { sync: sync.clone(), rev: 0, host: None, editors: Vec::new(), own, side, last: HashMap::new() }
    });
    cx.set_global(Global_(env));
    let modes = modes::global(cx);
    cx.subscribe(&modes, |_, m: &modes::ModesChanged, cx| streamer_changed(m.streamer, cx)).detach();
    if replaces {
        sync.replace_installed();
    }
    sync.start();
}

/// A line that never answers: the screens of a program without a server.
struct Offline;
impl EnvClient for Offline {
    fn request(&self, _: &str, _: &str, _: Option<&serde_json::Value>) -> orbiterm_env::ApiReply {
        orbiterm_env::ApiReply::offline()
    }
    fn host_key(&self) -> String {
        "offline".into()
    }
}

/// Where the app opens a project's env: `Host::open_env`. Without one, a terminal opens in the folder.
pub fn set_host(host: Rc<dyn Host>, cx: &mut App) {
    env(cx).update(cx, |e, _| e.host = Some(host));
}

pub(crate) fn open_env(folder: &str, window: &mut Window, cx: &mut App) {
    match env(cx).read(cx).host.clone() {
        Some(h) => h.open_env(folder, window, cx),
        None => {
            if let Some(frame) = orbiterm_ui::pages::frame(cx) {
                frame.open_terminal(std::path::Path::new(folder), None, window, cx);
            }
        }
    }
}

/// The env view over a pane: the project at `folder`. It draws itself, emits `Closed` when it wants the terminal back, and
/// keeps its unsaved edits until `ask_save` or its own question. `session` names the terminal: the file left open there opens
/// again.
pub fn editor(folder: &str, session: &str, window: &mut Window, cx: &mut App) -> Entity<EnvEditor> {
    let (sync, last) = {
        let e = env(cx).read(cx);
        (e.sync.clone(), e.last.get(&(session.to_owned(), folder.to_owned())).cloned())
    };
    let view = cx.new(|cx| EnvEditor::new(sync, folder, session, last, window, cx));
    env(cx).update(cx, |e, _| {
        e.editors.retain(|w| w.upgrade().is_some());
        e.editors.push(view.downgrade());
    });
    view
}

/// The file open over a terminal now.
pub(crate) fn remember(session: &str, folder: &str, file: Option<String>, cx: &mut App) {
    let key = (session.to_owned(), folder.to_owned());
    if let Some(file) = file.filter(|f| env(cx).read(cx).last.get(&key) != Some(f)) {
        // Not a change to draw: no notify.
        env(cx).update(cx, |e, _| e.last.insert(key, file));
    }
}

/// Whether any env view holds edits that are not saved.
pub fn dirty(cx: &App) -> bool {
    editors(cx).iter().any(|e| e.read(cx).dirty())
}

/// Whether the env view of this folder holds unsaved edits (the head's button shows a dot).
pub fn unsaved(folder: &str, cx: &App) -> bool {
    env(cx).read(cx).editors.iter().filter_map(WeakEntity::upgrade).any(|e| e.read(cx).folder() == folder && e.read(cx).dirty())
}

/// A friend changed this folder's shared env and it was not looked at yet (a dot on the button).
pub fn unseen(folder: &str, cx: &App) -> bool {
    env(cx).read(cx).sync.has_unseen(folder)
}

/// How many people this folder's env is shared with (0: not shared).
pub fn count(folder: &str, cx: &App) -> usize {
    let sync = sync(cx);
    sync.link_for(folder).map_or(0, |l| sync.shared_with(&l.share).len())
}

/// Invites waiting for an answer: the badge on the hub's button.
pub fn badge(cx: &App) -> usize {
    feed(cx).invites
}

/// The shares and invites in names and counts, as the row in the chats list says them (`side_feed` tells when they change).
pub fn feed(cx: &App) -> Feed {
    env(cx).read(cx).side.read(cx).feed()
}

/// Notifies when what `side_row`, `feed` and `badge` say changes: whoever draws them observes it.
pub fn side_feed(cx: &App) -> Entity<SideFeed> {
    env(cx).read(cx).side.clone()
}

/// The one who asked is always told: when nobody answers any more (the window is gone), the answer is no.
struct Go(Option<Box<dyn FnOnce(bool)>>);

impl Go {
    fn tell(mut self, ok: bool) {
        if let Some(f) = self.0.take() {
            f(ok);
        }
    }
}

impl Drop for Go {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f(false);
        }
    }
}

/// For a quit or a close: asks about each env file with unsaved edits, then calls `then(true)` when the app may go on, or
/// `then(false)` when the user said Cancel (or a save failed). It is always called.
pub fn ask_save(then: impl FnOnce(bool) + 'static, window: &mut Window, cx: &mut App) {
    ask_each(editors(cx), Go(Some(Box::new(then))), window, cx);
}

fn ask_each(mut left: Vec<Entity<EnvEditor>>, go: Go, window: &mut Window, cx: &mut App) {
    let Some(view) = left.pop() else { return go.tell(true) };
    let win = window.window_handle();
    EnvEditor::settle(&view, window, cx, move |ok, cx| {
        if !ok {
            return go.tell(false);
        }
        // Not from inside the question: its window may still be at work.
        cx.defer(move |cx| {
            let _ = win.update(cx, |_, window, cx| ask_each(left, go, window, cx));
        });
    });
}

/// The share sheet over this window (a program that draws the screens opens it by itself).
pub fn open_share_sheet(folder: &str, window: &mut Window, cx: &mut App) {
    sheet::open(folder, window, cx);
}

/// The page of shares and invites.
pub fn open_hub(window: &mut Window, cx: &mut App) {
    hub::open(window, cx);
}

/// The hub with one share chosen, its people in front.
pub fn open_hub_at(share: &str, window: &mut Window, cx: &mut App) {
    hub::open_at(share, window, cx);
}

/// The answer to an invite in a notification or the inbox: "Open" shows the hub where its files go (nothing is accepted yet),
/// "Decline" says no to it. Nothing happens when it no longer waits.
pub fn invite(id: &str, open: bool, window: &mut Window, cx: &mut App) {
    let (tx, rx) = async_channel::bounded(1);
    sync(cx).invite(id, open, move |r| {
        let _ = tx.send_blocking(r);
    });
    let win = window.window_handle();
    cx.spawn(async move |cx| {
        let Ok(answer) = rx.recv().await else { return };
        cx.update(|cx| match answer {
            Ok(share) => {
                let _ = win.update(cx, |_, window, cx| hub::open_invite(&share.id, window, cx));
            }
            Err(e) => orbiterm_ui::layer::toast_error(e.render(), cx),
        });
    })
    .detach();
}

/// The Share button of a project: the sheet, its people, or why neither can open.
pub fn share_button(folder: &str, window: &mut Window, cx: &mut App) {
    let (tx, rx) = async_channel::bounded(1);
    sync(cx).open_share(folder, move |o| {
        let _ = tx.send_blocking(o);
    });
    let (win, folder) = (window.window_handle(), folder.to_owned());
    cx.spawn(async move |cx| {
        let Ok(open) = rx.recv().await else { return };
        cx.update(|cx| {
            let _ = win.update(cx, |_, window, cx| match open {
                ShareOpen::OtherApp => ask::say(t("env.share.otherApp.title"), t("env.share.otherApp.text"), window, cx),
                ShareOpen::NeedSignIn => ask::say(t("env.share.sheet.title"), t("env.share.signIn"), window, cx),
                ShareOpen::Manage(s) => open_hub_at(&s.id, window, cx),
                ShareOpen::Sheet => sheet::open(&folder, window, cx),
            });
        });
    })
    .detach();
}

/// The app is in front (or not): the panel looks for changes faster in front.
pub fn set_active(active: bool, cx: &App) {
    env(cx).read(cx).sync.set_active(active);
}

/// Looks for changes now (a window came forward, a terminal moved to another folder).
pub fn kick(cx: &App) {
    env(cx).read(cx).sync.kick();
}

/// The folders terminals are in now (the panel looks for where a share lives among them). `init` follows the app's own terminals
/// by itself: this is for a caller that knows them sooner.
pub fn set_folders(folders: Vec<String>, cx: &App) {
    env(cx).read(cx).own.lock().open_folders = folders;
}

/// Streamer mode changed: every open screen hides or shows its values. `init` follows `orbiterm_ui::modes` by itself.
pub fn streamer_changed(on: bool, cx: &mut App) {
    orbiterm_env::streamer::set_on(on);
    for v in editors(cx) {
        v.read(cx).model().streamer_changed();
    }
    hub::streamer_changed(on, cx);
    let sync = sync(cx);
    side_feed(cx).update(cx, |side, cx| side.look(&sync, cx));
    sync.kick();
}
