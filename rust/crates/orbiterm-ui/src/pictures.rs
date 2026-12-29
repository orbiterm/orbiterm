//! Pictures from the web (avatars, covers), read in the background, made as small as they are drawn and kept for the next
//! time on the disk.

use gpui::*;
use image::{DynamicImage, Frame, ImageDecoder, imageops::FilterType};
use orbiterm_base::paths;
use orbiterm_cloud::client::is_picture;
use sha2::{Digest, Sha256};
use smallvec::SmallVec;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// Bytes one picture may have.
const BIGGEST: u64 = 8 * 1024 * 1024;
/// Pictures kept in memory; the ones not drawn for the longest go first.
const KEPT: usize = 160;
const AGAIN: Duration = Duration::from_secs(300);

enum Picture {
    Coming,
    Here(Arc<RenderImage>),
    /// It couldn't be read then: asked again after `AGAIN`, the network may be back.
    Gone(Instant),
}

#[derive(Default)]
struct Pictures {
    all: HashMap<(String, u32), (Picture, u64)>,
    clock: u64,
}
impl Global for Pictures {}

/// The picture at `url`, at most `side` pixels on its longer side. None until it is there; the windows are drawn again then.
pub fn picture(url: &str, side: u32, cx: &mut App) -> Option<Arc<RenderImage>> {
    if !url.starts_with("http") {
        return None;
    }
    let pictures = cx.default_global::<Pictures>();
    pictures.clock += 1;
    let now = pictures.clock;
    let key = (url.to_owned(), side);
    match pictures.all.get_mut(&key) {
        Some((Picture::Gone(at), _)) if at.elapsed() > AGAIN => {}
        Some((picture, used)) => {
            *used = now;
            return match picture {
                Picture::Here(image) => Some(image.clone()),
                _ => None,
            };
        }
        None => {}
    }
    pictures.all.insert(key.clone(), (Picture::Coming, now));
    let old: Vec<Arc<RenderImage>> = if pictures.all.len() > KEPT {
        let mut by_use: Vec<_> = pictures.all.iter().filter(|(_, (p, _))| !matches!(p, Picture::Coming)).map(|(k, (_, used))| (*used, k.clone())).collect();
        by_use.sort_unstable_by_key(|(used, _)| *used);
        let drop = by_use.into_iter().take(KEPT / 4).filter_map(|(_, k)| pictures.all.remove(&k));
        drop.filter_map(|(p, _)| if let Picture::Here(image) = p { Some(image) } else { None }).collect()
    } else {
        Vec::new()
    };
    for image in old {
        cx.drop_image(image, None);
    }
    let url = key.0.clone();
    cx.spawn(async move |cx| {
        let read = cx.background_spawn(async move { load(&url, side) }).await;
        cx.update(|cx| {
            let picture = match read {
                Ok(image) => Picture::Here(Arc::new(image)),
                Err(e) => {
                    tracing::debug!("a picture could not be read: {e}");
                    Picture::Gone(Instant::now())
                }
            };
            let pictures = cx.default_global::<Pictures>();
            let used = pictures.clock;
            pictures.all.insert(key, (picture, used));
            cx.refresh_windows();
        });
    })
    .detach();
    None
}

fn file_of(url: &str) -> PathBuf {
    let hash = Sha256::digest(url.as_bytes());
    let name: String = hash.iter().take(16).map(|b| format!("{b:02x}")).collect();
    paths::data().join("Pictures").join(name)
}

fn load(url: &str, side: u32) -> Result<RenderImage, Box<dyn std::error::Error + Send + Sync>> {
    static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).redirects(0).build());
    let file = file_of(url);
    let bytes = match std::fs::read(&file) {
        Ok(bytes) => bytes,
        Err(_) => {
            let mut at = url::Url::parse(url)?;
            let mut tries = 0;
            // Every address on the way is checked, not only the first.
            let answer = loop {
                if tries > 3 || !is_picture(&at) {
                    return Err("not an address for pictures".into());
                }
                let answer = AGENT.request_url("GET", &at).call()?;
                match answer.header("location").filter(|_| (300..400).contains(&answer.status())) {
                    Some(next) => at = at.join(next)?,
                    None => break answer,
                }
                tries += 1;
            };
            let mut bytes = Vec::new();
            answer.into_reader().take(BIGGEST + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > BIGGEST {
                return Err("too big".into());
            }
            bytes
        }
    };
    let image = decode(&bytes, side)?;
    if !file.exists() {
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
        let _ = std::fs::write(&file, &bytes);
    }
    Ok(image)
}

/// A picture's bytes as something to draw, at most `side` pixels on its longer side.
pub fn decode(bytes: &[u8], side: u32) -> Result<RenderImage, Box<dyn std::error::Error + Send + Sync>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    const MOST: u64 = 256 * 1024 * 1024;
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(12_000), Some(12_000), Some(MOST));
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    // A phone writes which way it was held beside the pixels.
    let held = decoder.orientation()?;
    if decoder.total_bytes() > MOST {
        return Err("too large a picture".into());
    }
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(held);
    let image = if image.width().max(image.height()) > side { image.resize(side, side, FilterType::Triangle) } else { image };
    let mut pixels = image.into_rgba8();
    // The windows draw blue first.
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    Ok(RenderImage::new(SmallVec::from_elem(Frame::new(pixels), 1)))
}

/// Forgets the files of pictures not used for a month. Called once after the app started.
pub fn clean() {
    let month = Duration::from_secs(30 * 86_400);
    let Ok(dir) = std::fs::read_dir(paths::data().join("Pictures")) else { return };
    for file in dir.flatten() {
        let old = file.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age > month);
        if old {
            let _ = std::fs::remove_file(file.path());
        }
    }
}
