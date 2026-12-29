//! The settings that follow the account from computer to computer (account.js `Sync`): which ones, how each is read and set
//! here, and the one question when this computer and the account differ the first time. `orbiterm_cloud::account::Sync` keeps
//! them in step. Never followed, because they belong to the computer: window places, terminal tabs, the chats list's
//! favourites and archive, power save, clean up, Claude's access, sharing token counts.

use crate::home::layout::{self, Layout};
use crate::ui::controls::{self, Look};
use crate::ui::online::Online;
use crate::ui::{c, ca, em, fmt, layer, one_line, sound};
use crate::{TRIAL, joins, look};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, prefs, t, themes, tp};
use orbiterm_cloud::account::{Conflict, SYNC_AFTER, SYNC_RETRY, Sync, SyncHost, SyncItem, put_language};
use orbiterm_model::aicolors;
use orbiterm_model::shortcuts::{Platform, Shortcuts};
use orbiterm_model::termlook::TerminalFont;
use orbiterm_notes::ai::{self, Mode};
use orbiterm_ui_settings::{self as settings, Changed};
use orbiterm_usage::savers::Kind;
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const MAC: bool = cfg!(target_os = "macos");
const KEYS: &str = if MAC { "keys.mac" } else { "keys.win" };
const RING: &str = if MAC { "ring.mac" } else { "ring.win" };
const ESC: &str = if MAC { "escClose.mac" } else { "escClose.win" };
const CATS: [&str; 4] = ["appearance", "keys", "layout", "other"];

