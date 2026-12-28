//! Updates: a build on offer, its download, its checks, its install. Ports Updater.swift and UpdateWatch.swift (the Mac:
//! the API offers a build with a zip, signed with the release key) and main.js's updates (Windows: the releases repo's
//! "windows" release, an installer named in `latest.yml`, found by the feed and by the API's word on the current release).
//! The decisions of when to restart are Cloud's (`cloud.rs`); this file is what can be done to a build.

use crate::client::{ApiError, Client, sha256_hex};
use anyhow::{Context, Result, anyhow};
use base64::Engine;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The release key's public half (Info.plist's AtalayUpdateKey): the zip's Ed25519 signature is checked against it.
pub const RELEASE_PUBLIC_KEY: &str = "lK12vK00l3AS50c2klz3CPDycT65DsqZ8Se97WYm9OE=";
/// Orbiterm's Developer ID team (ATALAY KARAHAN), whose notarized builds the Mac updater takes too.
pub const DEVELOPER_ID_TEAM: &str = "8MPHM92P3S";
/// The most a download takes, in bytes: about ten times a real release's zip (some 20 MB). The link comes from the API, and the
/// signature check only runs once the whole file is here, so without a cap a bad link could fill the disk first.
pub const DOWNLOAD_LIMIT: u64 = 200 << 20;
/// A Windows installer is bigger (it carries the whole app): the same idea with room.
pub const INSTALLER_LIMIT: u64 = 600 << 20;
/// The open look at the newest build: every half hour, 20 s after launch, and when the computer wakes (UpdateWatch).
pub const WATCH_EVERY: Duration = Duration::from_secs(1800);
pub const WATCH_FIRST: Duration = Duration::from_secs(20);
/// Windows looks at the feed every minute, so a release shows within a minute of going out.
pub const FEED_EVERY: Duration = Duration::from_secs(60);
/// A failed download is tried again after these waits, the last one repeating (main.js RETRY_BACKOFF).
pub const RETRY_STEPS: [Duration; 4] = [Duration::from_secs(60), Duration::from_secs(300), Duration::from_secs(900), Duration::from_secs(1800)];
/// A forced build waits an hour at most before it restarts the app over running chats, and the notices say so 5 minutes before.
pub const FORCE_AFTER: Duration = Duration::from_secs(3600);
pub const FORCE_WARN: Duration = Duration::from_secs(300);
/// Away from the keyboard this long, an update goes in by itself.
pub const AWAY_BEFORE_INSTALL: f64 = 600.0;

/// A published build, as the API offers it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Release {
    pub build: i64,
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub signature: String,
    pub notes: String,
    pub force: Option<bool>,
}

impl Release {
    pub fn is_forced(&self) -> bool {
        self.force == Some(true)
    }
}

/// Why a build couldn't be taken in. `code` is what the page turns into a message.
#[derive(Debug)]
pub enum Failure {
    NoKey,
    Download(u16),
    BadSignature,
    BadBundle,
    Cancelled,
    /// The folder holding the app can't be written to (or the system's privacy settings refused it).
    NotWritable,
    /// The download went past the limit, or the server said it would: no release comes near that.
    TooLarge,
    Other(String),
}

