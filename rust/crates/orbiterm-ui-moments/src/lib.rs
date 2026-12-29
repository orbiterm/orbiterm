#![allow(clippy::type_complexity, clippy::too_many_arguments, clippy::result_large_err)]
//! The notices and takeovers that aren't messages, and the spaceship attack (messages.js and attack*.js of the old pages).
//!
//! The app makes one `Moments` with `init` (it listens to `Online`'s live line itself), feeds it the friends snapshot
//! (`Moments::set_snapshot`) and a few facts (`set_focus`, `set_hold`, `set_runaways`), and puts four views into windows the
//! events ask for:
//!  - `Corner`: the cards at the screen's corner (`MomentEvent::Show` / `Hide`);
//!  - `Screen`: a level-up or a badge reveal over everything (`Takeover`, takes clicks and keys), or the flames along the
//!    edges (`Flames`, every click passing through);
//!  - `Alarm`: the runaway process alarm in the middle of the screen (`Alarm`);
//!  - `attack::Show`: a friend's ship on the whole screen, every click passing through (`Attack`).

pub mod alarm;
pub mod attack;
pub mod blaze;
pub mod corner;
pub mod demo;
mod fire;
pub mod levelup;
pub mod model;
mod pointer;
pub mod reveal;
pub mod screen;
pub mod show;
#[cfg(not(windows))]
pub mod show3d;
pub mod strike;
mod strips;
pub mod world;

pub use alarm::Alarm;
pub use corner::Corner;
pub use model::{Card, Moments, init};
pub use screen::Screen;
pub use strike::{Strike, locking, strike, watching};
pub use world::{Friend, Person, World};

use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::c;
use parking_lot::RwLock;
use std::sync::{Arc, LazyLock};

/// What the app is asked to do with its windows and with the rest of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum MomentEvent {
    /// The corner has a card: show its window at the screen's bottom-right corner, this size (width, height in em).
    Show { size: (f32, f32) },
    /// The corner has nothing: take its window down.
    Hide,
    /// A level-up or a badge reveal takes the whole screen (clicks included), above the menu bar and the Dock; `on: false`
    /// gives it back. Keys are locked meanwhile (`Lock`) and, once it is over, a key or a click ends it (`Moments::skip`).
    Takeover { on: bool },
    /// The flames along the screen's edges: a window of the screen's size above the others, every click passing through.
    Flames { on: bool },
    /// The runaway alarm in the middle of the screen (width, height in em); None takes it down.
    Alarm { size: Option<(f32, f32)> },
    /// The ship's show: a window of the screen's size above everything, every click passing through, on every Space.
    Attack { on: bool },
    /// Keys do nothing for this many milliseconds (at most 4000).
    Lock { ms: u64 },
    /// A click asked the app for something.
    Open(What),
    /// Your ORB came back from a fire or a cancel: hand it to the cloud (`Cloud::take_orb`).
    Orb(orbiterm_cloud::orbs::Orb),
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Your profile (the daily bonus, the flames).
    Profile,
    /// The notifications on the dashboard.
    Notifications,
    /// Your profile at its comments.
    Comments,
    /// The runaway processes' card and the camera flying to the first one.
    Danger,
    /// The dashboard on the files two chats are writing.
    Clash,
    /// The chat with this friend.
    Chat(String),
    /// A shared note that was accepted from its card: open it (its id).
    Note(String),
    /// A shared note's invite was declined (its id).
    NoteDeclined(String),
    /// A shared env's invite: open it where the files go, or only decline it (its id).
    Env { id: String, open: bool },
}

