//! Viktoria, who walks over the screen (`orbiterm-mascot`): what she can stand on and tap in the main window, what the app
//! tells her, and what her hands do here. While she is off nothing of this runs.

use crate::activity;
use crate::desk::{self, Desk};
use crate::home::Home;
use crate::hub::{Hub, HubEvent};
use crate::ui::announce::{Weight, announce};
use crate::ui::online::{Online, OnlineEvent};
use crate::window::{self, main_workspace};
use crate::workspace::Workspace;
use crate::{native, pin};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t};
use orbiterm_cloud::platform;
use orbiterm_ui_settings::{self as settings, Changed, MascotAsset};
use orbiterm_mascot::{self as mascot, Asset};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

/// The panes of Settings she may open.
const PANES: [&str; 4] = ["appearance", "chats", "shortcuts", "general"];

thread_local! {
    /// Where the things she can tap were drawn last, in the main window.
    static MARKS: RefCell<BTreeMap<String, Bounds<Pixels>>> = const { RefCell::new(BTreeMap::new()) };
    static UP: Cell<bool> = const { Cell::new(false) };
    /// One look at a time, however fast she is switched off and on.
    static LOOKING: RefCell<Option<Task<()>>> = const { RefCell::new(None) };
}

/// Lies over a thing she can tap or stand on and remembers where it is, while she is up.
pub fn mark(id: impl Into<String>) -> Option<impl IntoElement> {
    let id = id.into();
    UP.get().then(|| {
        canvas(
            move |bounds, window, _| {
                let seen = bounds.intersect(&window.content_mask().bounds);
                MARKS.with_borrow_mut(|m| if seen.size.height > px(8.0) { m.insert(id, bounds) } else { m.remove(&id) });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    })
}

/// Before a list is drawn: what it had may not be there any more.
pub fn unmark(kind: &str) {
    if UP.get() {
        MARKS.with_borrow_mut(|m| m.retain(|id, _| !id.starts_with(kind)));
    }
}

struct Hands;

impl mascot::Host for Hands {
    fn open_view(&self, view: &str, cx: &mut App) {
        // The feedback sheet is none of hers.
        let Some(open) = activity::places().into_iter().filter(|p| !p.foot).find(|p| p.view() == view).map(|p| p.open) else { return };
        window::quietly(cx, open);
    }

    fn nav_tap(&self, id: &str, cx: &mut App) {
        let id = id.to_owned();
        match id.split_once(':') {
            Some(("view", view)) => self.open_view(view, cx),
            Some(("spend", range)) => crate::home::pick_spend(range, cx),
            Some(("fold", key)) => window::fold_folder(key, cx),
            Some(("scroll", "log")) => crate::home::scroll_log(cx),
            Some(("settings", "close")) => window::quietly(cx, |window, cx| settings::close_settings(window, cx)),
            // Never the pane that was open last: it may be Account.
            Some(("settings", "open")) => window::quietly(cx, |window, cx| settings::open_settings(Some("appearance"), window, cx)),
            Some(("settings", pane)) => {
                if let Some(pane) = pane.strip_prefix("pane:").and_then(|p| PANES.into_iter().find(|own| *own == p)) {
                    window::quietly(cx, move |window, cx| {
                        if settings::settings_open(cx) {
                            settings::open_settings(Some(pane), window, cx);
                        }
                    });
                }
            }
            _ => {}
        }
    }

    /// The window goes, as with its close button: what runs in it goes on, and what was typed in it stays. An idle one only.
    fn press_close(&self, id: &str, cx: &mut App) -> bool {
        let windows = Desk::global(cx).read(cx).clone_places(cx);
        let own = windows.into_iter().find(|(_, w)| front(w, cx).is_some_and(|(name, ended)| name == id && !ended));
        let Some((own, _)) = own.filter(|_| Hub::global(cx).read(cx).brief_in(id).is_none_or(|b| b.status == "idle")) else { return true };
        // The keys go to the dashboard first, and to no field of it: what is still typed lands nowhere instead of in the
        // terminal that comes to the front.
        let parked = window::main_window(cx).and_then(|main| {
            main.update(cx, |_, window, cx| {
                let there = native::rideable(window);
                if there {
                    native::to_front(window, false, cx);
                    window.blur(cx);
                }
                there
            })
            .ok()
        });
        if parked != Some(true) {
            return false;
        }
        let _ = own.update(cx, |_, window, cx| desk::close_window(window, cx));
        true
    }

    fn hide_terminal(&self, id: &str, cx: &mut App) {
        self.press_close(id, cx);
    }
}

/// The terminal that speaks for a window of several, the one with its keys: its session's name, and whether it has ended.
fn front(workspace: &Entity<Workspace>, cx: &App) -> Option<(String, bool)> {
    let session = workspace.read(cx).front()?.view.read(cx).session();
    Some((session.name(), session.finished()))
}

pub fn asset(cx: &App) -> Option<MascotAsset> {
    Some(match mascot::mascot_asset(cx)? {
        Asset::Missing => MascotAsset::Missing,
        Asset::Downloading { got, total } => MascotAsset::Downloading { got, total },
        Asset::Failed => MascotAsset::Failed,
        Asset::Ready => MascotAsset::Ready,
    })
}

/// View > Show Viktoria; not downloaded yet, her card on the themes page has the button.
pub fn toggle(window: &mut Window, cx: &mut App) {
    if mascot::mascot_asset(cx).is_none_or(|a| a == Asset::Ready) {
        prefs::set("mascotEnabled", !mascot::stored_enabled());
        settings::changed(Changed::Pref("mascotEnabled"), cx);
    } else {
        settings::open_themes(window, cx);
    }
}

/// Her level for the server's threads, -1 while she is off or not here.
static LEVEL: AtomicI64 = AtomicI64::new(-1);

pub fn level() -> Option<i64> {
    Some(LEVEL.load(Ordering::Relaxed)).filter(|l| *l >= 0)
}

/// The user's own profile shows her as she is here, not as the server last heard.
fn tell_profile(cx: &mut App) {
    let level = if mascot::is_enabled(cx) { i64::from(mascot::mischief()) } else { -1 };
    LEVEL.store(level, Ordering::Relaxed);
    orbiterm_ui_profile::profile::set_own_mascot(Some(level), cx);
}

thread_local! {
    /// The last word on her download: 0 missing, 1 on its way, 2 failed, 3 here.
    static SAID: Cell<Option<u8>> = const { Cell::new(None) };
}

/// A screen reader hears that her download began, ended or failed.
fn say_download(cx: &App) {
    let (now, key) = match mascot::mascot_asset(cx) {
        Some(Asset::Missing) => (0, ""),
        Some(Asset::Downloading { .. }) => (1, "cloud.mascot.downloading"),
        Some(Asset::Failed) => (2, "cloud.mascot.failedShort"),
        Some(Asset::Ready) => (3, "cloud.mascot.ready"),
        None => return,
    };
    if SAID.replace(Some(now)).is_some_and(|before| before != now) && !key.is_empty() {
        announce(t(key), Weight::Soon, cx);
    }
}

pub fn init(window: &mut Window, cx: &mut App) {
    mascot::init(
        Rc::new(Hands),
        |cx| {
            settings::redraw(cx);
            crate::keys::bind(cx);
            wake(cx);
            tell_profile(cx);
            say_download(cx);
        },
        cx,
    );
    mascot::set_main(window, cx);
    tell_profile(cx);
    let bus = settings::bus(cx);
    cx.subscribe(&bus, |_, what: &Changed, cx| match what {
        Changed::Pref("mascotEnabled") => mascot::switched(cx),
        Changed::Pref("mascotMischief") => mascot::set_mischief(mascot::mischief(), cx),
        _ => {}
    })
    .detach();
    let hub = Hub::global(cx);
    cx.subscribe(&hub, |hub, event: &HubEvent, cx| {
        if !UP.get() {
            return;
        }
        match event {
            HubEvent::State => {
                let live: Vec<_> = hub.read(cx).chats.briefs.values().filter(|b| b.live).cloned().collect();
                mascot::on_sessions(&live, cx);
            }
            HubEvent::Calls(new) => mascot::on_native_events(new, cx),
            _ => {}
        }
    })
    .detach();
    if let Some(online) = Online::global(cx) {
        cx.subscribe(&online, |_, event: &OnlineEvent, cx| {
            if let (true, OnlineEvent::Live(v)) = (UP.get(), event) {
                mascot::on_social(&v.to_string(), cx);
            }
        })
        .detach();
    }
    wake(cx);
}

/// She came up or left: while she is there the app is looked at four times a second.
fn wake(cx: &mut App) {
    let up = mascot::is_enabled(cx);
    if up == UP.replace(up) || !up {
        return;
    }
    // The marks are only made while she is up.
    cx.refresh_windows();
    LOOKING.set(Some(cx.spawn(async move |cx| {
        let (mut told, mut typed, mut beat) = (Value::Null, HashMap::new(), 0u32);
        while UP.get() {
            cx.update(|cx| look(&mut told, &mut typed, beat.is_multiple_of(8), cx));
            beat += 1;
            cx.background_executor().timer(Duration::from_millis(250)).await;
        }
    })));
}

fn look(told: &mut Value, typed: &mut HashMap<String, f64>, slow: bool, cx: &mut App) {
    if slow {
        mascot::update_idle(platform::idle_seconds(), cx);
    }
    for w in Desk::global(cx).read(cx).workspaces() {
        let keys: Vec<(String, f64)> = w.read(cx).panes.iter().map(|p| p.view.read(cx).session()).map(|s| (s.name(), s.typed_at())).collect();
        for (name, at) in keys {
            if typed.insert(name.clone(), at).is_some_and(|was| at > was) {
                mascot::on_typing(&name, cx);
            }
        }
    }
    let terminals: Vec<Value> = Desk::global(cx).read(cx).clone_places(cx).into_iter().filter_map(|(window, w)| terminal(window, &w, cx)).collect();
    let Some(workspace) = main_workspace(cx) else { return };
    let at = |id: &str, b: Bounds<Pixels>| {
        let n = |p: Pixels| f32::from(p).round() as i64;
        json!({ "id": id, "x": n(b.origin.x), "y": n(b.origin.y), "w": n(b.size.width), "h": n(b.size.height) })
    };
    let home = workspace.read(cx).front_page().is_some_and(|p| p == crate::workspace::HOME);
    let marks = MARKS.with_borrow(Clone::clone);
    let (mut panels, mut nav) = (Vec::new(), Vec::new());
    if home {
        panels.extend(Home::drawn(cx).into_iter().map(|(id, b)| at(id, b)));
    }
    for (id, b) in &marks {
        match id.split_once(':') {
            Some(("side", key)) => {
                panels.push(at(id, *b));
                nav.push(at(&format!("fold:{key}"), *b));
            }
            Some(("view" | "settings", _)) => nav.push(at(id, *b)),
            Some(("spend" | "scroll", _)) if home => nav.push(at(id, *b)),
            _ => {}
        }
    }
    let now = json!([terminals, panels, nav]);
    if now != *told {
        mascot::set_surfaces(terminals, panels, nav, cx);
        *told = now;
    }
}

/// A window of terminals on the screen, as she sees it: she stands on its title bar and presses its close button.
fn terminal(window: AnyWindowHandle, workspace: &Entity<Workspace>, cx: &mut App) -> Option<Value> {
    let (number, r, scale) = window.update(cx, |_, window, cx| mascot::beside_main(window, cx)).ok()??;
    let (name, ended) = front(workspace, cx)?;
    let floating = pin::is(workspace.entity_id(), cx);
    let brief = Hub::global(cx).read(cx).brief_in(&name);
    let n = |v: f64| v.round() as i64;
    let mut t = json!({
        "id": name, "sid": brief.map_or("", |b| b.id.as_str()), "status": brief.map_or("idle", |b| b.status.as_str()),
        "wn": number, "floating": floating, "canClose": !ended,
        "x": n(r.x), "y": n(r.y), "w": n(r.w), "h": n(r.h),
    });
    if !ended {
        // The traffic light's place, or the last of Windows' buttons.
        let (x, y, w, h) = if cfg!(windows) { (r.w - 46.0 * scale, 0.0, 46.0, 32.0) } else { (14.0, 12.0, 14.0, 14.0) };
        (t["cx"], t["cy"], t["cw"], t["ch"]) = (n(r.x + x).into(), n(r.y + y * scale).into(), n(w * scale).into(), n(h * scale).into());
    }
    Some(t)
}
