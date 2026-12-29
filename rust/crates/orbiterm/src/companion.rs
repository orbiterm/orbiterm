//! Viktoria, who walks over the screen (`orbiterm-web`'s `mascot`): what she can stand on and tap in the main window, what the app
//! tells her, and what her hands do here. While she is off nothing of this runs.

use crate::activity;
use crate::desk::Desk;
use crate::home::Home;
use crate::hub::{Hub, HubEvent};
use crate::pages;
use crate::ui::online::{Online, OnlineEvent};
use crate::window::{self, main_workspace};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::prefs;
use orbiterm_cloud::platform;
use orbiterm_ui_settings::{self as settings, Changed, MascotAsset};
use orbiterm_web::mascot::{self, Asset};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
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
            Some(("settings", "close")) => window::quietly(cx, |window, cx| pages::close("settings", window, cx)),
            // Never the pane that was open last: it may be Account.
            Some(("settings", "open")) => window::quietly(cx, |window, cx| settings::open_settings(Some("appearance"), window, cx)),
            Some(("settings", pane)) => {
                if let Some(pane) = pane.strip_prefix("pane:").and_then(|p| PANES.into_iter().find(|own| *own == p)) {
                    window::quietly(cx, move |window, cx| {
                        if pages::frame(cx).and_then(|f| f.front_page(cx)).is_some_and(|p| p == "settings") {
                            settings::open_settings(Some(pane), window, cx);
                        }
                    });
                }
            }
            _ => {}
        }
    }

    /// She only puts a chat away that waits for a prompt, as ⌘W does: it goes on, and what was typed in it stays.
    fn press_close(&self, id: &str, cx: &mut App) -> bool {
        self.hide_terminal(id, cx);
        true
    }

    fn hide_terminal(&self, id: &str, cx: &mut App) {
        if Hub::global(cx).read(cx).brief_in(id).is_none_or(|b| b.status != "idle") {
            return;
        }
        let name = id.to_owned();
        window::quietly(cx, move |window, cx| {
            let Some(w) = main_workspace(cx) else { return };
            w.update(cx, |w, cx| {
                if let Some(id) = w.by_session(&name, cx).filter(|id| w.panes.iter().any(|p| p.view.entity_id() == *id)) {
                    w.park(id, window, cx);
                    // Keys still on their way land nowhere instead of in the terminal that comes to the front.
                    window.blur(cx);
                }
            });
        });
    }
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

/// The user's own profile shows her as she is here, not as the server last heard.
fn tell_profile(cx: &mut App) {
    orbiterm_ui_profile::profile::set_own_mascot(Some(if mascot::stored_enabled() { i64::from(mascot::mischief()) } else { -1 }), cx);
}

pub fn init(window: &mut Window, cx: &mut App) {
    mascot::init(
        Rc::new(Hands),
        |cx| {
            settings::redraw(cx);
            crate::keys::bind(cx);
            wake(cx);
        },
        cx,
    );
    mascot::set_main(window, cx);
    tell_profile(cx);
    let bus = settings::bus(cx);
    cx.subscribe(&bus, |_, what: &Changed, cx| match what {
        Changed::Pref("mascotEnabled") => {
            mascot::switched(cx);
            tell_profile(cx);
        }
        Changed::Pref("mascotMischief") => {
            mascot::set_mischief(mascot::mischief(), cx);
            tell_profile(cx);
        }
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
    let Some(workspace) = main_workspace(cx) else { return };
    let at = |id: &str, b: Bounds<Pixels>| {
        let n = |p: Pixels| f32::from(p).round() as i64;
        json!({ "id": id, "x": n(b.origin.x), "y": n(b.origin.y), "w": n(b.size.width), "h": n(b.size.height) })
    };
    let w = workspace.read(cx);
    let home = w.front_page().is_some_and(|p| p == crate::workspace::HOME);
    let hub = Hub::global(cx);
    let hub = hub.read(cx);
    let marks = MARKS.with_borrow(Clone::clone);
    let shown = w.shown();
    let terminals = shown.iter().filter_map(|(id, b)| {
        let name = w.pane(*id)?.view.read(cx).session().name();
        let brief = hub.brief_in(&name);
        let mut t = at(&name, *b);
        t["status"] = brief.map_or("terminal", |b| b.status.as_str()).into();
        t["sid"] = brief.map_or("", |b| b.id.as_str()).into();
        // The × she presses is the tab's: a terminal beside others has none of its own there.
        let close = marks.get("x").filter(|_| shown.len() == 1 && brief.is_some());
        t["canClose"] = close.is_some().into();
        if let Some(x) = close {
            let x = at("x", *x);
            (t["cx"], t["cy"], t["cw"], t["ch"]) = (x["x"].clone(), x["y"].clone(), x["w"].clone(), x["h"].clone());
        }
        Some(t)
    });
    let terminals: Vec<Value> = terminals.collect();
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
