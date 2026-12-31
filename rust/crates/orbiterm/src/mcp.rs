//! Orbiterm's MCP server, for Claude Desktop, Claude Code and the AIs in the terminals: what it asks of the app, and when
//! it runs. The server itself is `orbiterm_notes::mcp`.

mod helpers;

pub use helpers::{ForEngine, ended, helpers, sessions_back, switched as helpers_switched};

use crate::TRIAL;
use crate::desk;
use crate::hub::{Hub, HubEvent};
use crate::ui::ask::{self, Kind, Look};
use crate::{tray, window};
use gpui::*;
use orbiterm_base::report::Report;
use orbiterm_base::screen::Screen;
use orbiterm_base::{paths, prefs, proc, t, tp};
use orbiterm_engine::{Engine, last_reply};
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::session as model;
use orbiterm_notes::ai;
use orbiterm_notes::helpers::{self as work, Opening};
use orbiterm_notes::library::Library;
use orbiterm_notes::projects;
use orbiterm_notes::mcp::{self, Brief, Config, Context as Served, SHARED, connect, server::Server};
use orbiterm_term::session;
use orbiterm_ui_notes as notes;
use orbiterm_ui_settings as settings;
use orbiterm_usage::codex_hooks;
use parking_lot::Mutex;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::{Duration, Instant};

/// The session names of every build start with one of these: the installed app, staging, a development run, this trial.
const PREFIXES: [&str; 4] = ["atl-", "atls-", "atld-", "atlr-"];

/// What only the window's thread knows, asked from the server's.
enum Ask {
    Text(String, SyncSender<Option<String>>),
    Windows(SyncSender<HashMap<String, (bool, bool)>>),
    Shown(SyncSender<bool>),
    Present(String, Option<bool>),
    Close(String),
    Helper(helpers::Ask),
}

struct AppHost {
    engine: Arc<Engine>,
    briefs: Mutex<Vec<Brief>>,
    asks: async_channel::Sender<Ask>,
}

impl AppHost {
    fn ask<T>(&self, make: impl FnOnce(SyncSender<T>) -> Ask) -> Option<T> {
        let (tx, answer) = sync_channel(1);
        self.asks.try_send(make(tx)).ok()?;
        answer.recv_timeout(Duration::from_secs(3)).ok()
    }
}

impl mcp::Host for AppHost {
    fn briefs(&self) -> Vec<Brief> {
        self.briefs.lock().clone()
    }

    fn session_hosting(&self, pid: i32) -> Option<String> {
        let mut cur = pid;
        for _ in 0..12 {
            if let Some(name) = proc::environment_variable(cur, "ORBITERM_SESSION") {
                return PREFIXES.iter().any(|p| name.starts_with(p)).then_some(name);
            }
            cur = proc::parent(cur).filter(|p| *p > 1)?;
        }
        None
    }

    fn shell_pid(&self, session: &str) -> Option<i32> {
        session::named(session)?.pid()
    }

    fn foreground_group(&self, shell: i32) -> Option<i32> {
        proc::foreground_group(shell)
    }

    fn terminal_text(&self, session: &str) -> Option<String> {
        self.ask(|tx| Ask::Text(session.to_owned(), tx)).flatten()
    }

    fn write_session(&self, session: &str, text: &str) -> bool {
        let Some(s) = session::named(session).filter(|s| !s.finished()) else { return false };
        s.input(text.as_bytes());
        true
    }

    fn claude_reply(&self, session_id: &str) -> Option<String> {
        last_reply::text(session_id)
    }

    fn log_path(&self, session_id: &str) -> Option<String> {
        self.engine.log_path_of_other(session_id)
    }

    fn codex_asks(&self, conv_id: &str) -> Option<String> {
        codex_hooks::waiting().remove(conv_id).map(|w| w.command)
    }

    fn note_windows(&self) -> HashMap<String, (bool, bool)> {
        self.ask(Ask::Windows).unwrap_or_default()
    }

    fn dashboard_visible(&self) -> bool {
        self.ask(Ask::Shown).unwrap_or(false)
    }

    fn present_note(&self, id: &str, keep_on_top: Option<bool>) {
        let _ = self.asks.try_send(Ask::Present(id.to_owned(), keep_on_top));
    }

    fn close_note(&self, id: &str) {
        let _ = self.asks.try_send(Ask::Close(id.to_owned()));
    }

    fn is_own_session(&self, session: &str) -> bool {
        session.starts_with(&model::prefix())
    }

    fn report(&self, session: &str) -> Option<Report> {
        Some(session::named(session)?.report())
    }

    fn screen(&self, session: &str) -> Option<Screen> {
        self.screen_of(session)
    }

