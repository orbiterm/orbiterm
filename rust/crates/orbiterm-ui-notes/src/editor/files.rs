//! Pictures and files in a note: adding them (the picker, a paste, a drop), their cards, and their way to and from a shared
//! note's storage.

use super::{geom, str_in, EditorEvent, NoteEditor, STEP};
use crate::{c, ca, em, glyph, state, transfer};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_notes::attachments::{self, MAX_FILE};
use orbiterm_notes::document::{Block, Focus};
use orbiterm_notes::store::Store;
use orbiterm_ui::hand::{self, Looks};
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// The longer side a picture is decoded to: a page is never wider on the screen.
const PICTURE_SIDE: u32 = 1400;
const PICTURE_MAX: u64 = 8 * 1024 * 1024;
/// A frame is about 5 MB decoded; past this many the ones out of view are let go of.
const PICTURES: usize = 30;

/// None while it is being read, or when it couldn't be.
pub(crate) type Picture = Option<Arc<RenderImage>>;

pub(crate) enum FileState {
    Up,
    Down,
    /// An `attachments` or API code.
    Failed(String),
}

/// A file to take into the note.
pub(crate) enum Given {
    Path(PathBuf),
    Bytes(String, Vec<u8>),
}

impl Given {
    pub fn paths(list: &[PathBuf]) -> Vec<Given> {
        list.iter().cloned().map(Given::Path).collect()
    }

    fn keep(self, store: &Store) -> Result<Map<String, Value>, String> {
        let (name, data) = match self {
            Given::Bytes(name, data) => (name, data),
            Given::Path(p) => {
                // Looked at before it is read: a huge file isn't pulled into memory to be refused.
                if std::fs::metadata(&p).map_err(|_| "read")?.len() > MAX_FILE as u64 {
                    return Err("too_big".into());
                }
                (p.file_name().unwrap_or_default().to_string_lossy().into_owned(), std::fs::read(&p).map_err(|_| "read")?)
            }
        };
        let r = attachments::add(&data, &name, None, store);
        match (str_in(&r, "error"), r.as_object()) {
            ("", Some(f)) => Ok(f.clone()),
            (code, _) => Err(code.to_owned()),
        }
    }
}

pub fn size_text(n: u64) -> String {
    let mb = n as f64 / 1_048_576.0;
    match n {
        0..1_048_576 => format!("{} KB", ((n as f64 / 1024.0).round() as u64).max(1)),
        1_048_576..10_485_760 => format!("{mb:.1} MB"),
        _ => format!("{mb:.0} MB"),
    }
}

pub fn kind_text(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((_, e)) if (1..=6).contains(&e.len()) && e.bytes().all(|c| c.is_ascii_alphanumeric()) => e.to_uppercase(),
        _ => t("notes.file.kind"),
    }
}

/// Why a file wasn't taken, sent or fetched, in words.
pub fn say_for(code: &str) -> String {
    const KNOWN: [&str; 12] = ["too_big", "blocked_type", "quota_full", "day_limit", "attachments_off", "offline", "not_found", "damaged", "empty", "download_limit", "sign_in", "too_many_downloads"];
    let code = KNOWN.iter().find(|k| **k == code).unwrap_or(&"other");
    t(&format!("notes.file.say.{code}"))
}

pub(crate) fn is_picture(b: &Block) -> bool {
    b.file().is_some_and(|f| matches!(str_in(f, "mime"), "image/png" | "image/jpeg" | "image/gif" | "image/webp") && f.get("size").and_then(Value::as_u64).unwrap_or(0) <= PICTURE_MAX)
}

fn flag(f: &Value, key: &str) -> bool {
    f.get(key).and_then(Value::as_bool).unwrap_or(false)
}

impl NoteEditor {
    /// The id of the shared note this is, "" when it is private.
    pub(crate) fn shared_id(&self) -> String {
        self.lib.shared_of(&self.id).map_or(String::new(), |s| str_in(&s, "id").to_owned())
    }

