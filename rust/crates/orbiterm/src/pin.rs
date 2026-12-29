//! The pin on a terminal window's head: the window stays above every other app's windows, on every Space. It is kept per window
//! while the app runs; a tab or terminal torn off a pinned window gets a pinned window.

use crate::native;
use gpui::*;
use std::collections::HashSet;

/// The terminals' places (their workspaces) of the pinned windows.
#[derive(Default)]
struct Pinned(HashSet<EntityId>);
impl Global for Pinned {}

pub fn is(workspace: EntityId, cx: &App) -> bool {
    cx.try_global::<Pinned>().is_some_and(|p| p.0.contains(&workspace))
}

pub fn set(workspace: EntityId, on: bool, window: &Window, cx: &mut App) {
    let pinned = cx.default_global::<Pinned>();
    if on { pinned.0.insert(workspace) } else { pinned.0.remove(&workspace) };
    native::pin(window, on);
}

pub fn toggle(workspace: EntityId, window: &Window, cx: &mut App) {
    set(workspace, !is(workspace, cx), window, cx);
}

/// A window went: its pin with it.
pub fn forget(workspace: EntityId, cx: &mut App) {
    cx.default_global::<Pinned>().0.remove(&workspace);
}
