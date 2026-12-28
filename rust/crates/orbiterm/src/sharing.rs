//! Shared notes on the line to the server: the calls, the notes' own sockets and their files.

use crate::ui::online::{Online, OnlineEvent};
use anyhow::{Result, anyhow};
use gpui::*;
use orbiterm_cloud::Client;
use orbiterm_cloud::client::{NotesTicket, sha256_hex};
use orbiterm_cloud::notesocket::{NoteSocket, Said};
use orbiterm_notes::attachments;
use orbiterm_notes::line::{LineEvents, NotesServer, Socket, SocketEvent, Ticket};
use orbiterm_notes::sync::Sharing;
use orbiterm_ui_notes as notes;
use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

/// The API's own limit for a file.
const MAX_FILE: u64 = 20 << 20;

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

/// Files of shared notes, to and from the server's storage. Blocking.
pub struct Files {
    client: Client,
    /// Downloads under way: the API streams two at a time to an account.
    busy: Mutex<u8>,
    free: Condvar,
}

impl Files {
    pub fn new(client: Client) -> Files {
        Files { client, busy: Mutex::new(0), free: Condvar::new() }
    }

    /// The API checks and signs, the bytes go straight to the storage with the headers it signed, the API looks at what
    /// arrived. The attachment's id, or the API's code.
    pub fn upload(&self, data: &[u8], sha: &str, note: &str, name: &str, mime: &str) -> Result<String, String> {
        if sha256_hex(data) != sha {
            return Err("changed".into());
        }
        let ask = json!({ "name": name, "size": data.len(), "mime": mime, "sha256": sha });
        let made = self.client.call("POST", &format!("v1/notes/{note}/attachments"), Some(&ask)).map_err(|e| e.code)?;
        let id = made["id"].as_str().ok_or("bad_answer")?.to_owned();
        // The same file is in this note already: nothing to send.
        if made["done"] == true {
            return Ok(id);
        }
        let (url, headers) = made["url"].as_str().zip(made["headers"].as_object()).ok_or("bad_answer")?;
        let mut put = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(20)).timeout(Duration::from_secs(300)).build().put(url);
        for (k, v) in headers.iter().filter(|(k, _)| !k.eq_ignore_ascii_case("content-length")) {
            put = put.set(k, v.as_str().ok_or("bad_answer")?);
        }
        match put.send_bytes(data) {
            Ok(_) => {}
            Err(ureq::Error::Status(status, _)) => return Err(format!("put_{status}")),
            Err(_) => return Err("offline".into()),
        }
        self.client.call("POST", &format!("v1/attachments/{id}/done"), Some(&json!({}))).map_err(|e| e.code)?;
        Ok(id)
    }

    /// The bytes with their SHA-256 and the server's name for the file, checked against what the API says it has.
    pub fn download(&self, att: &str) -> Result<(Vec<u8>, String, Option<String>), String> {
        let mut busy = self.busy.lock();
        while *busy >= 2 {
            self.free.wait(&mut busy);
        }
        *busy += 1;
        drop(busy);
        let got = self.fetch(att);
        *self.busy.lock() -= 1;
        self.free.notify_one();
        got
    }

    fn fetch(&self, att: &str) -> Result<(Vec<u8>, String, Option<String>), String> {
        let path = format!("v1/attachments/{att}/file");
        let mut tries = 0;
        let (data, headers) = loop {
            match self.client.file_data(&path, MAX_FILE) {
                Ok(got) => break got,
                // Another computer of the account has both places.
                Err(e) if e.code == "too_many_downloads" && tries < 40 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_secs(3));
                }
                Err(e) => return Err(e.code),
            }
        };
        let header = |k: &str| headers.get(k).map(String::as_str);
        let sha = header("x-attachment-sha256").filter(|s| s.len() == 64).ok_or("bad_answer")?.to_owned();
        let size: usize = header("x-attachment-size").and_then(|s| s.parse().ok()).ok_or("bad_answer")?;
        if data.len() != size || sha256_hex(&data) != sha {
            return Err("damaged".into());
        }
        if attachments::looks_like_program(&data) {
            return Err("blocked_type".into());
        }
        let name = header("x-attachment-name").map(|n| attachments::clean_name(&percent_decoded(n)));
        Ok((data, sha, name))
    }
}

fn percent_decoded(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s.as_bytes();
    while let [first, tail @ ..] = rest {
        let hex = tail.get(..2).filter(|_| *first == b'%').and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(*first));
        rest = if hex.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8_lossy(&out).into_owned()
}

struct Shared(Arc<Sharing>);
impl Global for Shared {}

/// Ties the notes to the server. After both are there.
pub fn init(cx: &mut App) {
    let (Some(library), Some(online)) = (notes::state::library(cx), Online::global(cx)) else { return };
    let client = online.read(cx).cloud.client().clone();
    let sharing = Sharing::new(library, Arc::new(Server(client)));
    notes::set_sharing(sharing.clone(), cx);
    cx.set_global(Shared(sharing.clone()));
    cx.subscribe(&online, move |online, event: &OnlineEvent, cx| match event {
        OnlineEvent::Live(v) => sharing.event(v),
        OnlineEvent::State if online.read(cx).state.registered != Some(true) => sharing.set_account(None),
        _ => {}
    })
    .detach();
}

/// The network is back, or the computer woke up: the notes' lines don't wait out their turn.
pub fn back(cx: &App) {
    if let Some(s) = cx.try_global::<Shared>() {
        s.0.net_back();
    }
}