    fn typed_at(&self, session: &str) -> f64 {
        session::named(session).map_or(0.0, |s| s.typed_at())
    }

    fn report_focus(&self, session: &str, on: bool) {
        self.tell_focus(session, on);
    }

    fn open_helper(&self, opening: Opening) -> Option<String> {
        self.open(opening)
    }

    fn end_helper(&self, session: &str) {
        self.end(session);
    }

    fn stopping(&self) -> bool {
        helpers::stopping()
    }
}

struct Running {
    /// What was last read of Claude Desktop, and when.
    desktop: Cell<Option<(Instant, notes::Desktop)>>,
    config: Config,
    served: Arc<Served>,
    server: Arc<Server>,
}
impl Global for Running {}

pub fn config() -> Config {
    let exe = std::env::current_exe().unwrap_or_default();
    Config::new(paths::BUILD.1, exe, PREFIXES.iter().map(|p| (*p).to_owned()).collect())
}

/// `--mcp-bridge [notes|helpers]`: this process only carries an AI's calls to the app that runs. True when it was one.
pub fn bridge() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--mcp-bridge") {
        return false;
    }
    mcp::bridge::run(config(), args.next().as_deref(), env!("CARGO_PKG_VERSION"));
    true
}

pub fn init(library: Arc<Library>, cx: &mut App) {
    let hub = Hub::global(cx);
    let (asks, asked) = async_channel::unbounded();
    let host = Arc::new(AppHost { engine: hub.read(cx).engine.clone(), briefs: Mutex::default(), asks });
    let config = config();
    let helpers = helpers::begin(host.clone());
    let served = Arc::new(Served { config: config.clone(), host: host.clone(), library: library.clone(), helpers: helpers.clone() });
    let server = Server::new(served.clone());
    cx.set_global(Running { desktop: Cell::new(None), config: config.clone(), served, server });
    cx.spawn(async move |cx| {
        while let Ok(ask) = asked.recv().await {
            cx.update(|cx| answer(ask, cx));
        }
    })
    .detach();
    cx.subscribe(&hub, move |hub, event: &HubEvent, cx| {
        if matches!(event, HubEvent::State) {
            let briefs: Vec<Brief> = hub.read(cx).chats.briefs.values().filter(|b| b.live).map(brief).collect();
            SHARED.note_briefs(&briefs, &library);
            *host.briefs.lock() = briefs;
            helpers.changed();
        }
    })
    .detach();
    notes::set_host(Rc::new(ForNotes), cx);
    SHARED.set_mode(prefs::string("mcpMode").as_deref().unwrap_or("off"));
    connect::write_launcher(&config);
    refresh(cx);
    // The installed app has put its own notes server into the AIs' settings: a trial beside it stays out of them.
    if TRIAL {
        return helpers::tell_ais(cx);
    }
    let taken = cx.background_spawn(async move { connect::take_over(&config) });
    cx.spawn(async move |cx| {
        taken.await;
        cx.update(|cx| {
            tell_ais(cx);
            helpers::tell_ais(cx);
        });
    })
    .detach();
}

fn brief(b: &orbiterm_engine::view::SessionBrief) -> Brief {
    Brief {
        id: b.id.clone(),
        name: b.name.clone(),
        title: b.title.clone(),
        cwd: b.cwd.clone(),
        status: b.status.clone(),
        waiting_for: b.waiting_for.clone(),
        action_label: b.action_label.clone(),
        pid: b.pid,
        live: b.live,
        conv_id: b.conv_id.clone(),
        guessed: b.guessed,
    }
}

/// What Claude may do, changed outside the settings.
pub fn set_mode(mode: &str, cx: &mut App) {
    prefs::set("mcpMode", mode);
    // Before the server stops: a call that waits sees it at its next look.
    SHARED.set_mode(mode);
    settings::changed(settings::Changed::Pref("mcpMode"), cx);
}

/// The server runs while Claude's access, the notes' tools or the helpers' are on, and stops the moment all are off.
pub fn refresh(cx: &mut App) {
    let Some(r) = cx.try_global::<Running>() else { return };
    if SHARED.mode() == "off" && ai::mode() == ai::Mode::Off && !work::on() {
        r.server.stop();
    } else if !r.server.running() && !r.server.start() {
        tracing::error!("the MCP server couldn't start");
        SHARED.set_mode("off");
    }
    tray::follow(&SHARED.mode(), cx);
}

/// The notes' server into the AIs' settings, or out of them, as the switch says.
pub fn tell_ais(cx: &mut App) {
    if let Some(r) = cx.try_global::<Running>() {
        let (names, on) = (r.config.names(), || ai::mode() != ai::Mode::Off);
        // The other Claude accounts have what the default one has.
        ai::sync(r.config.notes_name(), connect::notes_launcher(&r.config), on, move || ClaudeAccounts::sync_mcp(&names.each_ref().map(String::as_str)));
    }
}

