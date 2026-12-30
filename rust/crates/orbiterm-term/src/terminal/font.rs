//! Fonts: how large a cell is, where a glyph sits in it, and the icons the font hasn't got.
use super::*;

/// A cell in device pixels.
pub(super) fn device_cell(cell: Size<Pixels>, scale: f32) -> (u32, u32) {
    let px = |v: Pixels| (f32::from(v) * scale).round().max(1.0) as u32;
    (px(cell.width), px(cell.height))
}

/// An icon's glyph in the bundled symbols font, with its outline's bounds in
/// font units (y up).
pub(super) struct IconGlyph {
    pub(super) id: u32,
    pub(super) units_per_em: f32,
    pub(super) x0: f32,
    pub(super) y0: f32,
    pub(super) x1: f32,
    pub(super) y1: f32,
}

/// Read from the font file itself, not through text shaping: shaping may
/// take the character from another installed font (old Nerd Fonts put a
/// squirrel where the markdown icon is now).
pub(super) fn icon_glyph(c: char) -> Option<IconGlyph> {
    thread_local! {
        static FACE: Option<ttf_parser::Face<'static>> = ttf_parser::Face::parse(crate::settings::SYMBOLS_FONT_FILE, 0).ok();
    }
    FACE.with(|face| {
        let face = face.as_ref()?;
        let id = face.glyph_index(c)?;
        let b = face.glyph_bounding_box(id)?;
        Some(IconGlyph { id: id.0 as u32, units_per_em: face.units_per_em() as f32, x0: b.x_min as f32, y0: b.y_min as f32, x1: b.x_max as f32, y1: b.y_max as f32 })
    })
}

/// A Nerd Font icon (Unicode private use areas).
pub(super) fn is_icon(text: &str) -> bool {
    let mut chars = text.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if matches!(c as u32, 0xE000..=0xF8FF | 0xF0000..=0x10FFFD))
}

/// Keep the configured font’s icon proportions; only fit bundled fallback glyphs.
pub(super) fn fallback_icon(text: &str, font: &Font, ts: &gpui::TextSystem) -> Option<IconGlyph> {
    let c = text.chars().next().filter(|_| is_icon(text))?;
    let id = ts.resolve_font(font);
    if ts.advance(id, px(crate::settings::font_size()), c).is_ok() {
        return None;
    }
    icon_glyph(c)
}

/// SwiftTerm joins letters where the font does, xterm.js draws each cell by itself.
pub(super) const LIGATURES: bool = cfg!(target_os = "macos");

pub(super) fn ligature_features(enabled: bool) -> FontFeatures {
    static FEATURES: std::sync::LazyLock<[FontFeatures; 2]> = std::sync::LazyLock::new(|| {
        [0, 1].map(|value| FontFeatures(Arc::new(vec![("calt".into(), value), ("liga".into(), value), ("dlig".into(), 0)])))
    });
    FEATURES[usize::from(enabled)].clone()
}

pub(super) fn cell_font(bold: bool, italic: bool) -> Font {
    let mut f = font(crate::settings::terminal_font());
    f.features = ligature_features(false);
    f.weight = match bold {
        false => FontWeight::NORMAL,
        // The system makes its own monospace bold with the next weight it has.
        true if f.family.starts_with('.') => FontWeight::SEMIBOLD,
        true => FontWeight::BOLD,
    };
    f.style = if italic { FontStyle::Italic } else { FontStyle::Normal };
    f
}

