//! What a session and its subagents are on a map cut into cells: a box of characters, or a filled badge with a letter in it.
use super::{IconSession, ICON_SIZE};
use crate::parts::util::{Fonts, Rgb8, hex8, paint8};
use orbiterm_gpu::canvas::{Align, Baseline, Canvas, Paint};

/// Dark words on a filled badge.
const INK: Rgb8 = [17, 13, 24];
/// A subagent's mark at work, done and asleep, and its colour.
pub const MARKS: [(&str, u32); 3] = [("*", 0xb98aff), ("v", 0x3dffa8), ("=", 0x8f7bc4)];

type Words = Vec<(String, Paint)>;

/// Lines of characters into the middle of a square canvas, `back` under them all.
fn lines(x: &mut Canvas, fonts: &Fonts, all: &[Words], px: f32, back: Paint) {
    let size = x.width as f32;
    x.set_font(&fonts.bold, px);
    let (cw, ch) = (x.measure_text("M"), px * 1.18);
    let cols = all.iter().map(|l| l.iter().map(|w| w.0.chars().count()).sum::<usize>()).max().unwrap_or(0) as f32;
    let rows = all.len() as f32;
    let (left, top) = ((size - cols * cw) / 2.0, (size - rows * ch) / 2.0);
    x.set_fill(back);
    x.fill_rect(left + cw * 0.4, top + ch * 0.4, (cols - 0.8) * cw, (rows - 0.8) * ch);
    x.set_text_align(Align::Left);
    x.set_text_baseline(Baseline::Middle);
    for (i, line) in all.iter().enumerate() {
        let mut at = left;
        for (words, color) in line {
            x.set_fill(color.clone());
            let y = top + (i as f32 + 0.5) * ch;
            if words.chars().all(|c| fonts.bold.has_glyph(c)) {
                x.fill_text(words, at, y);
                at += words.chars().count() as f32 * cw;
                continue;
            }
            // what another font writes (an emoji) has a width of its own: each in its cell
            for c in words.chars() {
                x.fill_text(c.encode_utf8(&mut [0; 4]), at, y);
                at += cw;
            }
        }
    }
}

/// A session as a box: its name, its state, how full its context is.
pub fn boxed(x: &mut Canvas, fonts: &Fonts, s: &IconSession, label: &str, full: f32, back: Paint) {
    const WIDE: usize = 11;
    let state = || paint8(s.color, 1.0);
    let edge = |a: &str, b: &str| vec![(format!("{a}{}{b}", "─".repeat(WIDE + 2)), state())];
    let row = |inside: Words| [vec![("│".to_owned(), state())], inside, vec![("│".to_owned(), state())]].concat();
    let fit = |t: &str| format!(" {:<WIDE$} ", t.chars().take(WIDE).collect::<String>());
    let on = (full * WIDE as f32).round() as usize;
    let all = [
        edge("┌", "┐"),
        row(vec![(fit(&s.name), paint8(hex8(0xfff8f0), 1.0))]),
        row(vec![(fit(label), state())]),
        row(vec![(format!(" {}", "█".repeat(on)), paint8(s.ctx_color, 1.0)), (format!("{} ", "░".repeat(WIDE - on)), paint8(s.hue, 0.7))]),
        edge("└", "┘"),
    ];
    lines(x, fonts, &all, 27.0, back);
}

/// A session as a filled square in its state's colour with the name's first letter in it, the name and the state under it,
/// like a coin on a trading desk. How full its context is shows as the square's own level: the part it has left is darker.
/// One that wants you stands in brackets.
pub fn badge(x: &mut Canvas, fonts: &Fonts, s: &IconSession, label: &str, full: f32, back: Paint) {
    const SIDE: f32 = 92.0;
    const TOP: f32 = 34.0;
    let m = ICON_SIZE as f32 / 2.0;
    let left = m - SIDE / 2.0;
    let empty = (SIDE * (1.0 - full)).round();
    x.set_fill(paint8(s.color, 1.0));
    x.fill_rect(left, TOP, SIDE, SIDE);
    x.set_fill(Paint::Color(INK, 0.3));
    x.fill_rect(left, TOP, SIDE, empty);
    if full > 0.0 {
        x.set_fill(paint8(s.ctx_color, 1.0));
        x.fill_rect(left - 14.0, TOP + empty, 7.0, (SIDE * full).round());
    }
    x.set_fill(Paint::Color([255; 3], 0.16));
    x.fill_rect(left - 14.0, TOP, 7.0, empty);
    x.set_text_align(Align::Center);
    x.set_text_baseline(Baseline::Middle);
    x.set_font(&fonts.bold, 62.0);
    x.set_fill(Paint::Color(INK, 1.0));
    let letter = s.name.chars().find(|c| c.is_alphanumeric()).map_or("?".to_owned(), |c| c.to_uppercase().collect());
    x.fill_text(&letter, m, TOP + SIDE / 2.0 + 4.0);
    if s.calls {
        x.set_stroke(paint8(s.color, 1.0));
        x.set_line_width(6.0);
        for d in [-1.0, 1.0] {
            let (near, far) = (m + d * (SIDE / 2.0 + 20.0), m + d * (SIDE / 2.0 + 32.0));
            x.begin_path();
            x.move_to(near, TOP - 8.0);
            x.line_to(far, TOP - 8.0);
            x.line_to(far, TOP + SIDE + 8.0);
            x.line_to(near, TOP + SIDE + 8.0);
            x.stroke();
        }
    }
    let mut line = |text: &str, px: f32, y: f32, ink: Paint| {
        x.set_font(&fonts.bold, px);
        let w = x.measure_text(text) + 14.0;
        x.set_fill(back.clone());
        x.fill_rect(m - w / 2.0, y - px * 0.62, w, px * 1.24);
        x.set_fill(ink);
        x.fill_text(text, m, y + 1.0);
    };
    line(&s.name, 31.0, TOP + SIDE + 28.0, Paint::Color([255; 3], 1.0));
    let label = if s.ctx_max > 0.0 { format!("{label} {}%", (full * 100.0).round()) } else { label.to_owned() };
    line(&label, 23.0, TOP + SIDE + 60.0, paint8(s.color, 1.0));
}

/// A subagent as a small box round its mark.
pub fn small_box(fonts: &Fonts, mark: &str, color: Rgb8, back: Paint) -> Canvas {
    let mut x = Canvas::new(128, 128);
    let line = |t: String| vec![(t, paint8(color, 1.0))];
    lines(&mut x, fonts, &[line("┌─┐".into()), line(format!("│{mark}│")), line("└─┘".into())], 30.0, back);
    x
}

/// A subagent as a small filled square with its mark in it.
pub fn small_badge(fonts: &Fonts, mark: &str, color: Rgb8) -> Canvas {
    let mut x = Canvas::new(128, 128);
    x.set_fill(paint8(color, 1.0));
    x.fill_rect(40.0, 40.0, 48.0, 48.0);
    x.set_fill(Paint::Color(INK, 1.0));
    x.set_font(&fonts.bold, 40.0);
    x.set_text_align(Align::Center);
    x.set_text_baseline(Baseline::Middle);
    // the star hangs high in its line
    x.fill_text(mark, 64.0, if mark == "*" { 72.0 } else { 66.0 });
    x
}
