//! Pictures and files in a note: the picker, a paste or a drop of files, the picture on the page, and Save to Downloads.

use super::{NoteEditor, Pos};
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_notes::attachments;
use orbiterm_notes::document::Block;
use orbiterm_notes::util::len16;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// What a picture block draws, at most this many pixels on its longer side.
const PICTURE_SIDE: u32 = 900;

pub fn size_text(n: u64) -> String {
    if n < 1_048_576 {
        format!("{} KB", ((n as f64 / 1024.0).round() as u64).max(1))
    } else if n < 10_485_760 {
        format!("{:.1} MB", n as f64 / 1_048_576.0)
    } else {
        format!("{:.0} MB", n as f64 / 1_048_576.0)
    }
}

pub fn kind_text(name: &str) -> String {
    let e = attachments::ext(name);
    if e.is_empty() || e.len() > 6 { t("notes.file.kind") } else { e.to_uppercase() }
}

/// What a refused file says (the codes `attachments::add` answers with).
pub fn say_for(code: &str) -> String {
    let key = match code {
        "too_big" => "notes.file.say.too_big",
        "empty" => "notes.file.say.empty",
        "blocked_type" => "notes.file.say.blocked_type",
        _ => "notes.file.say.other",
    };
    t(key)
}

impl NoteEditor {
    /// The system's file picker; what is chosen goes into the note after the caret's block.
    pub fn pick_files(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let read = cx.background_spawn(async move { paths.into_iter().filter_map(|p| Some((p.file_name()?.to_string_lossy().into_owned(), std::fs::read(&p).ok()?))).collect::<Vec<_>>() }).await;
            let _ = this.update(cx, |this, cx| this.add_files(read, cx));
        })
        .detach();
    }

    /// Files on the clipboard: pictures (a screenshot) or copied files. True when they were taken.
    pub(crate) fn paste_files(&mut self, item: &ClipboardItem, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut taken: Vec<(String, Vec<u8>)> = Vec::new();
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(img) => {
                    let ext = match img.format {
                        ImageFormat::Png => "png",
                        ImageFormat::Jpeg => "jpg",
                        ImageFormat::Gif => "gif",
                        ImageFormat::Webp => "webp",
                        _ => "png",
                    };
                    taken.push((format!("{}.{ext}", t("notes.file.pasted")), img.bytes.clone()));
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    for p in paths.paths() {
                        if let (Some(name), Ok(bytes)) = (p.file_name(), std::fs::read(p)) {
                            taken.push((name.to_string_lossy().into_owned(), bytes));
                        }
                    }
                }
                _ => {}
            }
        }
        if taken.is_empty() {
            return false;
        }
        // Text that comes with a picture (a copied web page) is the text's to paste: only a lone picture or file is ours.
        if item.text().is_some_and(|s| !s.trim().is_empty()) && taken.iter().all(|(_, b)| attachments::picture_type(b).is_some()) && item.entries().iter().any(|e| matches!(e, ClipboardEntry::String(_))) {
            return false;
        }
        self.add_files(taken, cx);
        true
    }

    pub fn add_files(&mut self, files: Vec<(String, Vec<u8>)>, cx: &mut Context<Self>) {
        if self.read_only || self.waiting {
            return;
        }
        let store = self.lib.store.clone();
        let mut specs = Vec::new();
        for (name, data) in files {
            let r = attachments::add(&data, &name, None, &store);
            if let Some(code) = r.get("error").and_then(Value::as_str) {
                cx.emit(super::EditorEvent::Say(say_for(code)));
                continue;
            }
            let mut f = r.as_object().cloned().unwrap_or_default();
            f.insert("local".into(), true.into());
            let mut extra = Map::new();
            extra.insert("f".into(), Value::Object(f));
            let mut b = Block::new("file", "");
            b.extra = Some(extra);
            specs.push(b);
        }
        if specs.is_empty() {
            return;
        }
        let at = self.caret.b;
        let empty_here = self.blocks[at].kind == "p" && self.blocks[at].text.is_empty();
        let (here, last_file) = (self.blocks[at].id.clone(), specs.len());
        let made = self.edit(|d| {
            d.stop_capturing();
            let ids = d.insert(Some(&here), &specs);
            // Under a picture the writing goes on.
            let after = ids.last().cloned();
            let tail = after.as_ref().and_then(|a| d.insert(Some(a), &[Block::new("p", "")]).pop());
            if empty_here {
                d.remove(std::slice::from_ref(&here));
            }
            tail
        });
        let _ = last_file;
        self.reload();
        if let Some(Some(id)) = made
            && let Some(i) = self.index.get(&id).copied() {
                self.caret = Pos { b: i, at: 0 };
                self.anchor = None;
            }
        self.after_edit(cx);
    }

    /// The picture of a file block, once it is decoded (a task decodes it off the page).
    pub(crate) fn picture_of(&mut self, sha: &str, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        if let Some(p) = self.pictures.get(sha) {
            return p.clone();
        }
        self.pictures.insert(sha.to_owned(), None);
        let (store, key) = (self.lib.store.clone(), sha.to_owned());
        cx.spawn(async move |this, cx| {
            let image = cx
                .background_spawn({
                    let key = key.clone();
                    async move { store.get_file(&key).and_then(|bytes| orbiterm_ui::pictures::decode(&bytes, PICTURE_SIDE).ok()) }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(image) = image {
                    this.pictures.insert(key, Some(Arc::new(image)));
                    cx.notify();
                }
            });
        })
        .detach();
        None
    }

    /// "Save to Downloads": the file, under a name that can't be run by opening it.
    pub fn save_file(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(f) = self.blocks.get(i).and_then(|b| b.file()).cloned() else { return };
        let (Some(sha), name) = (f.get("sha").and_then(Value::as_str).map(str::to_owned), f.get("name").and_then(Value::as_str).unwrap_or("file").to_owned()) else { return };
        let store = self.lib.store.clone();
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_spawn(async move {
                    let bytes = store.get_file(&sha)?;
                    let dir: PathBuf = dirs::download_dir()?;
                    let mut name = attachments::save_name(&name);
                    let mut path = dir.join(&name);
                    let mut n = 1;
                    while path.exists() {
                        let (stem, ext) = match name.rsplit_once('.') {
                            Some((s, e)) => (s.to_owned(), format!(".{e}")),
                            None => (name.clone(), String::new()),
                        };
                        path = dir.join(format!("{stem} ({n}){ext}"));
                        n += 1;
                    }
                    std::fs::write(&path, bytes).ok()?;
                    path.file_name().map(|n| n.to_string_lossy().into_owned())
                })
                .await;
            let _ = this.update(cx, |_, cx| {
                cx.emit(super::EditorEvent::Say(match saved {
                    Some(n) => tp("notes.file.saved", &[("name", &n)]),
                    None => t("notes.file.saveFail"),
                }))
            });
        })
        .detach();
    }

    pub(crate) fn file_note(&self, f: &Value) -> Option<String> {
        let local = f.get("local").and_then(Value::as_bool).unwrap_or(false);
        let sha = f.get("sha").and_then(Value::as_str).unwrap_or("");
        if let Some(code) = f.get("fail").and_then(Value::as_str) {
            return Some(
                match code {
                    "quota_full" => t("notes.file.fail.quota"),
                    "day_limit" => t("notes.file.fail.day"),
                    "too_big" => t("notes.file.fail.big"),
                    _ => t("notes.file.fail.other"),
                },
            );
        }
        if local && self.lib.shared_of(&self.id).is_some() {
            return Some(t("notes.file.notShared"));
        }
        if local {
            return Some(t(if self.lib.store.has_file(sha) { "notes.file.here" } else { "notes.file.notHere" }));
        }
        None
    }
}

#[allow(dead_code)]
fn unused(b: &Block) -> usize {
    json!(b.id.len()).as_u64().unwrap_or(0) as usize + len16(&b.text)
}
