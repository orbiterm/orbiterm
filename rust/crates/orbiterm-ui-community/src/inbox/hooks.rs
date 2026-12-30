//! What the inbox asks of the app around it: pages of other areas (the roadmap, the leaderboard, a profile, the feedback
//! window), badge pictures, the shared notes and env. The app sets them once with `set`; what is not set does nothing, or
//! draws a plain stand-in.

use gpui::*;
use std::rc::Rc;

type Go = Option<Rc<dyn Fn(&mut Window, &mut App)>>;
type GoWith = Option<Rc<dyn Fn(&str, &mut Window, &mut App)>>;

type BadgeArt = dyn Fn(&str, i64, f32, Option<(f32, f32)>, &mut App) -> AnyElement;
type EnvTile = dyn Fn(&str, &str, f32, bool, &mut App) -> AnyElement;
type EnvFace = dyn Fn(&str, &str, Option<&str>, f32, &mut App) -> AnyElement;

#[derive(Default, Clone)]
pub struct Hooks {
    /// A badge's picture, `side` rem tall, and the light of its metal round it (css pixels, strength).
    pub badge_art: Option<Rc<BadgeArt>>,
    /// A badge's name (id, the API's own name), its tier's name (id, tier, tiered) and its metal's colour.
    pub badge_name: Option<Rc<dyn Fn(&str, &str, &mut App) -> String>>,
    pub tier_name: Option<Rc<dyn Fn(&str, i64, Option<bool>, &mut App) -> String>>,
    pub metal: Option<Rc<dyn Fn(&str, i64) -> Hsla>>,
    /// The leaderboard, the roadmap, my profile (the badges), my profile at its comments, the feedback window, "what's new".
    pub open_board: Go,
    pub open_roadmap: Go,
    pub open_inventory: Go,
    pub open_comments: Go,
    pub open_feedback: Go,
    pub open_whatsnew: Go,
    /// The chat with a friend (their account id).
    pub open_chat: GoWith,
    /// The badge displayed beside my name (its id), and displaying one of mine there: done once the server has answered.
    pub featured: Option<Rc<dyn Fn(&mut App) -> Option<String>>>,
    pub feature: Option<Rc<dyn Fn(&str, &mut App) -> Task<()>>>,
    /// The badge's full-screen reveal again: (id, tier).
    pub replay_badge: Option<Rc<dyn Fn(&str, i64, &mut Window, &mut App)>>,
    /// A shared note accepted: show it. The sign-in a guest needs first (`why` = "open").
    pub open_note: GoWith,
    pub note_sign_in: GoWith,
    /// The sign-in card itself, to draw in the invite: it calls the function given when this computer has an account.
    pub sign_in_card: Option<Rc<dyn Fn(Rc<dyn Fn(&mut App)>, &mut App) -> AnyView>>,
    /// A shared env's invite: the app answers the API and shows where the files go. (id, open)
    pub env_invite: Option<Rc<dyn Fn(&str, bool, &mut Window, &mut App)>>,
    pub env_sign_in: GoWith,
    /// A shared project's tile (id, title, rem wide, not yet yours) and a person's face (id, name, picture, rem wide).
    pub env_tile: Option<Rc<EnvTile>>,
    pub env_face: Option<Rc<EnvFace>>,
    /// The card of the week that starts on this date (share-card), and its buttons.
    pub week_card: Option<Rc<dyn Fn(&str, &mut Window, &mut App) -> [AnyElement; 2]>>,
    /// Whether this computer has no account yet (a hacker name only): shared invites then ask for the sign-in.
    pub guest: Option<Rc<dyn Fn(&App) -> bool>>,
}

struct Current(Rc<Hooks>);
impl Global for Current {}

pub fn set(hooks: Hooks, cx: &mut App) {
    cx.set_global(Current(Rc::new(hooks)));
}

pub fn get(cx: &App) -> Rc<Hooks> {
    cx.try_global::<Current>().map(|c| c.0.clone()).unwrap_or_default()
}