impl Failure {
    pub fn code(&self) -> &'static str {
        if matches!(self, Failure::NotWritable) { "not_writable" } else { "failed" }
    }

    /// The network's or the disk's doing: the same build may well come through a little later. Anything else is about the
    /// build itself, and isn't downloaded again by the app's own doing.
    pub fn may_pass(&self) -> bool {
        matches!(self, Failure::Download(_) | Failure::Other(_))
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::NoKey => f.write_str("no update key"),
            Failure::Download(s) => write!(f, "download answered {s}"),
            Failure::BadSignature => f.write_str("the download's checksum or signature is wrong"),
            Failure::BadBundle => f.write_str("the download isn't this app's next build"),
            Failure::Cancelled => f.write_str("cancelled"),
            Failure::NotWritable => f.write_str("the app's folder can't be written to"),
            Failure::TooLarge => f.write_str("the download is too large"),
            Failure::Other(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Failure {}

/// A newer build, checked and unpacked next to the running app (hidden), waiting to replace it.
#[derive(Debug, Clone, PartialEq)]
pub struct Staged {
    pub build: i64,
    pub version: String,
    /// The Mac: the unpacked .app. Windows: the downloaded installer.
    pub path: PathBuf,
}

/// Whether version `a` is newer than `b` ("0.15.1" than "0.15.0"): the numbers only, as the releases have them.
pub fn newer_version(a: &str, b: &str) -> bool {
    let nums = |v: &str| -> Vec<i64> { v.split(['-', '+']).next().unwrap_or("").split('.').map(|n| n.parse::<i64>().unwrap_or(0)).collect() };
    let (x, y) = (nums(a), nums(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if p != q {
            return p > q;
        }
    }
    false
}

// ---------------------------------------------------------------------------------------------------------------------
// The checks that tie a download to a release

/// The zip as the API says it is: its SHA-256 and the Ed25519 signature made with the release key over the whole of it.
pub fn check_zip(data: &[u8], release: &Release, public_key_b64: &str) -> Result<(), Failure> {
    let raw = base64::engine::general_purpose::STANDARD.decode(public_key_b64).map_err(|_| Failure::NoKey)?;
    let raw: [u8; 32] = raw.try_into().map_err(|_| Failure::NoKey)?;
    let key = VerifyingKey::from_bytes(&raw).map_err(|_| Failure::NoKey)?;
    if sha256_hex(data) != release.sha256 {
        return Err(Failure::BadSignature);
    }
    let sig = base64::engine::general_purpose::STANDARD.decode(&release.signature).map_err(|_| Failure::BadSignature)?;
    let sig = Signature::from_slice(&sig).map_err(|_| Failure::BadSignature)?;
    key.verify(data, &sig).map_err(|_| Failure::BadSignature)
}

// ---------------------------------------------------------------------------------------------------------------------
// Downloading

/// A file fetched to `dest` with its progress (0...1, when the size is known) and a cap on its size: past the cap, or
/// announced as bigger than it, it stops. GitHub sends a release's file on to its storage; the API sends nothing on, and its
/// headers go nowhere else. Nothing is left at `dest` when it fails.
pub fn download(client: &Client, url: &str, dest: &Path, limit: u64, progress: &mut dyn FnMut(f64)) -> Result<(), Failure> {
    let got = fetch(client, url, dest, limit, progress);
    if got.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    got
}

fn fetch(client: &Client, url: &str, dest: &Path, limit: u64, progress: &mut dyn FnMut(f64)) -> Result<(), Failure> {
    let parsed = url::Url::parse(url).map_err(|_| Failure::Download(0))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(Failure::Download(0));
    }
    // Only the API's own address gets the app's headers, never a release's zip on GitHub or a file bucket.
    let headers = client.gate_headers(&parsed);
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .redirects(if headers.is_empty() { 5 } else { 0 })
        .https_only(parsed.scheme() == "https")
        .try_proxy_from_env(true)
        .user_agent(&client.about().user_agent())
        .build();
    let mut req = agent.get(url);
    for (k, v) in headers {
        req = req.set(k, &v);
    }
    let response = match req.call() {
        Ok(r) => r,
        Err(ureq::Error::Status(code, _)) => return Err(Failure::Download(code)),
        Err(e) => return Err(Failure::Other(format!("download: {:?}", e.kind()))),
    };
    if response.status() != 200 {
        return Err(Failure::Download(response.status()));
    }
    let total: Option<u64> = response.header("content-length").and_then(|v| v.parse().ok());
    if total.is_some_and(|t| t > limit) {
        return Err(Failure::TooLarge);
    }
    let mut file = std::fs::File::create(dest).map_err(|e| Failure::Other(format!("disk: {e}")))?;
    let mut reader = response.into_reader();
    let mut buf = vec![0u8; 256 * 1024];
    let (mut got, mut last_step): (u64, i64) = (0, -1);
    loop {
        let n = reader.read(&mut buf).map_err(|e| Failure::Other(format!("download: {e}")))?;
        if n == 0 {
            break;
        }
        got += n as u64;
        if got > limit {
            return Err(Failure::TooLarge);
        }
        file.write_all(&buf[..n]).map_err(|e| Failure::Other(format!("disk: {e}")))?;
        if let Some(t) = total.filter(|t| *t > 0) {
            // A step of a percent at a time: each one reaches the page.
            let f = (got as f64 / t as f64).min(1.0);
            let step = (f * 100.0) as i64;
            if step != last_step {
                last_step = step;
                progress(f);
            }
        }
    }
    file.sync_all().map_err(|e| Failure::Other(format!("disk: {e}")))?;
    if total.is_some_and(|t| got < t) {
        return Err(Failure::Other("download: cut short".into()));
    }
    progress(1.0);
    Ok(())
}

#[cfg(target_os = "macos")]
fn temp_name(prefix: &str, ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!("{prefix}-{}.{ext}", uuid::Uuid::new_v4()))
}

// ---------------------------------------------------------------------------------------------------------------------
// The Mac

#[cfg(target_os = "macos")]
pub mod mac {
    use super::*;
    use std::process::Command;

    /// The running app's bundle (the folder ending in .app that holds the executable), None when run unbundled (such a run
    /// never asks for updates).
    pub fn current_bundle() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
        exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
    }

    /// Where `prepare` puts it: beside the app, hidden.
    pub fn staged_url() -> Option<PathBuf> {
        let current = current_bundle()?;
        let name = current.file_name()?.to_string_lossy().into_owned();
        Some(current.parent()?.join(format!(".{name}.update")))
    }

    fn plist(app: &Path, key: &str) -> Option<String> {
        let out = Command::new("/usr/bin/plutil").args(["-extract", key, "raw", "-o", "-"]).arg(app.join("Contents/Info.plist")).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    pub fn bundle_id(app: &Path) -> Option<String> {
        plist(app, "CFBundleIdentifier")
    }

    pub fn bundle_build(app: &Path) -> i64 {
        plist(app, "CFBundleVersion").and_then(|v| v.parse().ok()).unwrap_or(0)
    }

    fn codesign(args: &[&str], path: &Path) -> Option<std::process::Output> {
        Command::new("/usr/bin/codesign").args(args).arg(path).output().ok()
    }

    /// The designated requirement of a signed app, as codesign writes it.
    fn designated_requirement(app: &Path) -> Option<String> {
        let out = codesign(&["-d", "-r-"], app)?;
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        text.lines().find_map(|l| l.strip_prefix("designated => ")).map(|s| s.trim().to_owned())
    }

    fn identifier(app: &Path) -> Option<String> {
        let out = codesign(&["-dv"], app)?;
        let text = String::from_utf8_lossy(&out.stderr).into_owned();
        text.lines().find_map(|l| l.strip_prefix("Identifier=")).map(|s| s.trim().to_owned())
    }

    /// A valid signature (the code inside it, strictly) that meets `requirement`.
    fn meets(app: &Path, requirement: &str) -> bool {
        codesign(&["--verify", "--strict", "--deep", &format!("-R={requirement}")], app).is_some_and(|o| o.status.success())
    }

    /// Whether the app at `url` is signed as the one at `reference` is: a valid signature that meets `reference`'s designated
    /// requirement, the release certificate for a release. Every release so far carries the same one; a build signed ad hoc
    /// (a development one) takes no other build. Releases move to Apple's Developer ID (notarized) after this one, so a build
    /// signed with Orbiterm's Developer ID passes too: the self-signed certificate's requirement can't take it.
    pub fn signed_as(reference: &Path, url: &Path) -> bool {
        let Some(req) = designated_requirement(reference) else { return false };
        if meets(url, &req) {
            return true;
        }
        match developer_id(reference) {
            Some(dev) => meets(url, &dev),
            None => false,
        }
    }

    /// Orbiterm's Developer ID signature for the app `reference` is: a Developer ID Application certificate Apple issued to the
    /// team, for `reference`'s own identifier (the release's, or staging's). Nothing else that team signs passes.
    pub fn developer_id_requirement(id: &str) -> Option<String> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
            return None;
        }
        Some(format!(
            "identifier \"{id}\" and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"{DEVELOPER_ID_TEAM}\""
        ))
    }

    fn developer_id(reference: &Path) -> Option<String> {
        developer_id_requirement(&identifier(reference)?)
    }

    /// A build an earlier run staged and never restarted into (that restart hung, or the app was force-quit or crashed): only
    /// that run knew of it, so every launch since downloaded it again. Newer than this build, the same app and signed as this
    /// app is: the one to go in. Anything else waiting there is stale, and goes (the next check for updates downloads it again).
    pub fn leftover() -> Option<Staged> {
        let url = staged_url()?;
        if !url.exists() {
            return None;
        }
        let current = current_bundle()?;
        if bundle_id(&url).is_some() && bundle_id(&url) == bundle_id(&current) && bundle_build(&url) > bundle_build(&current) && signed_as(&current, &url) {
            return Some(Staged { build: bundle_build(&url), version: plist(&url, "CFBundleShortVersionString").unwrap_or_default(), path: url });
        }
        let _ = std::fs::remove_dir_all(&url);
        None
    }

    /// Downloads the build's zip, checks its SHA-256 and the Ed25519 signature made with the release key and unpacks it next to
    /// the running app: safe in the background, nothing changes yet.
    pub fn prepare(client: &Client, release: &Release, progress: &mut dyn FnMut(f64)) -> Result<Staged, Failure> {
        let current = current_bundle().ok_or(Failure::BadBundle)?;
        // Never an older build, whoever offers it: a signed release with a hole in it stays signed.
        if release.build <= bundle_build(&current) {
            return Err(Failure::BadBundle);
        }
        let zip_path = temp_name("orbiterm-update", "zip");
        download(client, &release.url, &zip_path, DOWNLOAD_LIMIT, progress)?;
        let result = (|| {
            let data = std::fs::read(&zip_path).map_err(|e| Failure::Other(format!("disk: {e}")))?;
            check_zip(&data, release, RELEASE_PUBLIC_KEY)?;
            drop(data);
            let work = std::env::temp_dir().join(format!("orbiterm-update-{}", release.build));
            let _ = std::fs::remove_dir_all(&work);
            std::fs::create_dir_all(&work).map_err(|e| Failure::Other(format!("disk: {e}")))?;
            let unpacked = unpack(&zip_path, &work, release, &current);
            if unpacked.is_err() {
                let _ = std::fs::remove_dir_all(&work);
            }
            unpacked
        })();
        let _ = std::fs::remove_file(&zip_path);
        result
    }

    fn unpack(zip_path: &Path, work: &Path, release: &Release, current: &Path) -> Result<Staged, Failure> {
        let status = Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(zip_path).arg(work).status().map_err(|e| Failure::Other(format!("ditto: {e}")))?;
        if !status.success() {
            return Err(Failure::BadBundle);
        }
        let app = std::fs::read_dir(work)
            .map_err(|_| Failure::BadBundle)?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .ok_or(Failure::BadBundle)?;
        if bundle_id(&app).is_none() || bundle_id(&app) != bundle_id(current) || bundle_build(&app) != release.build {
            return Err(Failure::BadBundle);
        }
        // Put the new bundle next to the running one first, while this app is still open: the swap after quitting is then two
        // renames in one folder, and a folder the app can't write to shows up now instead of after the app is gone.
        let staged = staged_url().ok_or(Failure::BadBundle)?;
        let _ = std::fs::remove_dir_all(&staged);
        // The work folder is in the temp folder, the staged one beside the app: often another volume, so a copy then.
        if std::fs::rename(&app, &staged).is_err() {
            let copied = Command::new("/usr/bin/ditto").arg(&app).arg(&staged).status().map(|s| s.success()).unwrap_or(false);
            if !copied {
                let _ = std::fs::remove_dir_all(&staged);
                return Err(Failure::NotWritable);
            }
        }
        let _ = std::fs::remove_dir_all(work);
        Ok(Staged { build: release.build, version: release.version.clone(), path: staged })
    }

    /// The swap script: once this process has quit, the bundles swap (back to the old one if that fails), the download
    /// quarantine goes and, with `relaunch`, the new build starts. The new build goes in under its own name (CFBundleName:
    /// "Orbiterm.app"), unless something else already has that name; then it takes the old one's place.
    pub fn apply(staged: &Staged, relaunch: bool) -> Result<std::process::Child> {
        let script = format!(
            r#"while kill -0 {pid} 2>/dev/null; do sleep 0.2; done
[ -d "$1" ] || exit 0
dest="$3"
[ "$dest" = "$2" ] || [ ! -e "$dest" ] || dest="$2"
rm -rf "$2.old"
mv "$2" "$2.old" && {{ mv "$1" "$dest" || {{ mv "$2.old" "$2"; dest="$2"; }}; }}
rm -rf "$2.old" "$1"
[ -d "$dest" ] || dest="$2"
xattr -dr com.apple.quarantine "$dest" 2>/dev/null
{open}"#,
            pid = std::process::id(),
            open = if relaunch { "open \"$dest\"" } else { "" }
        );
        let current = current_bundle().ok_or_else(|| anyhow!("this run is not an app bundle"))?;
        let name: String = plist(&staged.path, "CFBundleName").unwrap_or_default().chars().filter(|c| *c != '/' && *c != ':').collect();
        let dest = if name.is_empty() { current.clone() } else { current.parent().map_or(current.clone(), |p| p.join(format!("{name}.app"))) };
        Command::new("/bin/sh")
            .arg("-c")
            .arg(script)
            .args(["swap"])
            .arg(&staged.path)
            .arg(&current)
            .arg(&dest)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .context("cannot start the swap")
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Windows

/// The one place a Windows release's feed may be: a release (a plain tag, no "/" or "%", so no "../" can lead elsewhere on
/// GitHub) of the app's own releases repo. The installer isn't code-signed: where it comes from is what keeps it the app's own.
/// The repo is orbiterm/orbiterm-releases since December 2026; before that it was atalaykarahan/orbiterm-releases, and
/// atalaykarahan/atalay-terminal-releases until 0.22.3. All three are the app's own, and the server may give any of them.
pub fn feed_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://github.com/") else { return false };
    let parts: Vec<&str> = rest.split('/').collect();
    let [owner, repo, "releases", "download", tag] = parts.as_slice() else { return false };
    let repo_ok = (*owner == "orbiterm" && *repo == "orbiterm-releases")
        || (*owner == "atalaykarahan" && ["orbiterm-releases", "atalay-terminal-releases"].contains(repo));
    let tag_ok = !tag.is_empty() && tag.len() <= 64 && {
        let b = tag.as_bytes();
        (b[0].is_ascii_alphanumeric() || b[0] == b'_' || b[0] == b'-') && b.iter().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(c))
    };
    repo_ok && tag_ok
}

