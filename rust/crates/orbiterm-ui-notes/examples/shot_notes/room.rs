//! A made-up server for shared notes, in this program: the calls of the notes, their live lines, their files. The ones the
//! screens make themselves come over 127.0.0.1.

use anyhow::{Result, anyhow};
use orbiterm_notes::document::{NoteDoc, origin};
use orbiterm_notes::line::{LineEvents, NotesServer, Socket, SocketEvent, Ticket};
use orbiterm_ui_notes::transfer::Files;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

const PEOPLE: [(&str, &str, i64, &str); 6] = [("me", "owen", 8049, "#ffb35c"), ("ada", "ada", 17, "#6fdc8c"), ("lin", "lin", 204, "#5ab0ff"), ("kerem", "kerem", 427, "#e57bff"), ("emir", "emir", 1, "#ffd75f"), ("luna", "luna", 3012, "#ff7b8a")];

struct Shared {
    title: String,
    owner: String,
    members: Vec<Value>,
    doc: NoteDoc,
    lines: Vec<(u64, String, Arc<LineEvents>)>,
    /// The cursor each line said last.
    places: HashMap<u64, Vec<u8>>,
}

#[derive(Default)]
struct World {
    notes: HashMap<String, Shared>,
    files: HashMap<String, (Vec<u8>, String, String)>,
    serial: u64,
    pub asked: Vec<String>,
    cut: bool,
}

#[derive(Default)]
pub struct Room(Mutex<World>);

/// The room as one account has it.
pub struct Seat(pub Arc<Room>, pub &'static str);

fn person(id: &str) -> Value {
    let p = PEOPLE.iter().find(|p| p.0 == id).expect("a person");
    json!({ "id": p.0, "name": p.1, "tag": p.2, "color": p.3 })
}

fn put(out: &mut Vec<u8>, mut n: u64) {
    while n > 127 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

fn take(b: &mut &[u8]) -> u64 {
    let (mut n, mut shift) = (0, 0);
    while let Some((x, rest)) = b.split_first() {
        *b = rest;
        n |= u64::from(x & 127) << shift;
        shift += 7;
        if x & 128 == 0 {
            break;
        }
    }
    n
}

fn bytes<'a>(b: &mut &'a [u8]) -> &'a [u8] {
    let n = take(b) as usize;
    let (a, rest) = b.split_at(n);
    *b = rest;
    a
}

fn framed(kind: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = kind.to_vec();
    put(&mut out, body.len() as u64);
    out.extend(body);
    out
}

/// Cursors with who they are of, which only the server knows.
fn signed(mut b: &[u8], who: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let n = take(&mut b);
    put(&mut out, n);
    for _ in 0..n {
        put(&mut out, take(&mut b));
        put(&mut out, take(&mut b));
        let mut state: Value = serde_json::from_slice(bytes(&mut b)).unwrap_or(Value::Null);
        if state.is_object() {
            state["u"] = person(who);
        }
        let state = state.to_string();
        put(&mut out, state.len() as u64);
        out.extend(state.as_bytes());
    }
    out
}

impl Shared {
    fn view(&self, sid: &str, who: &str) -> Value {
        let pending = self.members.iter().any(|m| m["id"] == who && m["invited"] == true);
        json!({ "id": sid, "title": self.title, "owner": person(&self.owner), "members": self.members, "ai": false, "pending": pending, "invitedBy": person(&self.owner), "at": orbiterm_base::now_ms() - 120_000.0 })
    }

    fn tell_members(&self) {
        let text = json!({ "t": "members", "members": self.members }).to_string();
        for (.., l) in &self.lines {
            l.send(SocketEvent::Text(text.clone()));
        }
    }
}

