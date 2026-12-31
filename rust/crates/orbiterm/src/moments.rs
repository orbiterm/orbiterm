//! What comes over the screen: a level-up, the flames, a ship on its way, the alarm of a program that burns a core. The screens
//! of `orbiterm-ui-moments` draw them; here they get their windows, each only while there is something to show, and are told what
//! the app knows. The cards of the corner stand with the others (corner.rs).

use crate::hub::{Hub, HubEvent};
use crate::panel::{self, Spot};
use crate::ui::online::Online;
use crate::window::in_main;
use crate::{cleanup, joins};
use gpui::prelude::*;
use gpui::*;
use orbiterm_engine::view::StateView;
use orbiterm_model::streamer;
use orbiterm_ui_community::inbox;
use orbiterm_ui_messages::MyBadges;
use orbiterm_ui_messages::store::{Messages, MessagesEvent};
use orbiterm_ui_moments::model::{Clash, Runaway};
use orbiterm_ui_moments::show::Show;
use orbiterm_ui_moments::{Alarm, MomentEvent, Moments, Screen, What, attack};
use orbiterm_ui_profile::{badge_art, badges, profile};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    /// A level-up or a badge: it takes the clicks and the keys.
    Takeover,
    Flames,
    Alarm,
    Ship,
}

#[derive(Default)]
struct Stage {
    open: HashMap<Kind, AnyWindowHandle>,
    /// When what they show now came: whatever goes wrong in it, the screen is the user's again soon.
    since: HashMap<Kind, Instant>,
    /// Keys do nothing until then.
    locked: Option<Instant>,
    /// The files two chats write, as last seen; None before the first look: what was so at the start is no news.
    clashes: Option<HashSet<String>>,
}
impl Global for Stage {}

/// Once the line to the server is there.
pub fn init(cx: &mut App) {
    badge_art::hook();
    cx.set_global(Stage::default());
    let moments = orbiterm_ui_moments::init(cx);
    hear_moments(&moments, cx);
    take_keys(&moments, cx);
    let messages = Messages::init(cx);
    hear_friends(&messages, &moments, cx);
    hear_orb(&moments, cx);
    hear_engine(cx);
    profile::on_attack(|id, _, cx| attack::press(id, cx), cx);
    lend_to_messages(&messages, cx);
}

/// What they ask for: a window, the keys, the place a card is about.
fn hear_moments(moments: &Entity<Moments>, cx: &mut App) {
    cx.subscribe(moments, |moments, event: &MomentEvent, cx| match event.clone() {
        // The corner's window looks at the cards itself.
        MomentEvent::Show { .. } | MomentEvent::Hide => {}
        MomentEvent::Takeover { on } => show(Kind::Takeover, on.then_some((0.0, 0.0)), &moments, cx),
        MomentEvent::Flames { on } => show(Kind::Flames, on.then_some((0.0, 0.0)), &moments, cx),
        MomentEvent::Attack { on } => show(Kind::Ship, on.then_some((0.0, 0.0)), &moments, cx),
        MomentEvent::Alarm { size } => show(Kind::Alarm, size, &moments, cx),
        MomentEvent::Lock { ms } => {
            let (stage, now) = (cx.global_mut::<Stage>(), Instant::now());
            stage.locked = (ms > 0).then(|| now + Duration::from_millis(ms.min(4000)));
            if ms > 0 {
                stage.since.insert(Kind::Takeover, now);
            }
        }
        MomentEvent::Open(what) => open(what, cx),
        MomentEvent::Orb(orb) => {
            if let Some(online) = Online::global(cx) {
                online.read(cx).cloud.take_orb(&orb);
            }
        }
    })
    .detach();
}

/// The keys while one of them is locked or holds the screen: any key ends a level-up.
fn take_keys(moments: &Entity<Moments>, cx: &mut App) {
    let skips = moments.downgrade();
    cx.intercept_keystrokes(move |_, _, cx| {
        let stage = cx.global_mut::<Stage>();
        if stage.locked.take_if(|t| *t <= Instant::now()).is_none() && stage.locked.is_some() {
            return cx.stop_propagation();
        }
        if stage.open.contains_key(&Kind::Takeover) {
            cx.stop_propagation();
            let _ = skips.update(cx, |m, cx| m.skip(cx));
        }
    })
    .detach();
}

/// The friends as the messages know them.
fn hear_friends(messages: &Entity<Messages>, moments: &Entity<Moments>, cx: &mut App) {
    let tell = moments.clone();
    let friends = move |messages: &Entity<Messages>, cx: &mut App| {
        let (snap, showing) = messages.read_with(cx, |m, _| (m.raw().clone(), m.showing()));
        tell.update(cx, |m, cx| {
            m.set_snapshot(&snap, cx);
            m.set_showing(showing, cx);
        });
    };
    friends(messages, cx);
    cx.subscribe(messages, move |messages, event: &MessagesEvent, cx| {
        if matches!(event, MessagesEvent::Friends | MessagesEvent::Open(_)) {
            friends(&messages, cx);
        }
    })
    .detach();
}