/// The views' own small settings: (the setting that follows, (its field, where it is kept here, its default)).
type Field = (&'static str, &'static str, &'static str);
const VIEWS: [(&str, &[Field]); 3] = [
    (
        "view.git",
        &[
            ("collapse", "git.collapse", "0"),
            ("graphHeight", "git.graphHeight", "0"),
            ("ignoreTrim", "git.ignoreTrim", "1"),
            ("inline", "git.inline", "0"),
            ("sideWidth", "git.sideWidth", "300"),
            ("smartCommit", "git.smartCommit", ""),
        ],
    ),
    ("view.leaderboard", &[("by", "lb-by", "week"), ("metric", "lb-metric", "xp"), ("who", "lb-who", "everyone")]),
    ("view.spend", &[("range", "spend.range", "today")]),
];

/// Kept here under these names: a change of one goes out at once.
const WATCHED: [&str; 19] = [
    "theme",
    "uiFont",
    "uiScale",
    "terminalFontSize",
    "terminalFontFamily",
    "readerWpm",
    "soundOn",
    "language",
    "mascotEnabled",
    "mascotMischief",
    "shortcuts",
    "ringFingers",
    "ringMouse",
    "escClosesTerminal",
    "sidebarHidden",
    "updateRightAway",
    "worktreeNudge",
    "notesAI",
    layout::KEY,
];

fn items() -> Vec<SyncItem> {
    let one = |key: &str, cat: &str, default: Value| SyncItem { key: key.into(), cat: cat.into(), default, account_wins: key == "layout.dashboard", late: key == "language" };
    let mut out = vec![
        one("theme", "appearance", json!("atalay")),
        one("uiFont", "appearance", json!("mono")),
        one("uiScale", "appearance", json!(1)),
        one("aiColors", "appearance", json!(true)),
        // Only once picked: a computer without that font keeps its own.
        one("terminalFontSize", "appearance", Value::Null),
        one("terminalFont", "appearance", Value::Null),
        one("reader.wpm", "other", json!(275)),
        one("sound", "appearance", json!(false)),
        one("language", "appearance", json!("system")),
        one("mascot.enabled", "appearance", json!(false)),
        one("mascot.mischief", "appearance", json!(3)),
        one(KEYS, "keys", json!({})),
        one(RING, "keys", if MAC { json!(4) } else { json!("ctrl") }),
        one(ESC, "keys", json!(false)),
        one("layout.dashboard", "layout", Value::Null),
        one("ui.sidebarHidden", "layout", json!(false)),
    ];
    for (view, fields) in VIEWS {
        out.push(one(view, "layout", fields.iter().map(|(f, _, d)| ((*f).to_owned(), json!(d))).collect::<Map<_, _>>().into()));
    }
    out.extend([
        one("rtk", "other", json!(true)),
        one("caveman", "other", json!(true)),
        one("updateRightAway", "other", json!(false)),
        one("chats.worktreeNudge", "other", json!(true)),
        one("notes.ai", "other", json!("off")),
        one("discord.presence", "other", json!(true)),
        one("discord.active", "other", json!(true)),
        one("discord.project", "other", json!(false)),
    ]);
    out
}

/// As the pages kept it: always a text.
fn field(key: &str, usual: &str) -> String {
    match prefs::get(key) {
        Some(Value::String(s)) => s,
        Some(Value::Bool(b)) => String::from(if b { "1" } else { "0" }),
        Some(Value::Number(n)) => n.as_f64().map_or_else(|| usual.to_owned(), |n| format!("{n}")),
        _ => usual.to_owned(),
    }
}

/// What takes a while to read, asked again only after it was changed here.
#[derive(Default)]
struct Slow {
    ai_colors: Option<bool>,
    savers: Option<Value>,
}
static SLOW: Mutex<Slow> = Mutex::new(Slow { ai_colors: None, savers: None });

/// This computer's settings for one call of the sync: read before it, and what it brought is set after it.
struct Here {
    values: Mutex<HashMap<String, Value>>,
    brought: Mutex<Vec<(String, Value)>>,
}

impl Here {
    fn read(cx: &App) -> Here {
        let text = |key: &str, usual: &str| json!(prefs::string(key).unwrap_or_else(|| usual.into()));
        let on = |key: &str, usual: bool| json!(prefs::bool(key, usual));
        let mut v: HashMap<String, Value> = HashMap::from_iter(
            [
                ("theme", json!(themes::chosen().spec.id)),
                ("uiFont", text("uiFont", "mono")),
                ("uiScale", json!(prefs::number("uiScale").unwrap_or(1.0))),
                ("sound", json!(sound::pings())),
                ("language", json!(i18n::setting())),
                ("mascot.enabled", json!(orbiterm_mascot::stored_enabled())),
                (ESC, json!(Shortcuts::esc_closes())),
                (RING, if MAC { json!(Shortcuts::ring_fingers()) } else { json!(Shortcuts::ring_mouse()) }),
                (KEYS, Shortcuts::new(Platform::current()).list().into_iter().filter(|r| r.changed).map(|r| (r.id, json!(r.combo))).collect::<Map<_, _>>().into()),
                ("layout.dashboard", prefs::get(layout::KEY).unwrap_or_default()),
                ("ui.sidebarHidden", on("sidebarHidden", false)),
                ("chats.worktreeNudge", on("worktreeNudge", true)),
                ("notes.ai", json!(ai::mode().name())),
                ("discord.presence", on("discordPresence", true)),
                ("discord.active", on("discordPresenceActive", true)),
                ("discord.project", on("discordPresenceProject", false)),
            ]
            .map(|(k, v)| (k.to_owned(), v)),
        );
        for (key, kept) in [("terminalFontSize", "terminalFontSize"), ("reader.wpm", "readerWpm"), ("mascot.mischief", "mascotMischief")] {
            if let Some(n) = prefs::get(kept) {
                v.insert(key.into(), n);
            }
        }
        let font = TerminalFont::picked();
        if !font.is_empty() {
            v.insert("terminalFont".into(), json!(font));
        }
        if let Some(o) = Online::global(cx) {
            v.insert("updateRightAway".into(), json!(o.read(cx).state.update_right_away));
        }
        for (view, fields) in VIEWS {
            v.insert(view.into(), fields.iter().map(|(f, key, usual)| ((*f).to_owned(), json!(field(key, usual)))).collect::<Map<_, _>>().into());
        }
        Here { values: Mutex::new(v), brought: Mutex::default() }
    }

    /// The rest, off the main thread: files, and the savers' own programs.
    fn read_slow(&self) {
        // The AIs' settings (their colours, the savers) are the installed app's as long as this one is a trial beside it.
        if !TRIAL {
            let mut s = SLOW.lock();
            let ai = *s.ai_colors.get_or_insert_with(aicolors::is_on);
            let mut v = self.values.lock();
            v.insert("aiColors".into(), json!(ai));
            let state = s.savers.get_or_insert_with(|| joins::savers().state());
            for which in ["rtk", "caveman"] {
                if state[which]["available"] == true && state[which]["other"].is_null() {
                    v.insert(which.into(), json!(state[which]["on"] == true));
                }
            }
        }
    }
}

fn rank(mode: &Value) -> Option<u8> {
    Some(Mode::parse(mode.as_str()?)? as u8)
}

impl SyncHost for Here {
    fn read(&self, key: &str) -> Option<Value> {
        self.values.lock().get(key).cloned()
    }

    fn write(&self, key: &str, value: &Value) -> bool {
        let text = value.as_str().unwrap_or_default();
        let whole = |least: i64, most: i64| value.as_f64().is_some_and(|n| n.fract() == 0.0 && (least..=most).contains(&(n as i64)));
        let fits = match key {
            "theme" => themes::all().iter().any(|t| t.spec.id == text),
            "uiFont" => ["mono", "system", "rounded"].contains(&text),
            "uiScale" => value.as_f64().is_some_and(|n| look::UI_SCALES.contains(&n)),
            "terminalFontSize" => value.as_f64().is_some_and(|n| (9.0..=24.0).contains(&n)),
            "terminalFont" => !text.is_empty() && orbiterm_term::settings::has_font(text),
            "reader.wpm" => whole(25, 2000),
            "language" => text == "system" || i18n::LANGUAGES.iter().any(|l| l.code == text),
            "mascot.mischief" => whole(0, 3),
            "layout.dashboard" => value.is_object() || value.is_null(),
            "aiColors" | "rtk" | "caveman" => value.is_boolean() && !TRIAL && self.read(key).is_some(),
            // Who may read the notes is the user's call on each computer: another one can turn it down, never up.
            "notes.ai" => {
                let (now, wanted) = (rank(&json!(ai::mode().name())), rank(value));
                match (now, wanted) {
                    (Some(now), Some(wanted)) if wanted < now => true,
                    (now, wanted) => return wanted.is_some() && wanted == now,
                }
            }
            k if k == RING => if MAC { [0.0, 3.0, 4.0].iter().any(|n| value.as_f64() == Some(*n)) } else { ["ctrl", "plain", "off"].contains(&text) },
            k if k == KEYS || k.starts_with("view.") => value.is_object(),
            _ => value.is_boolean(),
        };
        if fits {
            self.values.lock().insert(key.to_owned(), value.clone());
            self.brought.lock().push((key.to_owned(), value.clone()));
        }
        fits
    }
}

/// A setting from the account, set here.
fn set(key: &str, value: &Value, cx: &mut App) {
    let text = value.as_str().unwrap_or_default();
    let on = value == true;
    let kept = |pref: &'static str, cx: &mut App| {
        prefs::set(pref, value.clone());
        settings::changed(Changed::Pref(pref), cx);
    };
    match key {
        "theme" => {
            themes::choose(text);
            settings::changed(Changed::Theme, cx);
        }
        "uiFont" => {
            prefs::set("uiFont", text);
            settings::changed(Changed::InterfaceFont, cx);
        }
        "uiScale" => {
            prefs::set("uiScale", value.clone());
            settings::changed(Changed::InterfaceSize, cx);
        }
        "terminalFontSize" | "terminalFont" => {
            if key == "terminalFont" {
                TerminalFont::set(Some(text), &orbiterm_term::settings::has_font);
            } else {
                prefs::set("terminalFontSize", value.clone());
            }
            look::apply();
            settings::changed(Changed::TerminalLook, cx);
        }
        "sound" => {
            sound::set_pings(on);
            settings::changed(Changed::Pref("soundOn"), cx);
        }
        "language" => {
            i18n::set(text);
            settings::changed(Changed::Language, cx);
        }
        "aiColors" => slow(cx, move || drop(aicolors::set(on))),
        "rtk" | "caveman" => {
            if let Some(kind) = Kind::from_name(key) {
                slow(cx, move || _ = joins::savers().set(kind, on));
            }
        }
        "reader.wpm" => kept("readerWpm", cx),
        "mascot.enabled" => kept("mascotEnabled", cx),
        "mascot.mischief" => kept("mascotMischief", cx),
        "chats.worktreeNudge" => kept("worktreeNudge", cx),
        "discord.presence" => kept("discordPresence", cx),
        "discord.active" => kept("discordPresenceActive", cx),
        "discord.project" => kept("discordPresenceProject", cx),
        "notes.ai" => {
            if let Some(mode) = Mode::parse(text) {
                ai::set_mode(mode);
                settings::changed(Changed::Pref("notesAI"), cx);
            }
        }
        "updateRightAway" => {
            if let Some(o) = Online::global(cx) {
                o.read(cx).cloud.set_update_right_away(on);
            }
            settings::changed(Changed::Pref("updateRightAway"), cx);
        }
        "layout.dashboard" => Layout::global(cx).update(cx, |l, cx| l.import(Some(value).filter(|v| v.is_object()), cx)),
        "ui.sidebarHidden" => crate::window::fold_chats(on, cx),
        k if k == ESC => {
            Shortcuts::set_esc_closes(on);
            settings::changed(Changed::Shortcuts, cx);
        }
        k if k == RING => {
            if MAC { Shortcuts::set_ring_fingers(value.as_f64().unwrap_or(4.0) as i64) } else { Shortcuts::set_ring_mouse(text) }
            settings::changed(Changed::Shortcuts, cx);
        }
        k if k == KEYS => {
            shortcuts(value);
            settings::changed(Changed::Shortcuts, cx);
        }
        view => {
            let Some((_, fields)) = VIEWS.iter().find(|(v, _)| *v == view) else { return };
            for (name, pref, usual) in *fields {
                match value[name].as_str() {
                    Some(v) if v == *usual => prefs::remove(pref),
                    // The two sizes are numbers here, the switches true or false.
                    Some(v) if name.ends_with("Width") || name.ends_with("Height") => {
                        if let Ok(n) = v.parse::<f64>() {
                            prefs::set(pref, n);
                        }
                    }
                    Some(v) if ["collapse", "ignoreTrim", "inline"].contains(name) => prefs::set(pref, v == "1"),
                    Some(v) => prefs::set(pref, v),
                    None => {}
                }
            }
            cx.refresh_windows();
        }
    }
}

