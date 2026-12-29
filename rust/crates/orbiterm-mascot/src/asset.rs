//! Viktoria's download: her model, clips and motions are one pak the app fetches the first time the user asks for her. The
//! rules are the Swift app's (`MascotAsset.swift`): the address comes from the API, size and SHA-256 are checked before the file
//! is put in place, and a file from an earlier run is checked again once before she may come up.

use gpui::*;
use orbiterm_base::{paths, prefs};
use orbiterm_ui::online::Online;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

const SHA_KEY: &str = "viktoriaPakSHA";
const SIZE_KEY: &str = "viktoriaPakSize";
/// A check that finds the file busy (locked, unreadable for a moment) is tried again this often, this many times in all.
const VERIFY_TRIES: u32 = 6;
const VERIFY_WAIT: Duration = Duration::from_secs(5);
/// Progress reaches the screens at most this often.
const REPORT_EVERY: Duration = Duration::from_millis(250);

/// What the settings screen shows of the download.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Missing,
    Downloading { got: u64, total: u64 },
    /// A short reason: "no answer", "disk", "checksum", "unreadable", "http 404", "network".
    Failed(String),
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Check {
    Ok,
    /// Gone, the wrong size or the wrong hash.
    Bad,
    /// A read error that says nothing about the file.
    Busy,
}

/// Told at every change of the state.
type Listener = Rc<dyn Fn(&mut App)>;

pub struct Asset {
    state: State,
    /// Which run is the live one: a run that was cancelled and wakes late must not touch the next one's state or files.
    run: u64,
    verifying: bool,
    retry: Option<Task<()>>,
    work: Option<Task<()>>,
    /// Goes with a download that was given up: its thread can't be stopped, so it takes its own file away when it is done.
    wanted: Option<Arc<()>>,
    on_change: Vec<Listener>,
}

struct Global_(Entity<Asset>);
impl Global for Global_ {}

pub fn folder() -> PathBuf {
    // Her 34 MB stay out of the roaming profile, which a company's network copies at every sign-in.
    #[cfg(windows)]
    if std::env::var_os("ORBITERM_DATA_DIR").is_none()
        && let Some(name) = paths::data().file_name()
    {
        return local().join(name).join("viktoria");
    }
    paths::data().join("viktoria")
}

#[cfg(windows)]
fn local() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| paths::home().join("AppData").join("Local"))
}

pub fn pak() -> PathBuf {
    folder().join("viktoria.pak")
}

/// Where the app this one replaces has its pak: only ever read.
fn installed_pak() -> Option<PathBuf> {
    let data = paths::legacy_data()?;
    // The Electron app's folder has the name of its data folder and the start of its path's hash (mascotasset.js).
    #[cfg(windows)]
    let data = {
        let hash: String = Sha256::digest(data.to_string_lossy().to_lowercase()).iter().take(4).map(|b| format!("{b:02x}")).collect();
        local().join(format!("{} {hash}", data.file_name()?.to_string_lossy()))
    };
    Some(data.join("viktoria").join("viktoria.pak"))
}

fn global(cx: &App) -> Option<Entity<Asset>> {
    Some(cx.try_global::<Global_>()?.0.clone())
}

pub fn state(cx: &App) -> Option<State> {
    Some(global(cx)?.read(cx).state.clone())
}

pub fn is_ready(cx: &App) -> bool {
    state(cx) == Some(State::Ready)
}

/// The state as the pages take it: `{state, got, total, reason}`.
pub fn json(cx: &App) -> Value {
    match state(cx).unwrap_or(State::Missing) {
        State::Missing => json!({ "state": "none" }),
        State::Downloading { got, total } => json!({ "state": "downloading", "got": got, "total": total }),
        State::Failed(reason) => json!({ "state": "failed", "reason": reason }),
        State::Ready => json!({ "state": "ready" }),
    }
}

