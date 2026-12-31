//! AIs giving work to one another (`orbiterm_notes::helpers`): what that asks of the app's terminals.

use super::{AppHost, Running, connect};
use crate::hub::Helping;
use crate::workspace::shell_in;
use crate::{desk, quit, restore};
use gpui::App;
use orbiterm_base::links::{Launch, Links};
use orbiterm_base::screen::Screen;
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_notes::ai;
use orbiterm_notes::helpers::{self, Helpers, Opening};
use orbiterm_term::session;
use std::collections::HashSet;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

static HELPERS: OnceLock<Arc<Helpers>> = OnceLock::new();

/// Who works for whom among the AIs in this app's terminals. None before the server is there.
pub fn helpers() -> Option<&'static Arc<Helpers>> {
    HELPERS.get()
}

/// The part only the window's thread can do.
pub(super) enum Ask {
    Screen(String, SyncSender<Option<Screen>>),
    Focus(String, bool),
    Open(Box<Opening>, SyncSender<Option<String>>),
    End(String),
}

impl AppHost {
    fn tell(&self, ask: Ask) {
        let _ = self.asks.try_send(super::Ask::Helper(ask));
    }

    pub(super) fn screen_of(&self, session: &str) -> Option<Screen> {
        self.ask(|tx| super::Ask::Helper(Ask::Screen(session.to_owned(), tx))).flatten()
    }

    pub(super) fn tell_focus(&self, session: &str, on: bool) {
        self.tell(Ask::Focus(session.to_owned(), on));
    }

    pub(super) fn open(&self, opening: Opening) -> Option<String> {
        // A shell takes its time to start on a busy computer: given up on early it would come all the same, and be nobody's.
        let (tx, answer) = sync_channel(1);
        self.tell(Ask::Open(Box::new(opening), tx));
        answer.recv_timeout(Duration::from_secs(20)).ok().flatten()
    }

    pub(super) fn end(&self, session: &str) {
        self.tell(Ask::End(session.to_owned()));
    }
}

pub(super) fn answer(ask: Ask, cx: &mut App) {
    match ask {
        Ask::Screen(name, tx) => {
            let _ = tx.send(desk::view_of(&name, cx).map(|v| v.read(cx).looks()));
        }
        Ask::Focus(name, on) => {
            if let Some(v) = desk::view_of(&name, cx) {
                v.read(cx).report_focus(on);
            }
        }
        Ask::Open(opening, tx) => {
            let _ = tx.send(open(*opening, cx));
        }
        Ask::End(name) => {
            if desk::at(&name, cx, |w, id, window, cx| w.end_helper(id, window, cx)).is_none()
                && let Some(s) = session::named(&name)
            {
                s.end();
            }
        }
    }
}

fn open(o: Opening, cx: &mut App) -> Option<String> {
    let launch = session::Launch { command: Some(o.command), giver: Some(o.giver.clone()), ..shell_in(o.folder) };
    desk::at(&o.giver, cx, |w, giver, window, cx| {
        let id = w.open_helper(giver, &o.after, launch, o.from, window, cx)?;
        w.name(id, o.name, cx)
    })?
}

/// Starts looking after them: `host` is what they ask of the app.
pub(super) fn begin(host: Arc<AppHost>) -> Arc<Helpers> {
    let list = HELPERS.get_or_init(|| {
        let tabs = restore::layout_path();
        let name = tabs.file_name().map(|n| n.to_string_lossy().replace("tabs-", "helpers-")).unwrap_or_default();
        Helpers::new(host, tabs.with_file_name(name))
    });
    list.switched();
    list.clone()
}

/// The switch in the settings went on or off.
pub fn switched(cx: &mut App) {
    if let Some(list) = helpers() {
        list.switched();
    }
    super::refresh(cx);
    tell_ais(cx);
}

/// The helpers' server into the AIs' settings, or out of them, as the switch says. A trial's own is put there too: only through it
/// can an AI open another beside itself in the trial's windows.
pub(super) fn tell_ais(cx: &mut App) {
    if let Some(r) = cx.try_global::<Running>() {
        let names = r.config.names();
        ai::sync(r.config.helpers_name(), connect::helpers_launcher(&r.config), helpers::on, move || ClaudeAccounts::sync_mcp(&names.each_ref().map(String::as_str)));
    }
}

/// A terminal ended: the user closed it, or its shell exited by itself with `code`.
pub fn ended(session: &str, closed: bool, code: Option<u32>) {
    if let Some(list) = helpers() {
        list.ended(session, closed, code);
    }
}

/// The terminals of the last run are back.
pub fn sessions_back() {
    if let Some(list) = helpers() {
        list.restore(&session::live().iter().map(|s| s.name()).collect());
    }
}

pub(super) fn stopping() -> bool {
    quit::going()
}

/// What the engine asks: which commands open an AI, and who works for whom.
pub struct ForEngine;

impl Helping for ForEngine {
    fn opens(&self, command: &str) -> HashSet<&'static str> {
        helpers::opened_by(command)
    }

    fn links(&self, live: &[(String, i32)], launches: &[Launch]) -> Links {
        helpers().map(|list| list.links(live, launches)).unwrap_or_default()
    }
}