impl Room {
    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().asked)
    }

    /// The network of everybody goes, or comes back.
    pub fn cut(&self, cut: bool) {
        let mut w = self.0.lock();
        w.cut = cut;
        w.notes.values_mut().for_each(|n| n.places.clear());
        for (.., l) in w.notes.values_mut().filter(|_| cut).flat_map(|n| std::mem::take(&mut n.lines)) {
            l.send(SocketEvent::Closed(0));
        }
    }

    /// A note `owner` shares with `with`.
    pub fn invite(&self, sid: &str, owner: &str, title: &str, text: &str, with: &[&str]) {
        let mut members = vec![person(owner)];
        members[0]["owner"] = true.into();
        members.extend(with.iter().map(|w| {
            let mut p = person(w);
            p["invited"] = true.into();
            p
        }));
        let doc = NoteDoc::new(orbiterm_notes::markdown::from_text(text));
        self.0.lock().notes.insert(sid.into(), Shared { title: title.into(), owner: owner.into(), members, doc, lines: vec![], places: HashMap::new() });
    }

    /// A file `who` put in the note, that is on the server only.
    pub fn attach(self: &Arc<Self>, sid: &str, who: &'static str, name: &str, mime: &str, data: &[u8]) {
        let sha = orbiterm_notes::attachments::hex(data);
        let id = Seat(self.clone(), who).upload(data, &sha, sid, name, mime).expect("an id");
        let mut b = orbiterm_notes::document::Block::new("file", "");
        b.extra = Some(json!({ "f": { "name": name, "size": data.len(), "mime": mime, "sha": sha, "id": id, "by": who } }).as_object().cloned().unwrap_or_default());
        let mut w = self.0.lock();
        let n = w.notes.get_mut(sid).expect("the note");
        let last = n.doc.list().pop().map(|b| b.id);
        n.doc.insert(last.as_deref(), &[b]);
    }

    pub fn answer(&self, who: &str, method: &str, path: &str, body: Option<Value>) -> Value {
        let mut w = self.0.lock();
        w.asked.push(format!("{who}: {method} {path}"));
        let body = body.unwrap_or(Value::Null);
        let parts: Vec<&str> = path.split('/').skip(1).collect();
        let nobody = json!({ "error": "not_found" });
        match (method, parts.as_slice()) {
            ("GET", ["social"]) => {
                let friend = |p: &(&str, &str, i64, &str)| json!({ "id": p.0, "name": p.1, "tag": p.2, "presence": if p.2 % 2 == 1 { "online" } else { "offline" }, "caps": ["notes"], "xp": { "level": 12 } });
                json!({ "me": person(who), "friends": PEOPLE.iter().filter(|p| p.0 != who).map(friend).collect::<Vec<_>>(), "incoming": [], "outgoing": [] })
            }
            ("GET", ["account"]) => json!({ "id": who, "signedIn": true }),
            ("GET", ["notes"]) => json!({ "notes": w.notes.iter().filter(|(_, n)| n.members.iter().any(|m| m["id"] == who)).map(|(id, n)| n.view(id, who)).collect::<Vec<_>>() }),
            ("POST", ["notes"]) => {
                use base64::Engine as _;
                let state = base64::engine::general_purpose::STANDARD.decode(body["state"].as_str().unwrap_or("")).unwrap_or_default();
                let mut doc = NoteDoc::new(vec![]);
                doc.apply_state(&state, origin::REMOTE).expect("a document");
                w.serial += 1;
                let sid = format!("00000000-0000-4000-8000-{:012}", w.serial);
                let mut members = vec![person(who)];
                members[0]["owner"] = true.into();
                for m in body["members"].as_array().into_iter().flatten() {
                    let mut p = person(m.as_str().unwrap_or(""));
                    p["invited"] = true.into();
                    members.push(p);
                }
                let n = Shared { title: body["title"].as_str().unwrap_or("").into(), owner: who.into(), members, doc, lines: vec![], places: HashMap::new() };
                let view = n.view(&sid, who);
                w.notes.insert(sid, n);
                json!({ "note": view })
            }
            ("POST", ["notes", sid, "members"]) => {
                let Some(n) = w.notes.get_mut(*sid) else { return nobody };
                let mut p = person(body["id"].as_str().unwrap_or(""));
                p["invited"] = true.into();
                n.members.push(p);
                n.tell_members();
                json!({ "ok": true })
            }
            ("POST", ["notes", sid, "accept"]) => {
                let Some(n) = w.notes.get_mut(*sid) else { return nobody };
                for m in n.members.iter_mut().filter(|m| m["id"] == who) {
                    m["invited"] = false.into();
                }
                n.tell_members();
                json!({ "note": n.view(sid, who) })
            }
            ("DELETE", ["notes", sid]) => match w.notes.remove(*sid) {
                Some(n) => {
                    for (.., l) in n.lines {
                        l.send(SocketEvent::Closed(4004));
                    }
                    json!({ "ok": true })
                }
                None => nobody,
            },
            ("DELETE", ["notes", sid, "members", gone]) => {
                let Some(n) = w.notes.get_mut(*sid) else { return nobody };
                n.members.retain(|m| m["id"] != *gone);
                let (out, stay) = std::mem::take(&mut n.lines).into_iter().partition(|(_, who, _)| who == gone);
                n.lines = stay;
                let out: Vec<(u64, String, Arc<LineEvents>)> = out;
                for (.., l) in out {
                    l.send(SocketEvent::Closed(4003));
                }
                n.tell_members();
                json!({ "ok": true })
            }
            _ => json!({}),
        }
    }

    /// The calls of the screens, as `me`. The address.
    pub fn listen(self: &Arc<Self>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}/", listener.local_addr().expect("a port"));
        let room = self.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let room = room.clone();
                std::thread::spawn(move || room.serve(stream));
            }
        });
        address
    }

    fn serve(&self, mut stream: TcpStream) -> Option<()> {
        let mut read = BufReader::new(stream.try_clone().ok()?);
        let mut line = String::new();
        read.read_line(&mut line).ok()?;
        let mut words = line.split_whitespace();
        let (method, path) = (words.next()?.to_owned(), words.next()?.to_owned());
        let mut length = 0;
        loop {
            let mut head = String::new();
            read.read_line(&mut head).ok()?;
            if head.trim().is_empty() {
                break;
            }
            if let Some(n) = head.to_ascii_lowercase().strip_prefix("content-length:") {
                length = n.trim().parse().ok()?;
            }
        }
        let mut body = vec![0; length];
        read.read_exact(&mut body).ok()?;
        let out = self.answer("me", &method, path.trim_start_matches('/'), serde_json::from_slice(&body).ok());
        let status = if out.get("error").is_some() { 404 } else { 200 };
        let out = out.to_string();
        write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len()).ok()
    }

    fn heard(&self, sid: &str, serial: u64, who: &str, data: &[u8]) {
        let mut w = self.0.lock();
        let Some(n) = w.notes.get_mut(sid) else { return };
        let mut b = data;
        let kind = take(&mut b);
        let all = |n: &Shared, m: Vec<u8>| {
            for (_, _, l) in n.lines.iter().filter(|l| l.0 != serial) {
                l.send(SocketEvent::Binary(m.clone()));
            }
        };
        if kind == 1 {
            let state = signed(bytes(&mut b), who);
            let m = framed(&[1], &state);
            n.places.insert(serial, m.clone());
            return all(n, m);
        }
        let step = take(&mut b);
        let body = bytes(&mut b);
        if step == 0 {
            let Some(l) = n.lines.iter().find(|l| l.0 == serial) else { return };
            let (diff, sv) = (n.doc.encode_diff(body).expect("what it lacks"), n.doc.state_vector());
            l.2.send(SocketEvent::Binary(framed(&[0, 1], &diff)));
            l.2.send(SocketEvent::Binary(framed(&[0, 0], &sv)));
        } else {
            n.doc.apply_state(body, origin::REMOTE).expect("an update");
            all(n, framed(&[0, 2], body));
        }
    }
}