/// Starts once: stray halves of a download go, and a pak from an earlier run is checked.
pub fn init(cx: &mut App) {
    if global(cx).is_some() {
        return;
    }
    if let Ok(entries) = std::fs::read_dir(folder()) {
        for e in entries.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".part")) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let asset = cx.new(|_| Asset { state: State::Missing, run: 0, verifying: false, retry: None, work: None, wanted: None, on_change: Vec::new() });
    cx.set_global(Global_(asset.clone()));
    let size = prefs::number(SIZE_KEY).filter(|n| *n > 0.0).map(|n| n as u64);
    let sha = prefs::string(SHA_KEY);
    if let (Some(size), Some(sha)) = (size, sha) {
        asset.update(cx, |a, cx| if pak().is_file() { a.check_pak(size, sha, 1, cx) } else { a.bring_over(size, sha, cx) });
    }
}

/// Tells `f` at every change of the state (progress included); the app redraws what shows it.
pub fn on_change(f: impl Fn(&mut App) + 'static, cx: &mut App) {
    if let Some(a) = global(cx) {
        a.update(cx, |a, _| a.on_change.push(Rc::new(f)));
    }
}

pub fn get(cx: &mut App) {
    if let Some(a) = global(cx) {
        a.update(cx, |a, cx| a.get(cx));
    }
}

pub fn cancel(cx: &mut App) {
    if let Some(a) = global(cx) {
        a.update(cx, |a, cx| a.cancel(cx));
    }
}

/// Switches her off and deletes the file.
pub fn remove(cx: &mut App) {
    if let Some(a) = global(cx) {
        a.update(cx, |a, cx| a.remove(cx));
    }
}

/// The page couldn't use the pak: it goes only if the file no longer matches (when it does, the page failed for another reason,
/// no GPU for one, and downloading again would change nothing).
pub fn load_failed(cx: &mut App) {
    if let Some(a) = global(cx) {
        a.update(cx, |a, cx| a.load_failed(cx));
    }
}

impl Asset {
    fn set(&mut self, new: State, cx: &mut Context<Self>) {
        if self.state == new {
            return;
        }
        self.state = new;
        cx.notify();
        self.tell(cx);
    }

    /// The listeners run outside this entity's update, so one may ask for the state.
    fn tell(&self, cx: &mut Context<Self>) {
        let calls = self.on_change.clone();
        cx.defer(move |cx| calls.iter().for_each(|f| f(cx)));
    }

