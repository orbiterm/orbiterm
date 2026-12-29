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
mod confetti;
pub mod corner;
pub mod demo;
mod fanfare;
mod fire;
pub mod levelup;
pub mod model;
mod pointer;
pub mod reveal;
pub mod screen;
pub mod show;
#[cfg(not(windows))]
pub mod show3d;
mod sparks;
pub mod strike;
mod strips;
pub mod words;
pub mod world;

pub use alarm::Alarm;
pub use corner::Corner;
pub use model::{Card, Moments, init};
pub use screen::Screen;
pub use strike::{Strike, firelight, locking, strike, watching};
pub use world::{Friend, Person, World};

use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::ease;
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

/// What the reveal shows of a badge at one moment.
#[derive(Clone, Copy)]
pub struct Showing {
    /// Its side at rest, and a hundredth of the screen's height, which its lights are measured in.
    pub side: Pixels,
    pub vh: Pixels,
    pub pose: words::Pose,
    /// Until the burst: only its black shape with its colour around the edge.
    pub dark: bool,
    /// The slam's white heat: how many times as bright it is (1 at rest), and how much of its wide glow is left (0..1).
    pub bright: f32,
    pub flare: f32,
    /// How far a gleam has crossed it (0..1), when one does.
    pub gleam: Option<f32>,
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
    fn known(&self, _id: &str) -> bool {
        true
    }
    /// Badges (id, tier) came whose names or pictures the app doesn't have yet: asks for them, and the reveal waits until this is
    /// done. None: they are all here.
    fn ask(&self, _came: &[(String, i64)], _cx: &mut App) -> Option<Task<()>> {
        None
    }
    /// Its picture in the reveal, on a square of its side.
    fn show(&self, _id: &str, _tier: i64, now: Showing) -> AnyElement {
        div().size(now.side).into_any_element()
    }
    /// The takeover is over: let go of what the pictures of a reveal made.
    fn rest(&self) {}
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