fn slow(cx: &mut App, change: impl FnOnce() + Send + 'static) {
    cx.background_spawn(async move {
        change();
        *SLOW.lock() = Slow::default();
    })
    .detach();
}

/// The account's shortcuts: the ones not among them go back to how they came, then the others are set, twice over for keys two
/// actions swap.
fn shortcuts(want: &Value) {
    let Some(want) = want.as_object() else { return };
    let all = Shortcuts::new(Platform::current());
    for row in all.list().iter().filter(|r| r.changed && !want.contains_key(&r.id)) {
        all.reset(Some(&row.id));
    }
    for _ in 0..2 {
        let mut left = false;
        for (id, combo) in want {
            let combo = combo.as_str().unwrap_or_default();
            if all.action(id).is_some() && all.combo(id) != combo {
                left |= all.set(id, combo).is_some();
            }
        }
        if !left {
            break;
        }
    }
}

enum Job {
    Start(String),
    Stop,
    Tick,
    /// The line is back, or the app is in sight again.
    Resync,
    /// Another computer changed some; the second is this computer's id.
    Event(Value, Option<String>),
    /// The answer to the question: the groups that take the account's.
    Settle(Vec<String>),
    /// A guest has nothing to follow, but the server writes its notices in its language.
    Guest,
}

struct Following {
    jobs: async_channel::Sender<Job>,
    /// There is a signed-in account to follow.
    on: bool,
    guest: bool,
    kick: Option<Task<()>>,
}
impl Global for Following {}