    fn check_pak(&mut self, size: u64, sha: String, tries: u32, cx: &mut Context<Self>) {
        self.verifying = true;
        let file = pak();
        self.work = Some(cx.spawn(async move |this, cx| {
            let sha_now = sha.clone();
            let found = cx.background_spawn(async move { check(&file, size, &sha_now) }).await;
            let _ = this.update(cx, |a, cx| {
                if !a.verifying {
                    return;
                }
                match found {
                    Check::Busy if tries >= VERIFY_TRIES => a.verifying = false,
                    Check::Busy => {
                        a.retry = Some(cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(VERIFY_WAIT).await;
                            let _ = this.update(cx, |a, cx| {
                                if a.verifying {
                                    a.retry = None;
                                    a.check_pak(size, sha, tries + 1, cx);
                                }
                            });
                        }));
                    }
                    Check::Ok => {
                        a.verifying = false;
                        a.set(State::Ready, cx);
                    }
                    Check::Bad => {
                        a.verifying = false;
                        discard();
                        a.set(State::Failed("checksum".into()), cx);
                    }
                }
            });
        }));
    }

    /// The settings came over from the app this one replaces, her file didn't: it is copied, and she is there as she was.
    fn bring_over(&mut self, size: u64, sha: String, cx: &mut Context<Self>) {
        self.verifying = true;
        self.work = Some(cx.spawn(async move |this, cx| {
            let part = folder().join(format!("viktoria-{}-0.part", std::process::id()));
            let copy = move || std::fs::create_dir_all(folder()).is_ok() && copy_installed(&part, size, &sha) && std::fs::rename(&part, pak()).is_ok();
            let there = cx.background_spawn(async move { copy() }).await;
            let _ = this.update(cx, |a, cx| {
                if std::mem::take(&mut a.verifying) && there {
                    a.set(State::Ready, cx);
                }
            });
        }));
    }

    fn load_failed(&mut self, cx: &mut Context<Self>) {
        if self.state != State::Ready || self.verifying {
            return;
        }
        let size = prefs::number(SIZE_KEY).map(|n| n as u64);
        let sha = prefs::string(SHA_KEY);
        self.verifying = true;
        let file = pak();
        self.work = Some(cx.spawn(async move |this, cx| {
            let ok = match (size, sha) {
                (Some(size), Some(sha)) => cx.background_spawn(async move { check(&file, size, &sha) == Check::Ok }).await,
                _ => false,
            };
            let _ = this.update(cx, |a, cx| {
                if !a.verifying {
                    return;
                }
                a.verifying = false;
                if a.state == State::Ready && !ok {
                    discard();
                    a.set(State::Failed("unreadable".into()), cx);
                }
            });
        }));
    }

    fn get(&mut self, cx: &mut Context<Self>) {
        // A launch check that is only waiting to try again is dropped; the download replaces the old file.
        if self.retry.take().is_some() {
            self.verifying = false;
        }
        if matches!(self.state, State::Downloading { .. } | State::Ready) || self.verifying {
            return;
        }
        self.run += 1;
        let id = self.run;
        self.set(State::Downloading { got: 0, total: 0 }, cx);
        let wanted = Arc::new(());
        let still = Arc::downgrade(&wanted);
        self.wanted = Some(wanted);
        let client = Online::global(cx).map(|o| o.read(cx).cloud.client().clone());
        let Some(client) = client else {
            self.set(State::Failed("no answer".into()), cx);
            return;
        };
        let asking = {
            let client = client.clone();
            cx.background_spawn(async move { client.public_get("v1/assets/viktoria") })
        };
        self.work = Some(cx.spawn(async move |this, cx| {
            let answer = asking.await;
            let offer = answer.as_ref().and_then(offer);
            let outcome = match offer {
                None => Err("no answer".to_owned()),
                Some(offer) => {
                    let _ = this.update(cx, |a, cx| {
                        if a.run == id {
                            a.set(State::Downloading { got: 0, total: offer.size }, cx);
                        }
                    });
                    fetch(&this, cx, client, offer, (id, still)).await
                }
            };
            let _ = this.update(cx, |a, cx| {
                if a.run != id {
                    return;
                }
                a.work = None;
                a.wanted = None;
                match outcome {
                    Ok(()) => a.set(State::Ready, cx),
                    Err(why) => a.set(State::Failed(why), cx),
                }
            });
        }));
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.state, State::Downloading { .. }) {
            return;
        }
        self.run += 1;
        self.work = None;
        self.wanted = None;
        self.set(State::Missing, cx);
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        self.run += 1;
        self.verifying = false;
        self.retry = None;
        self.work = None;
        self.wanted = None;
        // Her window goes first (the switch is off), then the file.
        prefs::set("mascotEnabled", false);
        let _ = std::fs::remove_dir_all(folder());
        prefs::remove(SHA_KEY);
        prefs::remove(SIZE_KEY);
        self.state = State::Missing;
        cx.notify();
        self.tell(cx);
    }
}

struct Offer {
    sha: String,
    size: u64,
    url: String,
}

/// The API's answer, if it is one we take: a 64 character hash, a size, and an https address (plain http to this computer
/// only in a development build, for a local test).
fn offer(v: &Value) -> Option<Offer> {
    let sha = v.get("sha256")?.as_str().filter(|s| s.len() == 64)?.to_ascii_lowercase();
    let size = v.get("size")?.as_u64().filter(|s| *s > 0)?;
    let url = v.get("url")?.as_str()?.to_owned();
    let parsed = url::Url::parse(&url).ok()?;
    let local = cfg!(debug_assertions) && parsed.scheme() == "http" && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost"));
    (parsed.scheme() == "https" || local).then_some(Offer { sha, size, url })
}

