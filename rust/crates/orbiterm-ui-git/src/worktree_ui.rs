//! What the worktree sheets need from the app, and the entries of a worktree's menu.

use crate::wt_ship::{ShipKind, open_sheet};
use gpui::*;
use orbiterm_base::t;
use orbiterm_git::model_source;
use orbiterm_git::ship_state::Ship;
use orbiterm_ui::layer;
use std::rc::Rc;

/// An AI's chat or a terminal that is open in a worktree.
#[derive(Clone, Debug)]
pub struct Live {
    pub id: String,
    /// "Claude", "Codex"…
    pub name: String,
    /// An AI's; else a terminal.
    pub chat: bool,
    /// The chat's own: at work when "busy" or "waiting".
    pub status: String,
    /// In this app; what runs elsewhere can't be ended here.
    pub in_app: bool,
}

/// The AI that "Ask … to fix" asks.
#[derive(Clone, Debug)]
pub struct ShipAi {
    pub name: String,
    pub sid: String,
    pub kind: String,
}

/// The terminal whose head a sheet is asked from.
#[derive(Clone, Debug)]
pub struct Asked {
    pub session: String,
    /// The AI's chat in it: "Ask … to fix" asks that one.
    pub chat: Option<String>,
}

/// What the app knows and does for the sheets. `top` is the worktree's folder.
pub trait Host {
    /// Everything open in it or in a worktree inside it.
    fn live(&self, top: &str, cx: &mut App) -> Vec<Live>;
    /// Ends the app's own chats and terminals there; false: something still runs.
    fn end_sessions(&self, top: &str, cx: &mut App) -> Task<bool>;
    /// The AI in it: the chat `prefer` if it can be asked, else the one that was used last.
    fn ai(&self, top: &str, prefer: Option<&str>, cx: &mut App) -> Option<ShipAi>;
    /// The title of the chat in it, for a pull request's.
    fn title(&self, top: &str, cx: &mut App) -> Option<String>;
    /// Types the prompt to a chat and sends it; the error says why nothing was typed.
    fn ask_ai(&self, sid: &str, text: &str, cx: &mut App) -> Task<Result<(), String>>;
    fn show_chat(&self, sid: &str, window: &mut Window, cx: &mut App);
    /// Where the terminals are that this one is among, under their head: a sheet asked for there hangs from it.
    fn place(&self, _session: &str, _window: &Window, _cx: &App) -> Option<Bounds<Pixels>> {
        None
    }
    /// The same of the folder picker, for the New sheet it opened.
    fn picker(&self, _window: &Window, _cx: &App) -> Option<Bounds<Pixels>> {
        None
    }
    /// The folder is in the Trash; `kept`: the branch is still there.
    fn deleted(&self, top: &str, branch: &str, sha: &str, kept: bool, cx: &mut App);
}

struct TheHost(Rc<dyn Host>);
impl Global for TheHost {}

pub fn set_host(host: Rc<dyn Host>, cx: &mut App) {
    cx.set_global(TheHost(host));
}

pub(crate) fn host(cx: &App) -> Option<Rc<dyn Host>> {
    cx.try_global::<TheHost>().map(|h| h.0.clone())
}

/// Does what an entry of a worktree's menu says (the ids of `Ship::face` and `Ship::items`).
pub fn ship_action(id: &str, top: &str, window: &mut Window, cx: &mut App) {
    ship_action_from(id, top, None, window, cx);
}

/// The same for the menu in a terminal's head.
pub fn ship_action_from(id: &str, top: &str, asked: Option<Asked>, window: &mut Window, cx: &mut App) {
    let ship = model_source::ship();
    let kind = match id {
        "create" => ShipKind::Create,
        "merge" => ShipKind::Merge,
        "prmerge" => ShipKind::PrMerge,
        "delete" => ShipKind::Delete,
        "openpr" => {
            let s = ship.status(top);
            match s.as_ref().and_then(|s| Ship::open_url(&s.pr.as_ref()?.url, &s.remote.as_ref()?.host)) {
                Some(url) => cx.open_url(&url),
                None => layer::toast(t("ship.note.openPrOnHost"), cx),
            }
            return;
        }
        "changes" => return crate::open_repo(top, window, cx),
        "reveal" => {
            if std::path::Path::new(top).exists() {
                cx.reveal_path(std::path::Path::new(top));
            }
            return;
        }
        _ => return,
    };
    if ship.busy(top).is_none() && (kind == ShipKind::Delete || !ship.is_deleted(top)) {
        ship.refresh(top, true, true);
        open_sheet(kind, top, asked, window, cx);
    }
}