/// Not while the older app's settings aren't all here: what is missing would go to the account as if it were set so.
pub fn enabled() -> bool {
    prefs::string("sync.on").as_deref() != Some("0") && orbiterm_model::import::done() && orbiterm_model::webstore::done()
}

fn send(job: Job, cx: &App) {
    if let Some(f) = cx.try_global::<Following>() {
        let _ = f.jobs.try_send(job);
    }
}

pub fn init(cx: &mut App) {
    let (jobs, asked) = async_channel::unbounded();
    let (tell, news) = async_channel::unbounded();
    cx.set_global(Following { jobs, on: false, guest: false, kick: None });
    prefs::watch(move |key| {
        if WATCHED.contains(&key) || key.starts_with("discordPresence") || VIEWS.iter().any(|(_, f)| f.iter().any(|(_, k, _)| *k == key)) {
            let _ = tell.try_send(());
        }
    });
    cx.spawn(async move |cx| {
        while news.recv().await.is_ok() {
            cx.update(kick);
        }
    })
    .detach();
    let bus = settings::bus(cx);
    cx.subscribe(&bus, |_, what: &Changed, cx| {
        if let Changed::Pref(which @ ("aiColors" | "tokenSavers")) = what {
            if *which == "aiColors" { SLOW.lock().ai_colors = None } else { SLOW.lock().savers = None }
            kick(cx);
        }
    })
    .detach();
    cx.spawn(async move |cx| run(asked, cx).await).detach();
}