/// How a badge is told and drawn: the profile's badge art, which this crate doesn't own. The defaults are harmless.
pub trait Badges: Send + Sync {
    fn name(&self, id: &str) -> String {
        id.to_owned()
    }
    fn tier_name(&self, _id: &str, _tier: i64, _tiers: i64) -> String {
        String::new()
    }
    /// A medal, a hidden badge or gold and up: more of everything in its reveal.
    fn grand(&self, id: &str, _tier: i64) -> bool {
        id.starts_with("service-")
    }
    /// The colours of its light, the main one and the soft one.
    fn glow(&self, _id: &str, _tier: i64) -> ((u8, u8, u8), (u8, u8, u8)) {
        ((201, 138, 85), (242, 192, 141))
    }
    /// A badge the app has no picture for yet is asked for once (the catalog refreshes), and the reveal waits for it.
    fn known(&self, _id: &str) -> bool {
        true
    }
    /// Its picture, this many pixels square.
    fn art(&self, id: &str, tier: i64, size: Pixels) -> AnyElement {
        let (main, soft) = self.glow(id, tier);
        let letter = id.chars().next().map_or('?', |ch| ch.to_ascii_uppercase()).to_string();
        div()
            .size(size)
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .border_4()
            .border_color(crate::rgb(soft.0, soft.1, soft.2))
            .bg(crate::rgb(main.0, main.1, main.2))
            .text_color(c("ink"))
            .text_size(size * 0.45)
            .font_weight(FontWeight::BOLD)
            .child(letter)
            .into_any_element()
    }
    /// The same, as the reveal's burst shows it: its picture asked at `size`, drawn `shown` wide, `bright` times as bright (the
    /// slam's white heat) and with a gleam a fraction `gleam` of the way across it, when it has one.
    fn art_fx(&self, id: &str, tier: i64, _size: Pixels, shown: Pixels, _bright: f32, _gleam: Option<f32>) -> AnyElement {
        self.art(id, tier, shown)
    }
    /// The takeover is over: let go of what the pictures of a reveal made.
    fn rest(&self) {}
    /// Only its dark shape with its colour around the edge: what stands there until a reveal's burst.
    fn shadow(&self, id: &str, tier: i64, size: Pixels) -> AnyElement {
        let ((r, g, b), _) = self.glow(id, tier);
        div().size(size).p(size * 0.09).child(div().size_full().rounded_full().bg(black()).shadow(vec![screen::glow(rgb(r, g, b).opacity(0.85), size * 0.09)])).into_any_element()
    }
}

struct Plain;
impl Badges for Plain {}

static BADGES: LazyLock<RwLock<Arc<dyn Badges>>> = LazyLock::new(|| RwLock::new(Arc::new(Plain)));

/// The profile's badge art for the reveal and the rare-badge strip.
pub fn set_hooks(badges: Arc<dyn Badges>) {
    *BADGES.write() = badges;
}

pub(crate) fn badges() -> Arc<dyn Badges> {
    BADGES.read().clone()
}

/// The font of the cards: the system's, as messages.css has it.
pub fn sans() -> SharedString {
    if cfg!(target_os = "macos") { ".SystemUIFont".into() } else { "Segoe UI".into() }
}

static SILENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// No sounds at all from here (the pictures of the moments are drawn without any).
pub fn set_silent(on: bool) {
    SILENT.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn sample(name: &str, volume: f32, from: f32) {
    if !SILENT.load(std::sync::atomic::Ordering::Relaxed) {
        orbiterm_ui::sound::sample(name, volume, from);
    }
}

pub(crate) fn play(name: &str) {
    if !SILENT.load(std::sync::atomic::Ordering::Relaxed) {
        orbiterm_ui::sound::play(name);
    }
}

pub(crate) fn now_ms() -> i64 {
    orbiterm_base::now_ms() as i64
}

/// A colour of the theme, or a fixed warm one: the alarms and the attack are not part of any theme.
pub(crate) fn rgb(r: u8, g: u8, b: u8) -> Hsla {
    Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }.into()
}

pub(crate) fn hex(v: u32) -> Hsla {
    rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// This many pixels at the pages' usual text size.
pub(crate) fn u(px: f32) -> Rems {
    orbiterm_ui::em(px / orbiterm_ui::TEXT)
}

/// Gives back what the pictures of a show took: macOS keeps big freed blocks for the next ones (over 80 MB after an
/// attack) until newer ones push them out, so blocks nobody writes to (they cost nothing) go through.
fn tidy(cx: &AsyncApp) {
    if cfg!(target_os = "macos") {
        let soon = cx.background_executor().timer(std::time::Duration::from_secs(1));
        cx.background_spawn(async move {
            soon.await;
            drop(std::hint::black_box((0..64).map(|_| Vec::<u8>::with_capacity(20 << 20)).collect::<Vec<_>>()));
        })
        .detach();
    }
}