/// Your ORB's prices and limits (the attack's price on a friend's Fire button): once now, as the line's hello asks for them, and
/// with every heartbeat.
fn hear_orb(moments: &Entity<Moments>, cx: &mut App) {
    let asked = crate::ui::online::ask(cx, orbiterm_cloud::orbs::orb_me);
    let tell = moments.clone();
    cx.spawn(async move |cx| {
        if let Ok(me) = asked.await
            && let Some(orb) = me.orb
        {
            cx.update(|cx| tell.update(cx, |m, cx| {
                m.world.orb.merge(&orb);
                cx.notify();
            }));
        }
    })
    .detach();
    if let Some(online) = Online::global(cx) {
        let tell = moments.clone();
        cx.observe(&online, move |online, cx| {
            if let Some(orb) = online.read(cx).state.orb.clone() {
                tell.update(cx, |m, cx| {
                    let before = m.world.orb.clone();
                    m.world.orb.merge(&orb);
                    if m.world.orb != before {
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
}

/// The programs that burn a core, and the files two chats write.
fn hear_engine(cx: &mut App) {
    cleanup::on_runaways(
        |found, cx| {
            let list = found.iter().map(|r| Runaway { pid: r.pid.into(), started: r.started, cpu: r.cpu }).collect();
            if let Some(m) = Moments::global(cx) {
                m.update(cx, |m, cx| m.set_runaways(list, cx));
            }
        },
        cx,
    );
    let hub = Hub::global(cx);
    cx.subscribe(&hub, |hub, event: &HubEvent, cx| {
        if matches!(event, HubEvent::State)
            && let Some(state) = hub.read(cx).raw.clone()
        {
            clashes(&state, cx);
        }
    })
    .detach();
}

/// What the friends' cards show of the badges, the flames and the attack.
fn lend_to_messages(messages: &Entity<Messages>, cx: &mut App) {
    let own = badges::store(cx);
    own.update(cx, |s, cx| s.want_mine(cx));
    let told = messages.downgrade();
    cx.observe(&own, move |_, cx| {
        let _ = told.update(cx, |_, cx| cx.notify());
    })
    .detach();
    let friends = messages.downgrade();
    orbiterm_ui_messages::set_hooks(
        orbiterm_ui_messages::Hooks {
            tongues: Some(Rc::new(|fire, place| orbiterm_ui_profile::flame::flame(("friend-fire", place as usize), fire >= 2, 13.0, 7.0).rounded(10.0).in_cells(orbiterm_ui::hand::own()).into_any_element())),
            badge: Some(Rc::new(|id, tier, side, cx| badge_art::view(id, tier, side, cx).into_any_element())),
            badge_name: Some(Rc::new(|id, cx| badge_art::name(id, "", cx))),
            tier_name: Some(Rc::new(|id, tier, cx| badge_art::tier_name(id, tier, None, cx))),
            badges: Some(Rc::new(move |cx| my_badges(&own, cx))),
            shield: Some(Rc::new(attack::shield_chip)),
            attack: Some(Rc::new(attack::button)),
            attack_item: Some(Rc::new(attack::item)),
            fire_back: Some(Rc::new(attack::fire_back_row)),
            locking: Some(orbiterm_ui_moments::locking),
            strike: Some(Rc::new(move |id, picture, cx| {
                let hit = orbiterm_ui_moments::strike(id, picture, cx)?;
                // A card that burns by itself (their hours) doesn't get a second fire.
                let burns = friends.upgrade().is_some_and(|m| m.read(cx).friend(id).is_some_and(|f| f.fire > 0));
                let fire = (hit.burn > 0.0 && !burns).then(|| {
                    // The spot under the card: 70% wide and 66 px tall, tallest in the middle; the reach falls over the second half.
                    let reach = |ms: f32| {
                        let x = (ms / 2500.0).min(1.0);
                        let low = if x < 0.5 { 0.0 } else { (x - 0.5) / 0.5 };
                        66.0 * 0.66 * (1.0 - 0.55 * low.powf(1.3))
                    };
                    div().absolute().left(relative(0.06)).bottom_0().w(relative(0.7)).h(rems(66.0 / 12.5)).child(orbiterm_ui_moments::firelight(hit.burn)).child(orbiterm_ui_profile::flame::flame("strike-fire", false, 0.0, 12.0).mound().life(2500.0).reach_over(reach))
                });
                Some(orbiterm_ui_messages::Strike { over: div().absolute().inset_0().children(fire).child(hit.over).into_any_element(), shake: hit.shake })
            })),
        },
        cx,
    );
}

/// Your badges, for your card among the friends: none without an account.
fn my_badges(store: &Entity<badges::Store>, cx: &App) -> Option<MyBadges> {
    Online::global(cx).filter(|o| o.read(cx).state.registered == Some(true))?;
    let store = store.read(cx);
    let mine = store.mine()?;
    // A guest has no badges to count.
    if mine["signedIn"].as_bool() != Some(true) {
        return None;
    }
    let earned = mine["badges"].as_array().map_or(0, |l| l.iter().filter(|b| b["tier"].as_i64().unwrap_or(0) > 0).count());
    Some(MyBadges { earned: earned as i64, shown: store.displayed(), medal: mine["prestige"]["can"] == true })
}

/// The app came to the front, or went behind others.
pub fn set_front(front: bool, cx: &mut App) {
    // Less motion may have been asked for in the system's settings meanwhile.
    if front {
        gpui_base::apply_system_reduce_motion(cx);
    }
    if let Some(m) = Moments::global(cx) {
        m.update(cx, |m, cx| m.set_focus(front, cx));
    }
}

/// Whether one of them holds the screen: nothing else of the app moves its windows then.
pub fn hold_screen(cx: &App) -> bool {
    cx.try_global::<Stage>().is_some_and(|s| !s.open.is_empty())
}

/// Opens a window for `kind`, moves it when it is there, or closes it (no size).
fn show(kind: Kind, size: Option<(f32, f32)>, moments: &Entity<Moments>, cx: &mut App) {
    let Some(size) = size else {
        if let Some(handle) = cx.global_mut::<Stage>().open.remove(&kind) {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
            held(cx);
        }
        return;
    };
    let through = matches!(kind, Kind::Flames | Kind::Ship);
    let spot = match kind {
        Kind::Alarm => Spot::Middle,
        Kind::Flames => Spot::Room,
        _ => Spot::Whole,
    };
    if let Some(handle) = cx.global::<Stage>().open.get(&kind).copied() {
        return panel::stand(handle, spot, size, through, cx);
    }
    let (moments, gone) = (moments.clone(), moments.clone());
    let made = panel::open(spot, size, through, cx, move |_, cx| match kind {
        Kind::Takeover | Kind::Flames => cx.new(|cx| Screen::new(moments, cx)).into(),
        Kind::Alarm => cx.new(|cx| Alarm::new(moments, cx)).into(),
        Kind::Ship => cx.new(|cx| Show::new(moments, cx)).into(),
    });
    if let Some(handle) = made {
        cx.global_mut::<Stage>().open.insert(kind, handle);
        held(cx);
        let most = Duration::from_secs(match kind {
            Kind::Takeover => 16,
            Kind::Ship => 26,
            _ => return,
        });
        cx.global_mut::<Stage>().since.insert(kind, Instant::now());
        cx.spawn(async move |cx| {
            let mut left = most;
            loop {
                cx.background_executor().timer(left).await;
                let on = cx.update(|cx| {
                    let stage = cx.global::<Stage>();
                    if stage.open.get(&kind) != Some(&handle) {
                        return None;
                    }
                    let more = stage.since.get(&kind).and_then(|t| most.checked_sub(t.elapsed())).filter(|d| !d.is_zero());
                    if more.is_none() {
                        tracing::warn!("a show stayed over the screen too long");
                        show(kind, None, &gone, cx);
                    }
                    more
                });
                let Some(more) = on else { break };
                left = more;
            }
        })
        .detach();
    }
}

/// While one of them holds the screen a nudge neither shakes nor buzzes.
fn held(cx: &mut App) {
    let on = hold_screen(cx);
    if let Some(messages) = Messages::global(cx) {
        messages.update(cx, |m, _| m.held = on);
    }
}

/// A click on one of them.
fn open(what: What, cx: &mut App) {
    in_main(cx, move |window, cx| match what {
        What::Profile => profile::open("me", window, cx),
        What::Comments => profile::open_comments(window, cx),
        What::Notifications => inbox::open(window, cx),
        What::Danger => {
            crate::home::Home::open(window, cx);
            cleanup::open_runaways(cx);
        }
        What::Clash => crate::home::Home::open(window, cx),
        What::Chat(friend) => joins::chat_with(&friend, window, cx),
        What::Note(id) => orbiterm_ui_notes::open_shared(&id, window, cx),
        What::NoteDeclined(_) => {}
        What::Env { id, open } => orbiterm_ui_env::invite(&id, open, window, cx),
    });
}

/// Files two chats write now: a new one is told in the corner until it is over.
fn clashes(state: &StateView, cx: &mut App) {
    let Some(moments) = Moments::global(cx) else { return };
    let hub = Hub::global(cx);
    let name = |id: &String| {
        let name = hub.read(cx).session_name(id);
        if streamer::on() { orbiterm_ui::modes::name(&name) } else { name }
    };
    let now: Vec<Clash> = state
        .files
        .iter()
        .filter(|f| f.collision)
        .map(|f| Clash { key: f.p.clone(), file: if streamer::on() { streamer::fake("file", &f.short) } else { f.short.clone() }, path: f.p.clone(), chats: f.clash.iter().map(name).collect() })
        .collect();
    let keys: HashSet<String> = now.iter().map(|c| c.key.clone()).collect();
    let Some(before) = cx.global_mut::<Stage>().clashes.replace(keys.clone()) else { return };
    if before == keys {
        return;
    }
    moments.update(cx, |m, cx| {
        for c in now.into_iter().filter(|c| !before.contains(&c.key)) {
            m.add_clash(c, cx);
        }
        for key in before.difference(&keys) {
            m.clash_over(key, cx);
        }
    });
}