/// The download into a file of its own, the check, the move in place and what is remembered. Err is a short reason.
async fn fetch(this: &WeakEntity<Asset>, cx: &mut AsyncApp, client: orbiterm_cloud::client::Client, offer: Offer, (id, still): (u64, Weak<()>)) -> Result<(), String> {
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|_| "disk")?;
    let part = dir.join(format!("viktoria-{}-{id}.part", std::process::id()));
    let (tx, rx) = async_channel::unbounded::<f64>();
    let (url, size, sha, file) = (offer.url.clone(), offer.size, offer.sha.clone(), part.clone());
    let running = cx.background_spawn(async move {
        // The same file an installed Swift app downloaded, if it is that one: copied, its own left as it is.
        if copy_installed(&file, size, &sha) {
            return kept(&still, &file);
        }
        let mut last = Instant::now() - REPORT_EVERY;
        let mut progress = |f: f64| {
            if last.elapsed() >= REPORT_EVERY || f >= 1.0 {
                last = Instant::now();
                let _ = tx.try_send(f);
            }
        };
        let done = orbiterm_cloud::updates::download(&client, &url, &file, size + (1 << 20), &mut progress).map_err(|e| match e {
            orbiterm_cloud::updates::Failure::Download(code) => format!("http {code}"),
            orbiterm_cloud::updates::Failure::TooLarge => "checksum".to_owned(),
            orbiterm_cloud::updates::Failure::Other(m) if m.starts_with("disk") => "disk".to_owned(),
            _ => "network".to_owned(),
        });
        done.and_then(|()| kept(&still, &file))
    });
    while let Ok(f) = rx.recv().await {
        let got = (f * offer.size as f64) as u64;
        if this.update(cx, |a, cx| a.progress(id, got, offer.size, cx)).is_err() {
            break;
        }
    }
    let done = running.await;
    let live = this.read_with(cx, |a, _| a.run == id).unwrap_or(false);
    if !live || done.is_err() {
        let _ = std::fs::remove_file(&part);
        return done.and(Err("cancelled".into()));
    }
    let (file, size, sha) = (part.clone(), offer.size, offer.sha.clone());
    let good = cx.background_spawn(async move { check(&file, size, &sha) == Check::Ok }).await;
    let live = this.read_with(cx, |a, _| a.run == id).unwrap_or(false);
    if !live || !good {
        let _ = std::fs::remove_file(&part);
        return Err(if live { "checksum".into() } else { "cancelled".into() });
    }
    // In place (any old pak is replaced); everything else in the folder goes.
    let dest = pak();
    if std::fs::rename(&part, &dest).is_err() {
        let _ = std::fs::remove_file(&part);
        return Err("disk".into());
    }
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten().filter(|e| e.file_name() != "viktoria.pak") {
            let _ = std::fs::remove_file(e.path());
        }
    }
    prefs::set(SHA_KEY, offer.sha);
    prefs::set(SIZE_KEY, offer.size);
    prefs::set("mascotEnabled", true);
    Ok(())
}

/// The file is only good while somebody waits for it.
fn kept(still: &Weak<()>, file: &Path) -> Result<(), String> {
    if still.strong_count() > 0 {
        return Ok(());
    }
    let _ = std::fs::remove_file(file);
    Err("cancelled".into())
}

impl Asset {
    fn progress(&mut self, id: u64, got: u64, total: u64, cx: &mut Context<Self>) {
        if self.run == id && matches!(self.state, State::Downloading { .. }) {
            self.set(State::Downloading { got, total }, cx);
        }
    }
}

fn copy_installed(to: &Path, size: u64, sha: &str) -> bool {
    let Some(from) = installed_pak() else { return false };
    if !std::fs::metadata(&from).is_ok_and(|m| m.len() == size) || check(&from, size, sha) != Check::Ok {
        return false;
    }
    std::fs::copy(&from, to).is_ok()
}

fn discard() {
    let _ = std::fs::remove_file(pak());
    prefs::remove(SHA_KEY);
    prefs::remove(SIZE_KEY);
}

/// Size and SHA-256 of a file, read in 1 MB pieces.
fn check(file: &Path, size: u64, sha: &str) -> Check {
    fn from_error(e: &std::io::Error) -> Check {
        if e.kind() == std::io::ErrorKind::NotFound { Check::Bad } else { Check::Busy }
    }
    match std::fs::metadata(file) {
        Err(e) => return from_error(&e),
        Ok(m) if m.len() != size => return Check::Bad,
        Ok(_) => {}
    }
    let mut f = match std::fs::File::open(file) {
        Ok(f) => f,
        Err(e) => return from_error(&e),
    };
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => return Check::Busy,
        }
    }
    let hex: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if hex == sha { Check::Ok } else { Check::Bad }
}