struct Plug {
    room: Arc<Room>,
    sid: String,
    who: String,
    serial: u64,
}

impl Socket for Plug {
    fn send(&self, b: Vec<u8>) {
        self.room.heard(&self.sid, self.serial, &self.who, &b);
    }

    fn close(&self) {
        if let Some(n) = self.room.0.lock().notes.get_mut(&self.sid) {
            n.lines.retain(|l| l.0 != self.serial);
            n.places.remove(&self.serial);
        }
    }
}

impl NotesServer for Seat {
    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        Ok(self.0.answer(self.1, method, path, body))
    }

    fn ticket(&self, sid: &str) -> Ticket {
        let w = self.0.0.lock();
        if w.cut {
            return Ticket::Error;
        }
        let inside = w.notes.get(sid).is_some_and(|n| n.members.iter().any(|m| m["id"] == self.1 && m["invited"] != true));
        if inside { Ticket::Url(sid.to_owned()) } else { Ticket::Gone }
    }

    fn connect(&self, sid: &str, events: LineEvents) -> Result<Box<dyn Socket>> {
        let mut w = self.0.0.lock();
        w.serial += 1;
        let serial = w.serial;
        let n = w.notes.get_mut(sid).ok_or_else(|| anyhow!("no such note"))?;
        let events = Arc::new(events);
        events.send(SocketEvent::Open);
        events.send(SocketEvent::Text(json!({ "t": "hello", "me": person(self.1), "owner": n.owner == self.1, "members": n.members, "ai": false }).to_string()));
        for m in n.places.values() {
            events.send(SocketEvent::Binary(m.clone()));
        }
        n.lines.push((serial, self.1.to_owned(), events));
        Ok(Box::new(Plug { room: self.0.clone(), sid: sid.to_owned(), who: self.1.to_owned(), serial }))
    }
}

impl Files for Seat {
    fn upload(&self, data: &[u8], sha: &str, _: &str, name: &str, _: &str) -> Result<String, String> {
        let mut w = self.0.0.lock();
        w.serial += 1;
        let id = format!("00000000-0000-4000-9000-{:012}", w.serial);
        w.files.insert(id.clone(), (data.to_vec(), sha.into(), name.into()));
        w.asked.push(format!("{}: file up {name}", self.1));
        Ok(id)
    }

    fn download(&self, att: &str) -> Result<(Vec<u8>, String, Option<String>), String> {
        let mut w = self.0.0.lock();
        let (data, sha, name) = w.files.get(att).cloned().ok_or("not_found")?;
        w.asked.push(format!("{}: file down {name}", self.1));
        Ok((data, sha, Some(name)))
    }
}