    /// The system's file picker ("/file"); what is chosen goes after the caret's block.
    pub fn pick_files(&mut self, cx: &mut Context<Self>) {
        let after = self.blocks[self.caret.b].id.clone();
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(t("attach.pick.add").into()), title: None, message: Some(t("attach.pick.message").into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let _ = this.update(cx, |this, cx| this.take_files(Given::paths(&paths), after, true, cx));
        })
        .detach();
    }

    /// Files on the clipboard: a picture (a screenshot) or copied files, when no page came with them (`html`: a copied table or
    /// web page brings a picture of itself). True when they were taken.
    pub(crate) fn paste_files(&mut self, item: &ClipboardItem, html: bool, cx: &mut Context<Self>) -> bool {
        let mut given = Vec::new();
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(img) => {
                    let ext = match img.format {
                        ImageFormat::Jpeg => "jpg",
                        ImageFormat::Gif => "gif",
                        ImageFormat::Webp => "webp",
                        _ => "png",
                    };
                    given.push(Given::Bytes(format!("{}.{ext}", t("notes.file.pasted")), img.bytes.clone()));
                }
                ClipboardEntry::ExternalPaths(paths) => given.extend(Given::paths(paths.paths())),
                ClipboardEntry::String(_) => {}
            }
        }
        // (Over a selection across blocks no file goes in: it stays as it is.)
        if given.is_empty() || html || self.across().is_some() {
            return false;
        }
        let after = self.blocks[self.bsel.map_or(self.caret.b, |(_, z)| z)].id.clone();
        self.take_files(given, after, false, cx);
        true
    }

    /// Reads and keeps the files (ten at most), then puts them after block `after`; the first refusal is told. `over`: an empty line
    /// there makes way ("/file" was typed in it).
    pub(crate) fn take_files(&mut self, given: Vec<Given>, after: String, over: bool, cx: &mut Context<Self>) {
        if self.locked() || given.is_empty() {
            return;
        }
        let store = self.lib.store.clone();
        cx.spawn(async move |this, cx| {
            let kept: Vec<_> = cx.background_spawn(async move { given.into_iter().take(10).map(|g| g.keep(&store)).collect() }).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(code) = kept.iter().find_map(|r| r.as_ref().err()) {
                    cx.emit(EditorEvent::Say(say_for(code)));
                }
                this.insert_files(after, kept.into_iter().flatten().collect(), over, cx);
            });
        })
        .detach();
    }

    fn insert_files(&mut self, after: String, files: Vec<Map<String, Value>>, over: bool, cx: &mut Context<Self>) {
        if files.is_empty() {
            return;
        }
        let me = state::me(cx);
        let specs: Vec<Block> = files
            .into_iter()
            .map(|mut f| {
                self.have.insert(f.get("sha").and_then(Value::as_str).unwrap_or("").to_owned(), true);
                f.insert("local".into(), true.into());
                if let Some(me) = &me {
                    f.insert("by".into(), me.clone().into());
                }
                let mut b = Block::new("file", "");
                b.extra = Some(Map::from_iter([("f".to_owned(), Value::Object(f))]));
                b
            })
            .collect();
        let mut added = Vec::new();
        self.structural(cx, |d| {
            if !d.has(&after) {
                return None;
            }
            d.stop_capturing();
            added = d.insert(Some(&after), &specs);
            let last = added.last()?;
            // Under a file the writing goes on.
            let list = d.list();
            let at = list.iter().position(|b| b.id == *last)?;
            let next = match list.get(at + 1).filter(|b| b.has_text()) {
                Some(b) => b.id.clone(),
                None => d.insert(Some(last), &[Block::new("p", "")]).pop()?,
            };
            if over && list.iter().any(|b| b.id == after && b.kind == "p" && b.text.is_empty()) {
                d.remove(std::slice::from_ref(&after));
            }
            Some(Focus { id: next, at: 0 })
        });
        self.show_caret = true;
        // Only what was added here goes up: a block that says "local" may be somebody else's words.
        let store = self.lib.store.clone();
        cx.spawn(async move |this, cx| {
            cx.background_spawn(async move { store.pending_adds(&added, &[]) }).await;
            let _ = this.update(cx, |this, cx| this.upload_pending(cx));
        })
        .detach();
    }

    // ---------- to and from the server ----------

    /// The next file of mine that has to go up: its block and what it says.
    fn next_upload(&self, adds: &[String]) -> Option<(String, Value)> {
        let waits = |b: &&Block| {
            b.file().is_some_and(|f| flag(f, "local") && str_in(f, "id").is_empty() && str_in(f, "fail").is_empty() && !self.file_state.contains_key(str_in(f, "sha"))) && adds.contains(&b.id)
        };
        self.blocks.iter().find(waits).map(|b| (b.id.clone(), b.file().cloned().unwrap_or_default()))
    }

    /// A shared note's files go up one at a time: the ones added on this computer that the server doesn't have yet.
    pub fn upload_pending(&mut self, cx: &mut Context<Self>) {
        let any = |b: &Block| b.file().is_some_and(|f| flag(f, "local") && str_in(f, "id").is_empty() && str_in(f, "fail").is_empty());
        if self.uploading || self.waiting || !self.blocks.iter().any(any) {
            return;
        }
        let shared = self.shared_id();
        let Some(server) = state::files(cx).filter(|_| !shared.is_empty()) else { return };
        self.uploading = true;
        self.file_state.retain(|_, s| !matches!(s, FileState::Failed(e) if e == "offline"));
        let store = self.lib.store.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let list = store.clone();
                let adds = cx.background_spawn(async move { list.pending_adds(&[], &[]) }).await;
                let next = this.update(cx, |ed, cx| {
                    let next = ed.next_upload(&adds)?;
                    ed.file_state.insert(str_in(&next.1, "sha").to_owned(), FileState::Up);
                    cx.notify();
                    Some(next)
                });
                let Ok(Some((block, f))) = next else { break };
                let (server, list, shared, what) = (server.clone(), store.clone(), shared.clone(), f.clone());
                let sent = cx
                    .background_spawn(async move {
                        let sha = str_in(&what, "sha");
                        let data = list.get_file(sha).ok_or("missing")?;
                        server.upload(&data, sha, &shared, &attachments::clean_name(str_in(&what, "name")), str_in(&what, "mime"))
                    })
                    .await;
                let offline = sent.as_ref().is_err_and(|e| e == "offline");
                if this.update(cx, |ed, cx| ed.uploaded(&block, f, sent, cx)).is_err() || offline {
                    break;
                }
            }
            let _ = this.update(cx, |ed, _| ed.uploading = false);
        })
        .detach();
    }

    fn uploaded(&mut self, block: &str, f: Value, sent: Result<String, String>, cx: &mut Context<Self>) {
        let sha = str_in(&f, "sha").to_owned();
        let there = self.index.contains_key(block);
        let mut patch = f.as_object().cloned().unwrap_or_default();
        match sent {
            Ok(att) => {
                self.file_state.remove(&sha);
                let (store, id) = (self.lib.store.clone(), block.to_owned());
                cx.background_spawn(async move { store.pending_adds(&[], &[id]) }).detach();
                if !there {
                    // The block went while the file was going up: its room is given back.
                    if !self.blocks.iter().any(|b| b.file().is_some_and(|f| str_in(f, "id") == att)) {
                        transfer::remove(&att, false, cx);
                    }
                    return cx.notify();
                }
                patch.remove("local");
                patch.remove("fail");
                patch.insert("id".into(), att.into());
                if let Some(me) = state::me(cx) {
                    patch.insert("by".into(), me.into());
                }
            }
            Err(code) => {
                self.file_state.insert(sha, FileState::Failed(code.clone()));
                // A refusal the friends should see is kept in the block; a missing connection isn't.
                if !there || !matches!(code.as_str(), "quota_full" | "day_limit" | "too_big" | "blocked_type") {
                    return cx.notify();
                }
                patch.insert("fail".into(), code.into());
            }
        }
        let patch = Map::from_iter([("f".to_owned(), Value::Object(patch))]);
        // Not a step of the user's: ⌘Z doesn't take it back.
        self.lib.with_doc(&self.id, |d| d.as_origin("local", "", |d| d.set_extra(block, &patch)));
        self.reload();
        self.files_changed(cx);
        cx.notify();
    }

    /// A file block gone from a shared note frees its room on the server, after a pause: ⌘Z brings it back within it. Whoever added
    /// it asks, or the note's owner.
    pub(crate) fn files_changed(&mut self, cx: &mut Context<Self>) {
        let on_server = |b: &Block| b.file().filter(|f| !str_in(f, "id").is_empty()).map(|f| (str_in(f, "id").to_owned(), str_in(f, "by").to_owned()));
        let now: std::collections::HashMap<String, String> = self.blocks.iter().filter_map(on_server).collect();
        if now.is_empty() && self.seen_files.is_empty() {
            return;
        }
        let was = std::mem::replace(&mut self.seen_files, now);
        let gone: Vec<_> = was.into_iter().filter(|(id, _)| !self.seen_files.contains_key(id)).collect();
        if gone.is_empty() || self.waiting {
            return;
        }
        let Some(shared) = self.lib.shared_of(&self.id) else { return };
        let me = state::me(cx).unwrap_or_default();
        for (att, _) in gone.into_iter().filter(|(_, by)| *by == me || flag(&shared, "mine")) {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(15)).await;
                let _ = this.update(cx, |ed, cx| {
                    if !ed.seen_files.contains_key(&att) {
                        transfer::remove(&att, false, cx);
                    }
                });
            })
            .detach();
        }
    }

    /// The line is live: what waited goes up, and the server's list of my files is held against the note.
    pub fn line_live(&mut self, cx: &mut Context<Self>) {
        self.files_changed(cx);
        self.upload_pending(cx);
        if !self.waiting {
            transfer::reconcile(&self.shared_id(), self.seen_files.keys().cloned().collect(), cx);
        }
    }

    /// The file is on this computer: already, or after it was fetched.
    fn fetch(&mut self, f: &Value, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let (sha, att) = (str_in(f, "sha").to_owned(), str_in(f, "id").to_lowercase());
        if self.lib.store.has_file(&sha) {
            self.have.insert(sha, true);
            return Task::ready(Ok(()));
        }
        let Some(server) = state::files(cx).filter(|_| transfer::uuid_like(&att)) else {
            return Task::ready(Err(if att.is_empty() { "not_found" } else { "offline" }.into()));
        };
        self.file_state.insert(sha.clone(), FileState::Down);
        let store = self.lib.store.clone();
        let exec = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let got = transfer::download(server, store, att, sha.clone(), exec).await;
            let _ = this.update(cx, |ed, cx| {
                match &got {
                    Ok(name) => {
                        ed.file_state.remove(&sha);
                        ed.have.insert(sha.clone(), true);
                        // A block's name can be written by any member; the server's is the one it was added with.
                        if let Some(n) = name {
                            ed.names_served.insert(sha, n.clone());
                        }
                    }
                    Err(code) => {
                        ed.file_state.insert(sha, FileState::Failed(code.clone()));
                    }
                }
                cx.notify();
            });
            got.map(|_| ())
        })
    }

    /// The picture of a file block once it is decoded; asked for here the first time.
    fn picture_of(&mut self, f: &Value, cx: &mut Context<Self>) -> Picture {
        let sha = str_in(f, "sha");
        if let Some(p) = self.pictures.get(sha) {
            return p.clone();
        }
        if self.file_state.contains_key(sha) || !self.have_file(sha) && str_in(f, "id").is_empty() {
            return None;
        }
        self.drop_pictures(cx);
        self.pictures.insert(sha.to_owned(), None);
        let (store, key) = (self.lib.store.clone(), sha.to_owned());
        let here = self.fetch(f, cx);
        cx.spawn(async move |this, cx| {
            let bytes_of = key.clone();
            let image = match here.await {
                Ok(()) => cx.background_spawn(async move { orbiterm_ui::pictures::decode(&store.get_file(&bytes_of)?, PICTURE_SIDE).ok() }).await,
                Err(_) => {
                    // Asked for again by Retry.
                    let _ = this.update(cx, |ed, _| ed.pictures.remove(&key));
                    return;
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.pictures.insert(key, image.map(Arc::new));
                cx.notify();
            });
        })
        .detach();
        None
    }

    /// Past the most kept, the pictures of blocks out of view go.
    fn drop_pictures(&mut self, cx: &mut Context<Self>) {
        if self.pictures.len() < PICTURES {
            return;
        }
        let seen: Vec<String> = self.vis.iter().filter_map(|(i, ..)| Some(str_in(self.blocks.get(*i)?.file()?, "sha").to_owned())).collect();
        let old: Vec<String> = self.pictures.keys().filter(|k| !seen.contains(k)).cloned().collect();
        for k in old {
            if let Some(Some(image)) = self.pictures.remove(&k) {
                cx.drop_image(image, None);
            }
        }
    }

    pub(super) fn have_file(&mut self, sha: &str) -> bool {
        if let Some(yes) = self.have.get(sha) {
            return *yes;
        }
        let yes = self.lib.store.has_file(sha);
        self.have.insert(sha.to_owned(), yes);
        yes
    }

    /// "Save to Downloads"; the folder opens with the file picked.
    fn save_file(&mut self, f: &Value, cx: &mut Context<Self>) {
        let (sha, name, store) = (str_in(f, "sha").to_owned(), str_in(f, "name").to_owned(), self.lib.store.clone());
        let here = self.fetch(f, cx);
        cx.spawn(async move |this, cx| {
            if here.await.is_err() {
                return;
            }
            let name = this.update(cx, |ed, _| ed.names_served.get(&sha).cloned()).ok().flatten().unwrap_or(name);
            let saved = cx.background_spawn(async move { transfer::save_to(&store, &dirs::download_dir()?, &sha, &name) }).await;
            let _ = this.update(cx, |_, cx| {
                let said = match &saved {
                    Some(p) => {
                        cx.reveal_path(p);
                        tp("notes.file.saved", &[("name", &p.file_name().unwrap_or_default().to_string_lossy())])
                    }
                    None => t("notes.file.saveFail"),
                };
                cx.emit(EditorEvent::Say(said));
            });
        })
        .detach();
    }

    // ---------- the card ----------

    /// What a file's card says after its size, and whether it is a warning.
    pub(crate) fn file_note(&mut self, f: &Value, shared: bool, me: &str) -> Option<(String, bool)> {
        let sha = str_in(f, "sha");
        let by = str_in(f, "by");
        Some(match self.file_state.get(sha) {
            Some(FileState::Up) => (t("notes.file.uploading"), false),
            Some(FileState::Down) => (t("notes.file.downloading"), false),
            Some(FileState::Failed(code)) => (say_for(code), true),
            None if !str_in(f, "fail").is_empty() => {
                let key = match str_in(f, "fail") {
                    "quota_full" => "quota",
                    "day_limit" => "day",
                    "too_big" => "big",
                    _ => "other",
                };
                (t(&format!("notes.file.fail.{key}")), true)
            }
            None if !flag(f, "local") => return None,
            None if shared => (t(if by.is_empty() || by == me { "notes.file.waiting" } else { "notes.file.notShared" }), false),
            None => (t(if self.have_file(sha) { "notes.file.here" } else { "notes.file.notHere" }), false),
        })
    }

    /// What can be done with the file `f` of block `id`.
    fn file_actions(&mut self, id: &str, f: &Value, name: &str, cx: &mut Context<Self>) -> Div {
        let (u, sha) = (self.unit, str_in(f, "sha").to_owned());
        let busy = matches!(self.file_state.get(&sha), Some(FileState::Up | FileState::Down));
        let retry = matches!(self.file_state.get(&sha), Some(FileState::Failed(e)) if e != "not_found");
        let can_save = !busy && (self.have_file(&sha) || !str_in(f, "id").is_empty());
        let button = |key: &str, label: String| {
            div()
                .id(SharedString::from(format!("{key}-{id}")))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(5.0 * u))
                .h(px(28.0 * u))
                .min_w(px(28.0 * u))
                .px(px(if key == "remove" { 6.0 } else { 10.0 } * u))
                .rounded(px(6.0 * u))
                .border_1()
                .border_color(crate::line())
                .text_size(px(11.7 * u))
                .text_color(c("txt"))
                .cursor_pointer()
                .role(Role::Button)
                .aria_label(label)
                .when(hand::own(), |d| d.border_color(transparent_black()).text_color(c("txt2")).as_key())
                .hover(|s| if hand::own() { s.as_key_over() } else { s.border_color(ca("accent", 0.6)).text_color(c("hi")) })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        div()
            .flex()
            .flex_none()
            .gap(px(6.0 * u))
            .when(retry, |d| {
                let (sha, f) = (sha.clone(), f.clone());
                d.child(button("retry", t("common.retry")).child(t("common.retry")).on_click(cx.listener(move |this, _, _, cx| {
                    this.file_state.remove(&sha);
                    this.upload_pending(cx);
                    if !str_in(&f, "id").is_empty() {
                        this.fetch(&f, cx).detach();
                    }
                    cx.notify();
                })))
            })
            .when(can_save, |d| {
                let f = f.clone();
                d.child(
                    button("save", tp("notes.file.saveAria", &[("name", name)]))
                        .tooltip(orbiterm_ui::tip(t("notes.file.saveTip")))
                        .child(glyph::sign(glyph::SAVE, 13.0))
                        .child(t("common.save"))
                        .on_click(cx.listener(move |this, _, _, cx| this.save_file(&f, cx))),
                )
            })
            .when(!self.locked(), |d| {
                let block = id.to_owned();
                d.child(
                    button("remove", tp("notes.file.removeAria", &[("name", name)]))
                        .opacity(0.0)
                        .group_hover(SharedString::from(format!("file-{id}")), |s| s.opacity(1.0))
                        .tooltip(orbiterm_ui::tip(t("notes.file.removeTip")))
                        .child(glyph::sign(glyph::TRASH, 13.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(i) = this.index.get(&block).copied() {
                                this.remove_block(i, cx);
                            }
                        })),
                )
            })
    }

    pub(crate) fn file_card(&mut self, i: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let b = &self.blocks[i];
        let (id, u, f) = (b.id.clone(), self.unit, b.file()?.clone());
        let g = geom(b, u, i == 0);
        // Streamer mode: no picture, no file name (a stand-in word), as the blur hid them.
        let hidden = state::streamer(cx);
        let picture = if is_picture(b) && !hidden { self.picture_of(&f, cx) } else { None };
        let me = state::me(cx).unwrap_or_default();
        let shared = !self.shared_id().is_empty();
        let note = self.file_note(&f, shared, &me);
        let name = if hidden { t("notes.file.kind") } else { str_in(&f, "name").to_owned() };
        let group = SharedString::from(format!("file-{id}"));
        let meta = div()
            .flex()
            .min_w_0()
            .text_size(px(11.05 * u))
            .line_height(relative(1.35))
            .text_color(c(hand::either("dim", "txt3")))
            .child(div().flex_none().child(format!("{} · {}", kind_text(&name), size_text(f.get("size").and_then(Value::as_u64).unwrap_or(0)))))
            .when_some(note, |d, (n, warn)| d.child(div().flex_none().mx(em(0.3)).child("·")).child(orbiterm_ui::one_line(n).when(warn, |d| d.text_color(c("red")))));
        let row = div()
            .flex()
            .items_center()
            .gap(px(10.0 * u))
            .min_w_0()
            .when(picture.is_none(), |d| d.child(div().flex().flex_none().items_center().justify_center().size(px(28.0 * u)).rounded(px(6.0 * u)).bg(hand::either(ca("accent", 0.16), transparent_black())).text_color(c(hand::either("accent", "sky"))).child(glyph::sign(glyph::PAPER, 16.0))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(orbiterm_ui::one_line(name.clone()).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.5)))
                    .child(meta.mt(px(u))),
            )
            .child(self.file_actions(&id, &f, &name, cx));
        let side = px(if picture.is_some() { 6.0 } else { 8.0 } * u);
        let card = div()
            .id(SharedString::from(format!("card-{id}")))
            .group(group)
            .role(Role::Group)
            .aria_label(tp("notes.file.aria", &[("name", &name)]))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(10.0 * u))
            .min_h(px(44.0 * u))
            .py(side)
            .px(px(if picture.is_some() { 6.0 } else { 10.0 } * u))
            .rounded(px(8.0 * u))
            .border_1()
            .border_color(hand::either(crate::line(), crate::hair()))
            .bg(hand::either(ca("accent", 0.05), transparent_black()))
            .hover(|s| s.border_color(hand::rim(0.45)))
            .when_some(picture, |d, image| {
                // As big as it is, at most the page's width and 320 px tall.
                let px_of = image.size(0);
                let (w, h) = (px_of.width.0 as f32, px_of.height.0 as f32);
                let room = (self.width - g.x - 14.0 * u).max(20.0);
                let k = (room / w).min(320.0 * u / h).min(u);
                d.child(img(ImageSource::Render(image)).w(px(w * k)).h(px(h * k)).rounded(px(6.0 * u)).role(Role::Image).aria_label(name))
            })
            .child(row);
        Some(div().w_full().py(px(4.0 * u)).pl(px(b_indent(&self.blocks[i]) * STEP * u)).font_family(self.family.clone()).text_size(px(super::FONT * u)).child(card).into_any_element())
    }
}

fn b_indent(b: &Block) -> f32 {
    b.indent as f32
}
