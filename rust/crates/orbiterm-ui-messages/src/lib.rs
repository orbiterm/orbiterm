#![allow(clippy::type_complexity, clippy::too_many_arguments, clippy::result_large_err)]
//! Orbiterm's friends and messages screens: the friends page, the chat window, the notices in the corner of the screen.

pub mod banner;
pub mod body;
pub mod chat;
pub mod chat_window;
pub mod data;
pub mod emoji;
pub mod friends;
mod native;
pub mod notice;
pub mod parts;
pub mod store;
pub mod text;

use gpui::*;
use orbiterm_ui::{TEXT, em};
use parking_lot::RwLock;
use std::rc::Rc;

/// What these screens show or do that belongs to other parts of the app. Without one, its place stays empty.
#[derive(Clone, Default)]
pub struct Hooks {
    /// The flames along the bottom of a friend's card who is on fire today (1, or 2 the hottest); the second number is the
    /// card's place, so neighbours don't look alike.
    pub tongues: Option<Rc<dyn Fn(i64, u32) -> AnyElement>>,
    /// A badge's picture, by its id and tier, this many em wide; and its two names.
    pub badge: Option<Rc<dyn Fn(&str, i64, f32, &mut App) -> AnyElement>>,
    pub badge_name: Option<Rc<dyn Fn(&str, &mut App) -> String>>,
    pub tier_name: Option<Rc<dyn Fn(&str, i64, &mut App) -> String>>,
    /// Your badges and your shield, for your card on the friends page. `Messages` is to be notified when they change.
    pub badges: Option<Rc<dyn Fn(&App) -> Option<MyBadges>>>,
    pub shield: Option<Rc<dyn Fn(&mut App) -> Option<AnyElement>>>,
    /// The rocket button on a friend's card, and its line in their menu.
    pub attack: Option<Rc<dyn Fn(&str, &mut App) -> AnyElement>>,
    pub attack_item: Option<Rc<dyn Fn(&str, &mut App) -> Option<orbiterm_ui::menu::Item>>>,
    /// Your rocket at this friend: whether it locks on now (their buttons stay in sight then), and what it does to their card, whose
    /// picture is at (left, top, side).
    pub locking: Option<fn(&str, &App) -> bool>,
    pub strike: Option<Rc<dyn Fn(&str, (f32, f32, f32), &mut App) -> Option<Strike>>>,
    /// Under the newest rocket somebody fired at you: how long your shield holds, and "Fire back". None once it is over.
    pub fire_back: Option<Rc<dyn Fn(&str, &mut App) -> Option<AnyElement>>>,
    /// How much bigger the user made the app's text, for the windows opened here.
    pub scale: Option<fn() -> f32>,
}

/// Drawn over a friend's card, and how far the card is off its place while it is hit.
pub struct Strike {
    pub over: AnyElement,
    pub shake: (f32, f32),
}

#[derive(Clone, Default)]
pub struct MyBadges {
    pub earned: i64,
    /// The one you display: its id and tier.
    pub shown: Option<(String, i64)>,
    /// The service medal can be taken.
    pub medal: bool,
}

struct Set(Hooks);
impl Global for Set {}

pub fn set_hooks(hooks: Hooks, cx: &mut App) {
    cx.set_global(Set(hooks));
}

pub(crate) fn hooks(cx: &App) -> Hooks {
    cx.try_global::<Set>().map(|s| s.0.clone()).unwrap_or_default()
}

/// The size of one em in a window of ours.
pub(crate) fn rem(cx: &App) -> Pixels {
    px(TEXT * hooks(cx).scale.map_or(1.0, |s| s()))
}

/// The app's web pages were measured in points at its smallest text; here they follow the text.
pub(crate) fn u(points: f32) -> Rems {
    em(points / TEXT)
}

static PLAYER: RwLock<fn(&str)> = RwLock::new(orbiterm_ui::sound::play);

/// Plays the sounds of these screens some other way: a program that only draws them has none.
pub fn set_player(play: fn(&str)) {
    *PLAYER.write() = play;
}

pub(crate) fn sfx(name: &str) {
    PLAYER.read()(name);
}

/// The font of messages and names: the system's, as messages.css has it. Emoji come from it too: it falls back to the
/// system's colour emoji (naming that font itself loads no glyphs).
pub fn sans() -> SharedString {
    if cfg!(target_os = "macos") { ".SystemUIFont".into() } else { "Segoe UI".into() }
}