/// One thing at a time: a change, a pull and a live value never overlap.
async fn run(asked: async_channel::Receiver<Job>, cx: &mut AsyncApp) {
    let mut sync = Sync::new(items());
    let mut question = false;
    while let Ok(job) = asked.recv().await {
        let Some((client, here)) = cx.update(|cx| Some((Online::global(cx)?.read(cx).cloud.client().clone(), Here::read(cx)))) else { continue };
        let settles = matches!(job, Job::Settle(_) | Job::Stop);
        let (back, here, again) = cx
            .background_spawn(async move {
                here.read_slow();
                let done = match job {
                    Job::Start(account) => sync.start(&client, &here, &account).map(|()| None),
                    Job::Stop => {
                        sync.stop();
                        Ok(None)
                    }
                    Job::Tick => sync.tick(&client, &here),
                    Job::Resync => sync.resync(&client, &here),
                    Job::Event(event, device) => {
                        sync.event(&here, &event, device.as_deref());
                        Ok(None)
                    }
                    Job::Settle(account) => sync.settle(&client, &here, &account).map(|()| None),
                    Job::Guest => {
                        let language = i18n::setting();
                        if prefs::string("sync.guestLang").as_ref() != Some(&language) && put_language(&client, &language).is_ok() {
                            prefs::set("sync.guestLang", language);
                        }
                        Ok(None)
                    }
                };
                let again = done.unwrap_or_else(|e| {
                    tracing::info!("settings sync: {e}");
                    Some(SYNC_RETRY)
                });
                (sync, here, again)
            })
            .await;
        sync = back;
        question &= !settles;
        let ask = (!question && !sync.conflicts().is_empty()).then(|| sync.conflicts().to_vec());
        question |= ask.is_some();
        cx.update(|cx| {
            for (key, value) in here.brought.into_inner() {
                set(&key, &value, cx);
            }
            if let Some(conflicts) = ask {
                crate::window::quietly(cx, |window, cx| {
                    let view = cx.new(|cx| Question::new(conflicts, cx));
                    layer::sheet_bare(view, window, cx);
                });
            }
            if let Some(again) = again {
                later(again, cx);
            }
        });
    }
}