/// The feed the Windows release goes out in unless the app's own resources say another (main.js OWN_FEED).
pub const OWN_FEED: &str = "https://github.com/orbiterm/orbiterm-releases/releases/download/windows";

/// What `latest.yml` says: the version, the installer's file and its SHA-512 (base64), its size and the notes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LatestYml {
    pub version: String,
    pub file: String,
    pub sha512: String,
    pub size: u64,
    pub notes: String,
}

/// The few lines of `latest.yml` that matter (about 1 KB; the file is electron-builder's).
pub fn parse_latest_yml(text: &str) -> Option<LatestYml> {
    let value = |line: &str, key: &str| -> Option<String> {
        let rest = line.trim_start().strip_prefix(key)?.strip_prefix(':')?;
        Some(rest.trim().trim_matches(['\'', '"']).to_owned())
    };
    let mut out = LatestYml::default();
    let (mut in_files, mut first_file_done) = (false, false);
    let mut notes: Vec<String> = Vec::new();
    let mut in_notes = false;
    for line in text.lines() {
        let top = !line.starts_with(' ') && !line.starts_with('-');
        if top {
            in_files = line.trim_start().starts_with("files:");
            in_notes = false;
            if let Some(v) = value(line, "version") {
                out.version = v;
            } else if let Some(v) = value(line, "path") {
                if out.file.is_empty() {
                    out.file = v;
                }
            } else if let Some(v) = value(line, "sha512") {
                if out.sha512.is_empty() {
                    out.sha512 = v;
                }
            } else if let Some(rest) = line.strip_prefix("releaseNotes:") {
                let v = rest.trim().trim_start_matches(['|', '>', '-']).trim().trim_matches(['\'', '"']).to_owned();
                if !v.is_empty() {
                    notes.push(v);
                }
                in_notes = true;
            }
            continue;
        }
        if in_files && !first_file_done {
            let l = line.trim_start().trim_start_matches('-').trim_start();
            if let Some(v) = value(l, "url") {
                out.file = v;
            } else if let Some(v) = value(l, "sha512") {
                out.sha512 = v;
            } else if let Some(v) = value(l, "size") {
                out.size = v.parse().unwrap_or(0);
                first_file_done = true;
            }
        } else if in_notes {
            let t = line.trim();
            if !t.is_empty() {
                notes.push(t.to_owned());
            }
        }
    }
    out.notes = notes.join("\n");
    (!out.version.is_empty() && out.version.split('.').count() >= 2).then_some(out)
}