/// What the notes ask of the app.
struct ForNotes;

impl notes::Host for ForNotes {
    fn ai_changed(&self, cx: &mut App) {
        refresh(cx);
        tell_ais(cx);
    }

    fn open_settings(&self, pane: &'static str, window: &mut Window, cx: &mut App) {
        settings::open_settings(Some(pane), window, cx);
    }

    fn projects(&self, cx: &App) -> Vec<(String, String)> {
        projects::choices(&Hub::global(cx).read(cx).shell_dirs())
    }

    fn desktop(&self, cx: &App) -> Option<notes::Desktop> {
        let r = cx.try_global::<Running>()?;
        if let Some((_, d)) = r.desktop.get().filter(|(at, _)| at.elapsed() < Duration::from_secs(5)) {
            return Some(notes::Desktop { access: SHARED.mode() != "off", ..d });
        }
        let d = notes::Desktop { found: connect::desktop_found(), connected: connect::desktop_connected(&r.config), access: SHARED.mode() != "off" };
        r.desktop.set(Some((Instant::now(), d)));
        Some(d)
    }

    fn connect_desktop(&self, window: &mut Window, cx: &mut App) -> Task<Result<(), String>> {
        let Some(config) = cx.try_global::<Running>().map(|r| r.config.clone()) else { return Task::ready(Err(String::new())) };
        let allowed = SHARED.mode() != "off";
        let (tx, answer) = async_channel::bounded(1);
        if allowed {
            let _ = tx.try_send(true);
        } else {
            // Seeing the chats is what the server is for: it asks as the settings do.
            let body = t(if cfg!(target_os = "macos") { "system.mcp.ask.watch.body.mac" } else { "system.mcp.ask.watch.body.win" });
            let buttons = vec![(t("common.cancel"), Kind::Plain), (t("system.mcp.ask.allow"), Kind::Plain)];
            ask::system(Look::Info).ask(t("system.mcp.ask.watch.title"), body, buttons, window, cx, move |a, _, _| _ = tx.try_send(a == Some(1)));
        }
        cx.spawn(async move |cx| {
            if answer.recv().await != Ok(true) {
                return Err(String::new());
            }
            let failed = cx.background_spawn(async move { connect::connect_desktop(&config) }).await;
            cx.update(|cx| {
                if !allowed {
                    set_mode("watch", cx);
                }
                cx.global_mut::<Running>().desktop.set(None);
            });
            let machine = if cfg!(target_os = "macos") { "Mac" } else { "PC" };
            failed.map_or(Ok(()), |why| {
                Err(match why {
                    "desktop_missing" => tp("settings.mcp.noDesktop", &[("machine", machine)]),
                    "desktop_unreadable" => t("settings.mcp.err.desktopUnreadable"),
                    "desktop_write" => t("settings.mcp.err.desktopWrite"),
                    _ => t("settings.toast.failed"),
                })
            })
        })
    }
}

/// A prompt typed into a chat as `send_prompt` does it: only into one that is idle and whose input is empty. Err: why not.
pub fn ask_chat(sid: &str, text: &str, cx: &App) -> Task<Result<(), String>> {
    let Some(served) = cx.try_global::<Running>().map(|r| r.served.clone()) else { return Task::ready(Err(String::new())) };
    let (sid, text) = (sid.to_owned(), text.to_owned());
    cx.background_spawn(async move {
        let (ok, why) = mcp::send::ask_from_app(&served, &sid, &text);
        if ok { Ok(()) } else { Err(why) }
    })
}

pub fn stop(cx: &App) {
    if let Some(r) = cx.try_global::<Running>() {
        r.server.stop();
    }
}

fn answer(ask: Ask, cx: &mut App) {
    match ask {
        Ask::Text(name, tx) => {
            let text = desk::view_of(&name, cx).map(|v| {
                let text = v.read(cx).whole_text();
                let from = text.len().saturating_sub(60_000);
                let from = (from..text.len()).find(|i| text.is_char_boundary(*i)).unwrap_or(text.len());
                text[from..].to_owned()
            });
            let _ = tx.send(text);
        }
        Ask::Windows(tx) => {
            let _ = tx.send(notes::window::windows(cx));
        }
        Ask::Shown(tx) => {
            let _ = tx.send(window::shown(cx));
        }
        Ask::Present(id, on_top) => notes::window::present(&id, on_top, cx),
        Ask::Close(id) => notes::window::close_window(&id, cx),
        Ask::Helper(ask) => helpers::answer(ask, cx),
    }
}