/// A setting changed here: it goes out in a moment.
fn kick(cx: &mut App) {
    later(SYNC_AFTER, cx);
}

fn later(wait: Duration, cx: &mut App) {
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        cx.update(|cx| {
            let f = cx.global::<Following>();
            let (on, guest) = (f.on, f.guest);
            if on || guest {
                send(if on { Job::Tick } else { Job::Guest }, cx);
            }
        });
    });
    cx.global_mut::<Following>().kick = Some(task);
}

/// The account is known: its settings first, then this computer's changes. None: signed out.
pub fn follow(account: Option<&account::AccountInfo>, cx: &mut App) {
    // Beside the installed app this one is a trial of the same computer: what it changes stays in it.
    let beside = Online::global(cx).is_none_or(|o| o.read(cx).state.beside);
    let id = account.filter(|a| a.signed_in && !a.id.is_empty() && enabled() && !beside).map(|a| a.id.clone());
    let guest = account.is_some_and(|a| !a.signed_in) && !beside;
    let f = cx.global_mut::<Following>();
    let was = std::mem::replace(&mut f.on, id.is_some());
    f.guest = guest;
    match id {
        Some(id) => send(Job::Start(id), cx),
        None if was => send(Job::Stop, cx),
        None if guest => kick(cx),
        None => {}
    }
}

pub fn enable(on: bool, account: Option<&account::AccountInfo>, cx: &mut App) {
    if on { prefs::remove("sync.on") } else { prefs::set("sync.on", "0") }
    follow(account, cx);
    layer::toast(t(if on { "sync.toast.on" } else { "sync.toast.off" }), cx);
}

pub fn resync(cx: &App) {
    if cx.try_global::<Following>().is_some_and(|f| f.on) {
        send(Job::Resync, cx);
    }
}

pub fn event(event: &Value, device: Option<String>, cx: &App) {
    if cx.try_global::<Following>().is_some_and(|f| f.on) {
        send(Job::Event(event.clone(), device), cx);
    }
}

use orbiterm_cloud::account;

fn label(key: &str) -> String {
    let id = if key == KEYS { "keys" } else if key == RING { "ring" } else if key == ESC { "escClose" } else { key };
    t(&format!("sync.label.{id}"))
}

fn said(key: &str, v: &Value) -> String {
    if let Some(on) = v.as_bool() {
        return t(if on { "common.on" } else { "common.off" });
    }
    let text = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
    match key {
        "theme" => themes::all().iter().find(|x| x.spec.id == text).map_or(text, |x| x.spec.name.clone()),
        "uiScale" => fmt::percent(v.as_f64().unwrap_or(1.0), 0),
        "terminalFontSize" => format!("{text} pt"),
        "reader.wpm" => format!("{text} WPM"),
        "language" if text == "system" => t("sync.lang.system"),
        "language" => i18n::LANGUAGES.iter().find(|l| l.code == text).map_or(text, |l| l.name.clone()),
        "notes.ai" => t(&format!("sync.notesAi.{text}")),
        "layout.dashboard" => t(if v.is_null() { "sync.layout.default" } else { "sync.layout.custom" }),
        "view.spend" => v["range"].as_str().unwrap_or_default().to_owned(),
        k if k.starts_with("view.") => t("sync.custom"),
        k if k == KEYS => tp("sync.keysChanged", &[("count", &v.as_object().map_or(0, Map::len).to_string())]),
        k if k == RING && MAC && v.as_f64() == Some(0.0) => t("common.off"),
        k if k == RING && MAC => tp("sync.ring.fingers", &[("count", &text)]),
        k if k == RING => t(&format!("sync.ring.{text}")),
        _ => text,
    }
}