/// The feed's `latest.yml`, about 1 KB, read with a time limit.
pub fn feed_latest(feed: &str) -> Result<LatestYml> {
    if !feed_allowed(feed) {
        return Err(anyhow!("latest.yml: not one of the app's feeds"));
    }
    let url = format!("{}/latest.yml?t={}", feed.trim_end_matches('/'), orbiterm_base::now_ms() as i64);
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).try_proxy_from_env(true).build();
    let text = agent.get(&url).set("cache-control", "no-store").call().map_err(|e| anyhow!("latest.yml: {}", status_note(&e)))?.into_string()?;
    parse_latest_yml(&text).ok_or_else(|| anyhow!("latest.yml: no version"))
}

fn status_note(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("HTTP {code}"),
        other => format!("{:?}", other.kind()),
    }
}

/// The server's word on the current Windows release (GET /v1/releases/windows, open: it needs no key, so it reaches an app whose
/// key has died too): the version, the feed it is in, whether it is forced.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WindowsRelease {
    pub version: String,
    pub feed: String,
    pub force: bool,
}

impl WindowsRelease {
    pub fn version_ok(&self) -> bool {
        let p: Vec<&str> = self.version.split('.').collect();
        p.len() == 3 && p.iter().all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
    }
}

/// A Windows release's place among the others: its version as one number, for the releases there have only that.
pub fn version_build(version: &str) -> i64 {
    version.split(['-', '+']).next().unwrap_or("").split('.').chain(std::iter::repeat("0")).take(3).fold(0, |n, x| n * 100_000 + x.parse::<i64>().unwrap_or(0).clamp(0, 99_999))
}

