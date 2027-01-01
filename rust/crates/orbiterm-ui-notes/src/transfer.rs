//! Files on their way: up to a shared note's storage, down from it, and out to the Downloads folder (Attachments.swift).

use crate::state;
use gpui::*;
use orbiterm_notes::attachments::{self, MAX_FILE};
use orbiterm_notes::store::Store;
use orbiterm_notes::util::sha256_hex;
use orbiterm_ui::online;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

/// A shared note's files on the server. Called on a background thread and may wait (a full download line is waited out there);
/// an error is the API's code, or "offline", "put_<status>", "bad_answer".
pub trait Files: Send + Sync {
    /// Signed, sent and confirmed: the attachment's id. A file that is in the note already answers with its id.
    fn upload(&self, data: &[u8], sha: &str, note: &str, name: &str, mime: &str) -> Result<String, String>;
    /// The bytes, and the SHA-256 and the name the server has for them.
    fn download(&self, att: &str) -> Result<(Vec<u8>, String, Option<String>), String>;
}

type Slots = (async_channel::Sender<()>, async_channel::Receiver<()>);
/// The API lets an account stream two files at a time: a note full of pictures waits in line here.
static SLOTS: LazyLock<Slots> = LazyLock::new(|| {
    let (tx, rx) = async_channel::bounded(2);
    let _ = (tx.try_send(()), tx.try_send(()));
    (tx, rx)
});

struct Slot;
impl Slot {
    async fn take() -> Self {
        let _ = SLOTS.1.recv().await;
        Slot
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        let _ = SLOTS.0.try_send(());
    }
}

/// Fetches attachment `att` and keeps it on this computer. The server's name for it, or why not. What arrives must be the file the
/// note says (`sha`), and no program.
pub async fn download(server: Arc<dyn Files>, store: Arc<Store>, att: String, sha: String, exec: BackgroundExecutor) -> Result<Option<String>, String> {
    let _slot = Slot::take().await;
    exec.spawn(async move {
        let (data, served, name) = server.download(&att)?;
        if data.len() > MAX_FILE {
            return Err("bad_answer".to_owned());
        }
        if served != sha || sha256_hex(&data) != sha {
            return Err("damaged".to_owned());
        }
        if attachments::looks_like_program(&data) {
            return Err("blocked_type".to_owned());
        }
        if store.put_file(&data, &sha) { Ok(name.map(|n| attachments::clean_name(&n))) } else { Err("disk".to_owned()) }
    })
    .await
}

/// Every file the note holds on this computer goes up: it was just shared from here.
pub(crate) fn send_own(id: &str, cx: &mut App) {
    let Some(lib) = state::library(cx) else { return };
    let ids: Vec<String> = lib
        .blocks(id)
        .unwrap_or_default()
        .iter()
        .filter(|b| b.get("f").is_some_and(|f| f.get("local") == Some(&Value::Bool(true)) && f.get("id").is_none()))
        .filter_map(|b| Some(b.get("id")?.as_str()?.to_owned()))
        .collect();
    if !ids.is_empty() {
        cx.background_spawn(async move { lib.store.pending_adds(&ids, &[]) }).detach();
    }
}

/// Gives a file's room on the server back, or brings a removed file back.
pub fn remove(att: &str, restore: bool, cx: &App) {
    let att = att.to_lowercase();
    if !uuid_like(&att) {
        return;
    }
    online::ask(cx, move |c| if restore { c.call("POST", &format!("v1/attachments/{att}/restore"), Some(&json!({}))) } else { c.call("DELETE", &format!("v1/attachments/{att}"), None) }).detach();
}

pub(crate) fn uuid_like(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() })
}

/// The files of note `id` fetched to this computer, before it stops being shared or this account leaves it. An error when one that
/// is still on the server couldn't be ("download_limit" when today's allowance is used up, else "offline").
pub fn copy_here(id: &str, cx: &mut App) -> Task<Result<(), String>> {
    let Some(lib) = state::library(cx) else { return Task::ready(Ok(())) };
    let server = state::files(cx);
    let todo: Vec<(String, String)> = lib
        .blocks(id)
        .unwrap_or_default()
        .iter()
        .filter_map(|b| b.get("f").or_else(|| b.get("e")?.get("f")))
        .filter_map(|f| Some((f.get("id")?.as_str()?.to_owned(), f.get("sha")?.as_str()?.to_owned())))
        .filter(|(_, sha)| !lib.store.has_file(sha))
        .collect();
    let exec = cx.background_executor().clone();
    cx.background_spawn(async move {
        for (att, sha) in todo {
            let Some(server) = server.clone() else { return Err("offline".to_owned()) };
            match download(server, lib.store.clone(), att, sha, exec.clone()).await {
                Err(e) if e == "download_limit" => return Err(e),
                Err(e) if e != "not_found" => return Err("offline".to_owned()),
                _ => {}
            }
        }
        Ok(())
    })
}

/// `name`, or `name 2`, `name 3`… when there is one in `dir` already.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let (base, ext) = match name.rsplit_once('.') {
        Some((b, e)) if !b.is_empty() => (b, format!(".{e}")),
        _ => (name, String::new()),
    };
    let mut path = dir.join(name);
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = dir.join(format!("{base} {n}{ext}"));
    }
    path
}

/// Writes a kept file into `dir` under its name, never over another, with the system's download mark so it warns before it is
/// opened. A program's name gets ".txt".
pub fn save_to(store: &Store, dir: &Path, sha: &str, name: &str) -> Option<PathBuf> {
    let data = store.get_file(sha)?;
    let path = free_name(dir, &attachments::save_name(name));
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).ok()?;
    std::io::Write::write_all(&mut f, &data).ok()?;
    mark(&path);
    Some(path)
}

#[cfg(target_os = "macos")]
fn mark(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let secs = (orbiterm_base::now_ms() / 1000.0) as u64;
    let value = format!("0081;{secs:x};Orbiterm;");
    let Ok(file) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return };
    // SAFETY: both names end in a zero byte, and the value is read for its own length.
    unsafe { libc::setxattr(file.as_ptr(), c"com.apple.quarantine".as_ptr(), value.as_ptr().cast(), value.len(), 0, 0) };
}

#[cfg(windows)]
fn mark(path: &Path) {
    let mut zone = path.as_os_str().to_owned();
    zone.push(":Zone.Identifier");
    let _ = std::fs::write(zone, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

#[cfg(not(any(target_os = "macos", windows)))]
fn mark(_: &Path) {}

/// The files I have on the server in shared note `id` that no block names give their room back (one younger than ten minutes is left:
/// its block may be on its way), and a removed one whose block is back is brought back.
pub fn reconcile(shared: &str, named: Vec<String>, cx: &mut App) {
    if !uuid_like(shared) {
        return;
    }
    let path = format!("v1/notes/{shared}/attachments");
    let got = online::ask(cx, move |c| c.call("GET", &path, None));
    cx.spawn(async move |cx| {
        let Ok(v) = got.await else { return };
        cx.update(|cx| {
            for x in v.get("files").and_then(Value::as_array).into_iter().flatten() {
                let Some(att) = x.get("id").and_then(Value::as_str) else { continue };
                let here = named.iter().any(|n| n == att);
                if x.get("status").and_then(Value::as_str) == Some("deleted") {
                    if here {
                        remove(att, true, cx);
                    }
                } else if !here && x.get("age").and_then(Value::as_f64).unwrap_or(0.0) > 600.0 {
                    remove(att, false, cx);
                }
            }
        });
    })
    .detach();
}