/// The settings that differ, once, by group: for each one the account's or this computer's. Esc and a click beside it don't
/// answer it.
struct Question {
    all: Vec<Conflict>,
    /// The groups that keep this computer's.
    device: HashSet<&'static str>,
    open: HashSet<&'static str>,
    focus: FocusHandle,
}

impl Question {
    fn new(all: Vec<Conflict>, cx: &mut Context<Self>) -> Self {
        Question { all, device: HashSet::new(), open: HashSet::new(), focus: cx.focus_handle() }
    }

    fn group(&self, cat: &'static str, cx: &mut Context<Self>) -> Option<Div> {
        let list: Vec<&Conflict> = self.all.iter().filter(|x| x.cat == cat).collect();
        if list.is_empty() {
            return None;
        }
        let names = list.iter().map(|x| label(&x.key)).collect::<Vec<_>>().join(" · ");
        let me = cx.weak_entity();
        let sides = [(false, t("sync.ask.account").into()), (true, t("sync.ask.device").into())];
        let pick = controls::segments(cat, &self.device.contains(cat), &sides, move |device: &bool, _, cx| {
            let _ = me.update(cx, |q, cx| {
                if *device { q.device.insert(cat) } else { q.device.remove(cat) };
                cx.notify();
            });
        });
        let open = self.open.contains(cat);
        let cell = |text: String| one_line(text).flex_1();
        let small = |text: String| cell(text).text_color(c("dim")).text_size(em(0.82));
        let rows = open.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(em(0.3))
                .pt(em(0.4))
                .child(div().flex().gap(em(0.8)).child(div().flex_1()).child(small(t("sync.ask.account"))).child(small(t("sync.ask.device"))))
                .children(list.iter().map(|x| {
                    let value = |v: &Value| cell(said(&x.key, v)).text_color(c("hi"));
                    div().flex().gap(em(0.8)).child(cell(label(&x.key))).child(value(&x.account)).child(value(&x.here))
                }))
        });
        Some(
            div()
                .py(em(0.7))
                .border_t_1()
                .border_color(ca("accent", 0.18))
                .child(controls::row(t(&format!("sync.cat.{cat}")), names, pick))
                .child(
                    div()
                        .id(cat)
                        .flex()
                        .gap(em(0.4))
                        .cursor_pointer()
                        .text_color(c("dim"))
                        .text_size(em(0.86))
                        .hover(|s| s.text_color(c("txt")))
                        .role(Role::Button)
                        .child(if open { "▾" } else { "▸" })
                        .child(t("sync.ask.details"))
                        .on_click(cx.listener(move |q, _, _, cx| {
                            if !q.open.remove(cat) {
                                q.open.insert(cat);
                            }
                            cx.notify();
                        })),
                )
                .children(rows),
        )
    }
}

impl Focusable for Question {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Question {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let groups: Vec<Div> = CATS.into_iter().filter_map(|cat| self.group(cat, cx)).collect();
        div().size_full().flex().items_center().justify_center().p(em(2.0)).bg(black().opacity(0.5)).child(
            layer::frame(t("sync.ask.title"), 42.0)
                .track_focus(&self.focus)
                .child(div().pb(em(0.8)).text_color(c("txt3")).child(t("sync.ask.body")))
                .child(div().id("differs").flex_1().min_h_0().overflow_y_scroll().children(groups))
                .child(div().flex().justify_end().pt(em(0.8)).child(controls::button("ok", t("sync.ask.ok"), Look::Main).on_click(cx.listener(|q, _, window, cx| {
                    let account = CATS.into_iter().filter(|cat| !q.device.contains(cat)).map(str::to_owned).collect();
                    send(Job::Settle(account), cx);
                    layer::close_sheet(window, cx);
                })))),
        )
    }
}
