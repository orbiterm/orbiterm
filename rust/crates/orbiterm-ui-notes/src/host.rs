//! What the notes ask of the app around them.

use gpui::*;
use std::rc::Rc;

/// Claude Desktop, as this computer has it.
#[derive(Clone, Copy)]
pub struct Desktop {
    pub found: bool,
    pub connected: bool,
    /// Claude may see the AI chats; without that it is asked for before it is connected.
    pub access: bool,
}

pub trait Host {
    /// What AI may do with the notes is another now: the server and the AIs' own settings follow.
    fn ai_changed(&self, cx: &mut App);
    /// Opens Settings at "privacy" or "claude".
    fn open_settings(&self, pane: &'static str, window: &mut Window, cx: &mut App);
    /// The live chats' projects, (folder, name): a note can be moved to one.
    fn projects(&self, _: &App) -> Vec<(String, String)> {
        Vec::new()
    }
    /// None: not known yet.
    fn desktop(&self, _: &App) -> Option<Desktop> {
        None
    }
    /// Connects Claude Desktop, asking for Claude's access first when it has none. Err: what to say ("" when the user said no).
    fn connect_desktop(&self, _: &mut Window, _: &mut App) -> Task<Result<(), String>> {
        Task::ready(Err(String::new()))
    }
}

struct Handle(Rc<dyn Host>);
impl Global for Handle {}

pub fn set_host(host: Rc<dyn Host>, cx: &mut App) {
    cx.set_global(Handle(host));
}

pub(crate) fn host(cx: &App) -> Option<Rc<dyn Host>> {
    cx.try_global::<Handle>().map(|h| h.0.clone())
}
