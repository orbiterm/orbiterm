//! Orbited's video, the server side: what may be downloaded, where it is kept and what it is called when saved. Ports
//! OrbitedVideo.swift's rules (the player is the UI's).

use crate::orbs::WrappedVideo;
use crate::updates::{self, Failure};
use crate::client::Client;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const VIDEO_MAX_BYTES: i64 = 200 << 20;
pub const POSTER_MAX_BYTES: u64 = 12 << 20;
/// A failed download is tried again after 30 s, 2 minutes and 10 minutes, then not until the app starts again.
pub const RETRY: [Duration; 3] = [Duration::from_secs(30), Duration::from_secs(120), Duration::from_secs(600)];
const BUCKET_HOST: &str = "orbiterm-files.s3.eu-central-1.amazonaws.com";

/// Where the videos are kept.
pub fn folder() -> PathBuf {
    orbiterm_base::paths::data().join("orbited")
}

pub fn season_ok(s: &str) -> bool {
    (1..=32).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

pub fn sha_ok(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// An address the video may come from: Orbiterm's own bucket under /orbited/, over https; or, in a development build, a local
/// server.
pub fn url_allowed(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else { return false };
    let path = u.path();
    if path.contains("..") || path.contains('\\') || path.split('/').any(|s| s == ".") {
        return false;
    }
    if !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    if u.scheme() == "https" && u.host_str() == Some(BUCKET_HOST) && matches!(u.port(), None | Some(443)) && path.starts_with("/orbited/") {
        return true;
    }
    (cfg!(debug_assertions) || cfg!(feature = "staging")) && u.scheme() == "http" && matches!(u.host_str(), Some("127.0.0.1" | "localhost"))
}

/// Whether the API's offer is one to download.
pub fn offer_ok(season: &str, v: &WrappedVideo) -> bool {
    season_ok(season) && sha_ok(&v.sha256) && v.bytes > 0 && v.bytes <= VIDEO_MAX_BYTES && url_allowed(&v.url) && v.poster_url.as_deref().is_none_or(url_allowed)
}

/// The file's name: `<folder>/<season>-v<version>.mp4`.
pub fn video_path(season: &str, version: i64) -> PathBuf {
    folder().join(format!("{season}-v{version}.mp4"))
}

/// Downloads the video and checks its SHA-256; an offer that doesn't pass `offer_ok`, or a file that isn't the one offered, fails.
pub fn download(c: &Client, season: &str, v: &WrappedVideo, progress: &mut dyn FnMut(f64)) -> Result<PathBuf, Failure> {
    if !offer_ok(season, v) {
        return Err(Failure::BadBundle);
    }
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|e| Failure::Other(format!("disk: {e}")))?;
    let dest = video_path(season, v.version);
    let part = dest.with_extension("part");
    updates::download(c, &v.url, &part, v.bytes as u64 + 1024, progress)?;
    let got = crate::feedback::hash_file(&part, v.bytes as u64 + 1024);
    if got.as_ref().map(|g| g.0.as_str()) != Some(v.sha256.as_str()) {
        let _ = std::fs::remove_file(&part);
        return Err(Failure::BadSignature);
    }
    std::fs::rename(&part, &dest).map_err(|e| Failure::Other(format!("disk: {e}")))?;
    Ok(dest)
}

/// The name a saved copy gets: `Orbited <season> - <name>.<ext>`; the name keeps letters, digits and `._ -`, 40 at most.
pub fn save_name(season: &str, hacker_name: &str, ext: &str) -> String {
    let kept: String = hacker_name.chars().filter(|c| c.is_alphanumeric() || "._ -".contains(*c)).take(40).collect();
    let kept = kept.trim();
    if kept.is_empty() { format!("Orbited {season}.{ext}") } else { format!("Orbited {season} - {kept}.{ext}") }
}

/// Whether a path is inside the videos' folder (a page asking for a file by name gets nothing else).
pub fn inside(path: &Path) -> bool {
    path.canonicalize().ok().zip(folder().canonicalize().ok()).is_some_and(|(p, f)| p.starts_with(f))
}
