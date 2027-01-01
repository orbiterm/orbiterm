//! The fonts of the map's pictures, and who writes the names they have no glyphs for (an emoji, Chinese, Arabic).
use crate::parts::util::Fonts;
use gpui::*;
use orbiterm_gpu::canvas::{Font, Writer, Written};
use std::sync::Arc;

const FONT_REGULAR: &[u8] = include_bytes!("../../../orbiterm-ui/assets/fonts/GeistMono-Regular.ttf");
const FONT_BOLD: &[u8] = include_bytes!("../../../orbiterm-ui/assets/fonts/GeistMono-SemiBold.ttf");

/// The same font by its name, for what is written over the map's small pictures (`R.FONT`).
pub(super) const FAMILY: &str = if cfg!(target_os = "macos") { "Menlo" } else { "Consolas" };

/// The map's pictures use the font the web page did: Menlo on a Mac, Consolas on Windows. Geist Mono when the system
/// has neither.
pub(super) fn fonts(text: Arc<TextSystem>) -> anyhow::Result<Fonts> {
    #[cfg(target_os = "macos")]
    let system = std::fs::read("/System/Library/Fonts/Menlo.ttc").ok().and_then(|b| Some((Font::from_collection(b.clone(), 0).ok()?, Font::from_collection(b, 1).ok()?)));
    #[cfg(windows)]
    let system = {
        let dir = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
        let load = |n: &str| std::fs::read(dir.join(n)).ok().and_then(|b| Font::from_bytes(b).ok());
        load("consola.ttf").zip(load("consolab.ttf"))
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let system: Option<(Font, Font)> = None;
    let (regular, bold) = match system {
        Some(both) => both,
        None => (Font::from_bytes(FONT_REGULAR.to_vec())?, Font::from_bytes(FONT_BOLD.to_vec())?),
    };
    Ok(Fonts { regular: regular.with_writer(writer(text.clone(), FontWeight::NORMAL)), bold: bold.with_writer(writer(text, FontWeight::BOLD)) })
}

/// The system's own text, which finds a font for every letter.
fn writer(text: Arc<TextSystem>, weight: FontWeight) -> Writer {
    Arc::new(move |words, size, color| write(&text, words, size, color, weight))
}

fn write(text: &Arc<TextSystem>, words: &str, size: f32, color: [u8; 3], weight: FontWeight) -> Option<Written> {
    let run = TextRun { len: words.len(), font: gpui::Font { weight, ..font(FAMILY) }, color: white(), background_color: None, underline: None, strikethrough: None };
    let line = WindowTextSystem::new(text.clone()).layout_line(words.to_owned(), px(size), &[run], None);
    let mut glyphs = Vec::new();
    for run in &line.runs {
        for g in &run.glyphs {
            let params = RenderGlyphParams {
                font_id: run.font_id,
                glyph_id: g.id,
                font_size: px(size),
                subpixel_variant: point(0, 0),
                scale_factor: 1.0,
                is_emoji: g.is_emoji,
                subpixel_rendering: false,
                dilation: 0,
                foreground: [color[2], color[1], color[0], 255],
            };
            // A space has no pixels.
            let Ok((at, pixels)) = text.glyph_picture(&params) else { continue };
            let left = g.position.x.as_f32().round() as i32 + at.origin.x.0;
            let top = g.position.y.as_f32().round() as i32 + at.origin.y.0;
            glyphs.push((left, top, at.size.width.0, at.size.height.0, g.is_emoji, pixels));
        }
    }
    let left = glyphs.iter().map(|g| g.0).min()?;
    let top = glyphs.iter().map(|g| g.1).min()?;
    let (w, h) = (glyphs.iter().map(|g| g.0 + g.2).max()? - left, glyphs.iter().map(|g| g.1 + g.3).max()? - top);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for (x, y, gw, gh, emoji, pixels) in glyphs {
        for row in 0..gh {
            for col in 0..gw {
                let from = (row * gw + col) as usize;
                let pixel = if emoji {
                    let Some(&[b, g, r, a]) = pixels.get(from * 4..from * 4 + 4) else { continue };
                    [r, g, b, a]
                } else {
                    let Some(&a) = pixels.get(from) else { continue };
                    [color[0], color[1], color[2], a]
                };
                let to = (((y - top + row) * w + x - left + col) * 4) as usize;
                // Letters hardly ever overlap: the stronger pixel stays.
                if pixel[3] > rgba[to + 3] {
                    rgba[to..to + 4].copy_from_slice(&pixel);
                }
            }
        }
    }
    Some(Written { width: line.width.as_f32(), at: (left as f32, top as f32), size: (w as u32, h as u32), rgba })
}
