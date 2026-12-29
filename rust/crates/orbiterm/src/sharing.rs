//! Shared notes on the line to the server: the calls, the notes' own sockets and their files.

use crate::ui::online::{Online, OnlineEvent};
use anyhow::{Result, anyhow};
use gpui::*;
use orbiterm_cloud::Client;
use orbiterm_cloud::attachments as server_files;
use orbiterm_cloud::client::NotesTicket;
use orbiterm_cloud::notesocket::{NoteSocket, Said};
use orbiterm_notes::attachments;
use orbiterm_notes::line::{LineEvents, NotesServer, Socket, SocketEvent, Ticket};
use orbiterm_notes::sync::Sharing;
use orbiterm_ui_notes as notes;
use serde_json::Value;
use std::sync::Arc;

struct Server(Client);

struct Line(NoteSocket);

impl Socket for Line {
    fn send(&self, bytes: Vec<u8>) {
        self.0.send(bytes);
    }

    fn close(&self) {
        self.0.close();
    }
}

impl NotesServer for Server {
    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        match self.0.call(method, path, body.as_ref()) {
            Ok(v) => Ok(v),
            Err(e) if e.is_offline() => Err(anyhow!("offline")),
            Err(e) => Ok(e.to_value()),
        }
    }

    fn ticket(&self, shared_id: &str) -> Ticket {
        match self.0.notes_ticket(shared_id) {
            NotesTicket::Url(u) => Ticket::Url(u.into()),
            NotesTicket::Gone => Ticket::Gone,
            NotesTicket::Error(_) => Ticket::Error,
        }
    }

    fn connect(&self, url: &str, events: LineEvents) -> Result<Box<dyn Socket>> {
        let socket = NoteSocket::open(self.0.clone(), url.parse()?, move |said| {
            events.send(match said {
                Said::Open => SocketEvent::Open,
                Said::Binary(b) => SocketEvent::Binary(b),
                Said::Text(t) => SocketEvent::Text(t),
                Said::Closed(code) => SocketEvent::Closed(code),
            })
        })?;
        Ok(Box::new(Line(socket)))
    }
}

/// Files of shared notes, to and from the server's storage.
struct Files(Client);

impl notes::transfer::Files for Files {
    fn upload(&self, data: &[u8], sha: &str, note: &str, name: &str, mime: &str) -> Result<String, String> {
        server_files::upload(&self.0, data, sha, note, name, mime)
    }

    fn download(&self, att: &str) -> Result<(Vec<u8>, String, Option<String>), String> {
        let got = server_files::download(&self.0, att)?;
        if attachments::looks_like_program(&got.data) {
            return Err("blocked_type".into());
        }
        Ok((got.data, got.sha, got.name.as_deref().map(attachments::clean_name)))
    }
}

struct Shared(Arc<Sharing>);
impl Global for Shared {}

/// Ties the notes to the server. After both are there.
pub fn init(cx: &mut App) {
    let (Some(library), Some(online)) = (notes::state::library(cx), Online::global(cx)) else { return };
    let client = online.read(cx).cloud.client().clone();
    let sharing = Sharing::new(library, Arc::new(Server(client.clone())));
    notes::set_files(Arc::new(Files(client)), cx);
    notes::set_sharing(sharing.clone(), cx);
    cx.set_global(Shared(sharing.clone()));
    cx.subscribe(&online, move |online, event: &OnlineEvent, cx| match event {
        OnlineEvent::Live(v) => sharing.event(v),
        OnlineEvent::State if online.read(cx).state.registered != Some(true) => sharing.set_account(None),
        _ => {}
    })
    .detach();
}

/// The network came or went: a shared note whose line is down says so at once.
pub fn network(up: bool, cx: &mut App) {
    if let Some(s) = cx.try_global::<Shared>() {
        s.0.network(up);
        cx.refresh_windows();
    }
}

/// The computer woke up: the notes' lines don't wait out their turn.
pub fn back(cx: &App) {
    if let Some(s) = cx.try_global::<Shared>() {
        s.0.net_back();
    }
}