pub fn windows_release(client: &Client) -> Result<WindowsRelease, ApiError> {
    crate::client::decode(client.open_get("v1/releases/windows")?)
}

/// The installer from the feed to `dest`, its SHA-512 checked against `latest.yml` (what electron-updater does). One already
/// there and right isn't downloaded again.
pub fn download_installer(client: &Client, feed: &str, latest: &LatestYml, dest: &Path, progress: &mut dyn FnMut(f64)) -> Result<(), Failure> {
    // The file's name becomes the program that is started: one plain name, an .exe.
    let name = &latest.file;
    let plain = name.len() <= 128 && name.to_ascii_lowercase().ends_with(".exe") && !name.starts_with('.') && name.chars().all(|c| c.is_ascii_alphanumeric() || " ._-'()".contains(c));
    if !feed_allowed(feed) || !plain || latest.sha512.is_empty() {
        return Err(Failure::BadBundle);
    }
    if sha512_of(dest).is_ok_and(|got| got == latest.sha512) {
        progress(1.0);
        return Ok(());
    }
    let url = format!("{}/{}", feed.trim_end_matches('/'), crate::client::enc(name));
    download(client, &url, dest, INSTALLER_LIMIT, progress)?;
    let verdict = match sha512_of(dest) {
        Ok(got) if got == latest.sha512 => return Ok(()),
        Ok(_) => Failure::BadSignature,
        Err(e) => Failure::Other(format!("disk: {e}")),
    };
    let _ = std::fs::remove_file(dest);
    Err(verdict)
}

