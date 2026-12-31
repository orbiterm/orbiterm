//! The first launch's welcome, "what's new" after an update, tips, and the update button with its notices.
//!
//! - `welcome::Welcome`: the first launch's screen (sign in with GitHub or e-mail, or just a hacker name). It covers its whole
//!   window and can't be closed: the app puts it on top of the window while `needed(&state)` and drops it on
//!   `welcome::Done`.
//! - `update::UpdateButton`: the top bar's button, green while a build waits, red while XP is paused, a download bar on it.
//! - `whatsnew::open_whats_new(…)` / `open_tips(…)`: dialogs, as sheets.
//! - `tips::TipOfDay`: the dashboard's tip of the day, beside the control it is about.
//! - `notices::Notices`: the corner's notes: a build is out, "updated by itself", the forced restart's countdown.

pub mod notices;
pub mod tips;
pub mod update;
#[allow(clippy::module_inception)]
pub mod welcome;
pub mod whatsnew;

pub use crate::{notes, rich};
pub use welcome::{Done, Welcome, new};

use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::cloud::{Link, State};
use orbiterm_ui::online::Online;
use orbiterm_ui::scope::cpx;
use orbiterm_ui::{self as ui, c, em};

/// "PC" or "Mac", as the texts name this computer.
pub fn machine() -> &'static str {
    if cfg!(windows) { "PC" } else { "Mac" }
}

/// An API or app error code as a friendly line: `errors.<code>`, else the generic one.
pub fn err(code: &str) -> String {
    let key = format!("errors.{code}");
    let found = tp(&key, &[("machine", machine())]);
    if found == key { t("common.error.generic") } else { found }
}

/// `.hk-h`: a dialog's heading.
pub(crate) fn heading(text: &str) -> Div {
    if let Some(own) = ui::hand::section(text) {
        return own.mb(cpx(7.0));
    }
    let size = em(0.82);
    ui::shape::spaced(text, 0.18).mb(cpx(7.0)).text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(size)
}

/// Whether the welcome has to be up: the API answers and there is no account yet, or one without its name.
pub fn needed(s: &State) -> bool {
    let reachable = matches!(s.link, Link::Online | Link::Suspended);
    reachable && (s.registered == Some(false) || (s.registered == Some(true) && s.hacker_name.as_deref().is_none_or(str::is_empty)))
}

/// The state a view shows: the one given to it (a picture), else the app's.
pub(crate) fn current(over: &Option<State>, cx: &App) -> State {
    over.clone().or_else(|| Online::global(cx).map(|o| o.read(cx).state.clone())).unwrap_or_default()
}

/// "#0427" for a tag.
pub(crate) fn tag_text(tag: Option<i64>) -> String {
    tag.map(|t| format!("#{t:04}")).unwrap_or_default()
}