// JetBrains Mono joins punctuation, so ordinary ASCII output can keep using the ligatures-off font.
pub(super) fn needs_ligatures(text: &str, font: &Font) -> bool {
    font.family.as_ref() != crate::settings::DEFAULT_FONT
        || !text.is_ascii()
        || text.as_bytes().windows(2).any(|pair| pair[0].is_ascii_punctuation() && pair[1].is_ascii_punctuation())
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CellMetrics {
    pub(super) size: Size<Pixels>,
    pub(super) baseline: Pixels,
    pub(super) underline: Pixels,
    pub(super) underline_thickness: Pixels,
    pub(super) strike: Pixels,
    pub(super) strike_thickness: Pixels,
    /// A light line of the box drawing characters.
    pub(super) box_line: Pixels,
}

pub(super) fn cell_metrics(window: &Window) -> CellMetrics {
    let ts = window.text_system();
    let id = ts.resolve_font(&cell_font(false, false));
    let (fs, scale) = (crate::settings::font_size(), window.scale_factor());
    // Asked for on every frame; changes with the font, size or scale.
    thread_local!(static LAST: Cell<Option<((FontId, u32, u32), CellMetrics)>> = const { Cell::new(None) });
    let key = (id, fs.to_bits(), scale.to_bits());
    if let Some((_, metrics)) = LAST.get().filter(|(last, _)| *last == key) {
        return metrics;
    }
    let metrics = font_cell_metrics(ts, id, fs, scale);
    LAST.set(Some((key, metrics)));
    metrics
}

/// The cell and its lines as the terminals of today have them: a W wide, and on the Mac as high as the font asks for, in whole points
/// (SwiftTerm); on Windows a tenth higher than its letters, which stand in the middle, in whole pixels (xterm.js).
fn font_cell_metrics(ts: &WindowTextSystem, id: FontId, fs: f32, scale: f32) -> CellMetrics {
    let m = ts.font_metrics(id);
    let unit = fs / m.units_per_em.max(1) as f32;
    let (ascent, descent, gap) = (m.ascent * unit, -m.descent * unit, m.line_gap * unit);
    let wide = ts.advance(id, px(fs), 'W').map_or(fs * 0.6, |s| f32::from(s.width));
    if cfg!(windows) {
        let letters = ((ascent.round() + descent.round()) * scale).ceil();
        let height = (letters * 1.1).floor();
        let top = ((height - letters) / 2.0).round();
        let (line, strike) = ((fs * scale / 15.0).floor().max(1.0), (fs * scale / 10.0).floor().max(1.0));
        let pixels = |v: f32| px(v / scale);
        return CellMetrics {
            size: size(pixels((wide * scale).floor().max(1.0)), pixels(height.max(1.0))),
            baseline: pixels(top + letters - (descent * scale).round()),
            underline: pixels(top + letters - (line / 2.0).ceil()),
            underline_thickness: pixels(line),
            strike: pixels(top + (letters / 2.0).floor() - (strike / 2.0).ceil()),
            strike_thickness: pixels(strike),
            box_line: px(1.0),
        };
    }
    let height = (ascent + descent + gap).ceil().max(1.0);
    let baseline = height - (descent + gap).ceil();
    let thickness = m.underline_thickness * unit;
    let line = ((thickness * scale).round() / scale).max(0.5);
    CellMetrics {
        size: size(px(((wide * scale).round() / scale).max(1.0)), px(height)),
        baseline: px(baseline),
        underline: px(baseline - m.underline_position * unit - line / 2.0),
        underline_thickness: px(line),
        strike: px(baseline - (m.x_height * unit + line) / 2.0 - line / 2.0),
        strike_thickness: px(line),
        box_line: px((thickness * 1.35 * scale).round().max(scale.round()) / scale),
    }
}

pub fn cell_size(window: &Window) -> Size<Pixels> {
    cell_metrics(window).size
}

/// Text with its baseline on the cell's.
pub(super) fn paint_cell_text(line: &ShapedLine, origin: Point<Pixels>, metrics: CellMetrics, window: &mut Window, cx: &mut App) {
    let origin = origin + point(px(0.0), metrics.baseline - line.baseline(metrics.size.height, window.scale_factor()));
    let _ = line.paint(origin, metrics.size.height, TextAlign::Left, None, window, cx);
}

/// A cell's text in one of the computer's other fonts, for the Mac to fit: a letter wider than its cell is made smaller, and one that
/// takes two stands in the middle of them (SwiftTerm). Its size, and how far it moves right. xterm.js leaves them as they are.
pub(super) fn fitted(c: &vt::Cell, font: &Font, width: Pixels, ts: &gpui::WindowTextSystem) -> Option<(Pixels, Pixels)> {
    if cfg!(windows) || c.text.is_ascii() {
        return None;
    }
    let first = c.text.chars().next()?;
    let size = px(crate::settings::font_size());
    if !c.wide && ts.advance(ts.resolve_font(font), size, first).is_ok() {
        return None;
    }
    let room = if c.wide { width * 2.0 } else { width };
    let run = TextRun { len: c.text.len(), font: font.clone(), ..Default::default() };
    let own = ts.shape_line(c.text.clone().into(), size, &[run], None).width();
    let part = (f32::from(room) / f32::from(own).max(1.0)).min(1.0);
    (c.wide || part < 1.0).then(|| (size * part, if c.wide { (room - own * part) / 2.0 } else { px(0.0) }))
}

/// The Mac's fonts have a coloured picture for a sign that is meant as text (✳, ☀) unless they are told so.
pub(super) fn as_text(text: &str) -> std::borrow::Cow<'_, str> {
    static SIGN: std::sync::LazyLock<fancy_regex::Regex> =
        std::sync::LazyLock::new(|| fancy_regex::Regex::new(r"^[\p{Emoji}--\p{Emoji_Presentation}]$").expect("signs' pattern"));
    if cfg!(target_os = "macos") && text.chars().next().is_some_and(|c| c > '\u{ff}') && SIGN.is_match(text).unwrap_or(false) {
        format!("{text}\u{fe0e}").into()
    } else {
        text.into()
    }
}