/// A file's SHA-512, base64, as `latest.yml` has it.
fn sha512_of(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha512::new();
    let mut buf = vec![0u8; 256 << 10];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(base64::engine::general_purpose::STANDARD.encode(h.finalize()));
        }
        h.update(&buf[..n]);
    }
}

/// Where a downloaded installer waits (electron-updater's pending folder, under the local app data).
pub fn pending_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| orbiterm_base::paths::data().to_path_buf());
    base.join("orbiterm-updater").join("pending")
}

/// Starts the installer silently and detached, as electron-updater's quitAndInstall(isSilent, isForceRunAfter) does: it
/// closes the app within seconds, installs and, with `relaunch`, starts the new one. Only when the app is quitting for sure.
#[cfg(windows)]
pub fn start_installer(installer: &Path, relaunch: bool) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    std::process::Command::new(installer)
        .args(["--updated", "/S"])
        .args(relaunch.then_some("--force-run"))
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .context("cannot start the installer")?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------------
// One place for both

/// A build taken in: downloaded, checked and in place (the Mac) or the installer ready to start (Windows).
pub fn prepare(client: &Client, release: &Release, windows: Option<(&str, &LatestYml)>, progress: &mut dyn FnMut(f64)) -> Result<Staged, Failure> {
    #[cfg(target_os = "macos")]
    {
        let _ = windows;
        mac::prepare(client, release, progress)
    }
    #[cfg(windows)]
    {
        let (feed, latest) = windows.ok_or(Failure::BadBundle)?;
        let dir = pending_dir();
        std::fs::create_dir_all(&dir).map_err(|e| Failure::Other(format!("disk: {e}")))?;
        let dest = dir.join(&latest.file);
        // Older installers waiting there are of no more use (some 100 MB each).
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|f| f.path() != dest) {
            let _ = std::fs::remove_file(f.path());
        }
        download_installer(client, feed, latest, &dest, progress)?;
        Ok(Staged { build: release.build, version: release.version.clone(), path: dest })
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (client, release, windows, progress);
        Err(Failure::Other("updates are not available on this system".into()))
    }
}

/// Starts what takes the staged build in once this process has quit (`relaunch`: and starts it): the last thing the app does.
pub fn apply(staged: &Staged, relaunch: bool) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        mac::apply(staged, relaunch).map(drop)
    }
    #[cfg(windows)]
    {
        start_installer(&staged.path, relaunch)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (staged, relaunch);
        Err(anyhow!("updates are not available on this system"))
    }
}
