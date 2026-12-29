//! A block's text shaped for the screen: what is shown (secrets as dots, the brackets of a link out of sight), where each
//! letter of the real text lands, and how tall the block is. Positions outside this file are the note's own: UTF-16 units
//! of the real text; here they become byte offsets of the shown text.

use super::moves::prev;
use super::Geom;
use gpui::*;
use orbiterm_notes::document::Block;
use orbiterm_notes::markdown::{links_in, Link};
use orbiterm_notes::secrets::{self, Run};
use orbiterm_notes::util::{byte_of, u16_of};
use smallvec::SmallVec;
use std::hash::{Hash, Hasher};

/// The dot a hidden letter is drawn as.
const DOT: char = '•';

/// One stretch of the real text that is shown as something else: dots (a letter each) or nothing (a link's brackets).
#[derive(Clone, Debug)]
struct Rep {
    rs: usize,
    re: usize,
    ds: usize,
    de: usize,
    per_char: bool,
}

#[derive(Default, Clone, Debug)]
pub struct Mapping {
    reps: Vec<Rep>,
}

impl Mapping {
    /// The shown byte of a real byte.
    pub fn to_shown(&self, real: &str, at: usize) -> usize {
        let mut shift: isize = 0;
        for r in &self.reps {
            if at >= r.re {
                shift = r.de as isize - r.re as isize;
                continue;
            }
            if at <= r.rs {
                break;
            }
            return if r.per_char { r.ds + real[r.rs..at].chars().count() * DOT.len_utf8() } else { r.ds };
        }
        (at as isize + shift).max(0) as usize
    }

    /// The real byte of a shown byte (the start of what it stands for when it is inside a replaced stretch).
    pub fn to_real(&self, real: &str, at: usize) -> usize {
        let mut shift: isize = 0;
        for r in &self.reps {
            if at >= r.de {
                shift = r.re as isize - r.de as isize;
                continue;
            }
            if at <= r.ds {
                break;
            }
            if r.per_char {
                let k = (at - r.ds) / DOT.len_utf8();
                return r.rs + real[r.rs..r.re].char_indices().nth(k).map_or(r.re - r.rs, |(i, _)| i);
            }
            return r.rs;
        }
        ((at as isize) + shift).clamp(0, real.len() as isize) as usize
    }
}

/// A look laid over a stretch of the shown text.
#[derive(Clone, Copy)]
struct Patch {
    s: usize,
    e: usize,
    color: Option<Hsla>,
    line: Line,
    bg: Option<Hsla>,
}

#[derive(Clone, Copy, PartialEq)]
enum Line {
    None,
    Link,
    /// Under the dots of something hidden by hand.
    Hidden,
}

/// What a block needs to be shaped, besides its own text.
pub struct Look<'a> {
    pub width: f32,
    pub font_px: f32,
    pub line_h: f32,
    pub color: Hsla,
    pub bold: bool,
    pub mono: bool,
    /// The selection's part in this block while it is written in (UTF-16; a caret is `(at, at)`): the secrets it touches show
    /// as they are written, and so does the named link the caret is in.
    pub open: Option<(usize, usize)>,
    /// Drawn through: a to-do that is done.
    pub done: bool,
    /// Find matches, in UTF-16 units; the one picked is the second.
    pub found: &'a [(usize, usize)],
    pub found_now: Option<usize>,
}

pub struct Shaped {
    pub key: u64,
    pub shown: SharedString,
    pub map: Mapping,
    pub lines: SmallVec<[WrappedLine; 1]>,
    /// Where each hard line starts in the shown text, and where it is from the text's top.
    pub starts: Vec<usize>,
    pub ys: Vec<f32>,
    pub line_h: f32,
    pub height: f32,
    /// The rows the text is broken into, hard lines and soft wraps alike: (y, shown byte start, shown byte end).
    pub rows: Vec<(f32, usize, usize)>,
    pub masks: Vec<Run>,
    pub links: Vec<Link>,
}

pub fn key_of(b: &Block, look: &Look, geom: &Geom) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (&b.text, &b.kind, &b.hide, &b.show, look.done).hash(&mut h);
    for v in [look.width, look.font_px, geom.x] {
        ((v * 4.0) as i64).hash(&mut h);
    }
    let accent = crate::c("accent");
    for c in [look.color, accent] {
        for v in [c.h, c.s, c.l, c.a] {
            v.to_bits().hash(&mut h);
        }
    }
    (look.found, look.found_now).hash(&mut h);
    // What is open decides the look, not where in it the caret is.
    if let Some(at) = look.open {
        let m = secrets::masks(&b.text, &b.hide, &b.show);
        for (i, _) in m.iter().enumerate().filter(|(_, x)| opens(x, at)) {
            i.hash(&mut h);
        }
        if at.0 == at.1 && b.kind != "code" {
            links_in(&b.text, &m).iter().position(|k| in_link(k, at.0)).hash(&mut h);
        }
    }
    h.finish()
}

/// A secret the notes found shows while the selection touches it; one hidden by hand never does.
fn opens(m: &Run, (a, z): (usize, usize)) -> bool {
    !m.man && a <= m.e && z >= m.s
}

fn in_link(k: &Link, at: usize) -> bool {
    k.md && at >= k.s && at <= k.e
}

impl Shaped {
    pub fn build(window: &mut Window, b: &Block, look: &Look, key: u64, family: &SharedString) -> Shaped {
        let real = b.text.as_str();
        let masks = secrets::masks(real, &b.hide, &b.show);
        // Code shows its addresses as text.
        let links = if b.kind == "code" { Vec::new() } else { links_in(real, &masks) };
        let open_link = look.open.filter(|(a, z)| a == z).and_then(|(c, _)| links.iter().position(|k| in_link(k, c)));
        // The shown text: reps in order of position.
        let mut cuts: Vec<(usize, usize, Option<&'static str>, bool)> = Vec::new();
        for m in &masks {
            if look.open.is_some_and(|at| opens(m, at)) {
                continue;
            }
            cuts.push((byte_of(real, m.s), byte_of(real, m.e), None, true));
        }
        for (i, k) in links.iter().enumerate() {
            if !k.md || Some(i) == open_link {
                continue;
            }
            let (s, ts, te, e) = (byte_of(real, k.s), byte_of(real, k.ts), byte_of(real, k.te), byte_of(real, k.e));
            cuts.push((s, ts, Some(""), false));
            cuts.push((te, e, Some(""), false));
        }
        cuts.sort_by_key(|c| c.0);
        let mut shown = String::with_capacity(real.len());
        let mut reps: Vec<Rep> = Vec::new();
        let mut at = 0;
        for (s, e, _, per) in cuts {
            if s < at || e <= s {
                continue;
            }
            shown.push_str(&real[at..s]);
            let ds = shown.len();
            if per {
                shown.extend(real[s..e].chars().map(|c| if c == '\n' { '\n' } else { DOT }));
            }
            // A newline inside dots stays one, and is not a dot: keep the map per letter only when there is none.
            let per_char = per && !real[s..e].contains('\n');
            reps.push(Rep { rs: s, re: e, ds, de: shown.len(), per_char });
            at = e;
        }
        shown.push_str(&real[at..]);
        let map = Mapping { reps };

        // The looks: links, hand-hidden dots, find matches.
        let mut patches: Vec<Patch> = Vec::new();
        let accent = crate::c("accent");
        for (i, k) in links.iter().enumerate() {
            let (s, e) = if k.md { (k.ts, k.te) } else { (k.s, k.e) };
            let shown_at = |at: usize| map.to_shown(real, byte_of(real, at));
            if Some(i) == open_link {
                // The brackets and the address, seen while the caret is in them.
                for (a, z) in [(k.s, k.ts), (k.te, k.e)] {
                    patches.push(Patch { s: shown_at(a), e: shown_at(z), color: Some(crate::c("dim")), line: Line::None, bg: None });
                }
            }
            if e > s {
                patches.push(Patch { s: shown_at(s), e: shown_at(e), color: Some(accent), line: Line::Link, bg: None });
            }
        }
        for m in masks.iter().filter(|m| m.man) {
            let (s, e) = (map.to_shown(real, byte_of(real, m.s)), map.to_shown(real, byte_of(real, m.e)));
            patches.push(Patch { s, e, color: None, line: Line::Hidden, bg: None });
        }
        for (i, (a, z)) in look.found.iter().enumerate() {
            let (s, e) = (map.to_shown(real, byte_of(real, *a)), map.to_shown(real, byte_of(real, *z)));
            let now = look.found_now == Some(i);
            patches.push(Patch { s, e, color: None, line: Line::None, bg: Some(if now { crate::ca("accent", 0.55) } else { crate::ca("accent", 0.28) }) });
        }

        let mut base = Font { family: family.clone(), features: Default::default(), fallbacks: None, weight: FontWeight::NORMAL, style: FontStyle::Normal };
        if look.bold {
            base.weight = FontWeight::SEMIBOLD;
        }
        let mut points: Vec<usize> = vec![0, shown.len()];
        for p in &patches {
            points.push(p.s.min(shown.len()));
            points.push(p.e.min(shown.len()));
        }
        points.sort_unstable();
        points.dedup();
        let mut runs: Vec<TextRun> = Vec::new();
        for w in points.windows(2) {
            let (s, e) = (w[0], w[1]);
            if e <= s {
                continue;
            }
            let mut run = TextRun { len: e - s, font: base.clone(), color: look.color, background_color: None, underline: None, strikethrough: look.done.then(|| StrikethroughStyle { thickness: px(1.0), color: None }) };
            for p in patches.iter().filter(|p| p.s <= s && p.e >= e) {
                if let Some(c) = p.color {
                    run.color = c.opacity(look.color.a);
                }
                if p.line != Line::None {
                    let k = if p.line == Line::Link { 0.5 } else { 0.55 };
                    run.underline = Some(UnderlineStyle { thickness: px(1.0), color: Some(crate::ca("accent", k * look.color.a)), wavy: false });
                }
                if p.bg.is_some() {
                    run.background_color = p.bg;
                }
            }
            runs.push(run);
        }
        if runs.is_empty() {
            runs.push(TextRun { len: 0, font: base, color: look.color, background_color: None, underline: None, strikethrough: None });
        }
        let shared: SharedString = shown.clone().into();
        let lines = window
            .text_system()
            .shape_text(shared.clone(), px(look.font_px), &runs, Some(px(look.width.max(20.0))), None)
            .unwrap_or_default();
        let mut starts = Vec::with_capacity(lines.len());
        let mut ys = Vec::with_capacity(lines.len());
        let (mut at, mut y) = (0usize, 0f32);
        for l in &lines {
            starts.push(at);
            ys.push(y);
            at += l.len() + 1;
            y += f32::from(l.size(px(look.line_h)).height);
        }
        let height = y.max(look.line_h);
        let rows = rows_of(&lines, &starts, &ys, look.line_h);
        Shaped { key, shown: shared, map, lines, starts, ys, line_h: look.line_h, height, rows, masks, links }
    }

    fn line_of(&self, at: usize) -> usize {
        self.starts.partition_point(|s| *s <= at).saturating_sub(1)
    }

    /// Where the letter at `at16` (UTF-16, real text) is, from the text's own top left.
    pub fn point_for(&self, real: &str, at16: usize) -> (f32, f32) {
        let shown = self.map.to_shown(real, byte_of(real, at16));
        let shown = shown.min(self.shown.len());
        // The place where a row wraps is the lower row's start.
        let row = self.rows.partition_point(|r| r.1 <= shown).saturating_sub(1);
        let Some(&(y, from, _)) = self.rows.get(row) else { return (0.0, 0.0) };
        (self.along(from, shown), y)
    }

    /// How far along the row that starts at `from` the letter at `at` is. Spaces hang over a full row's end: among them it is
    /// at the end.
    fn along(&self, from: usize, at: usize) -> f32 {
        let li = self.line_of(from);
        let Some(line) = self.lines.get(li) else { return 0.0 };
        let x = |i: usize| line.unwrapped_layout.x_for_index(i - self.starts[li]);
        let along = x(at) - x(from);
        f32::from(line.wrap_width.map_or(along, |room| along.min(room)))
    }

    /// The letter at a point from the text's top left, in UTF-16 units of the real text.
    pub fn index_at(&self, real: &str, x: f32, y: f32) -> usize {
        let mut li = self.ys.partition_point(|v| *v <= y).saturating_sub(1);
        li = li.min(self.lines.len().saturating_sub(1));
        let Some(line) = self.lines.get(li) else { return 0 };
        let p = point(px(x), px((y - self.ys[li]).max(0.0)));
        let i = match line.closest_index_for_position(p, px(self.line_h)) {
            Ok(i) | Err(i) => i,
        };
        let shown = (self.starts[li] + i).min(self.shown.len());
        let at = u16_of(real, self.map.to_real(real, shown));
        // Past the end of a row that wraps: in front of its last letter, a space as a rule. The place after it is the next row's.
        let below = self.rows.partition_point(|r| r.0 <= y);
        let wraps = below > 0 && self.rows.get(below).is_some_and(|r| r.1 == shown && self.rows[below - 1].2 == shown);
        if wraps { prev(real, at) } else { at }
    }

    /// The row a place is on: the caret of a place where a line wraps is drawn at the start of the lower row.
    pub fn row_of(&self, real: &str, at16: usize) -> usize {
        let (_, y) = self.point_for(real, at16);
        self.rows.iter().rposition(|r| r.0 <= y + self.line_h * 0.5).unwrap_or(0)
    }

    /// The pieces of a selection from `a16` to `b16` to paint: (x, y, width), a row each.
    pub fn span_rects(&self, real: &str, a16: usize, b16: usize) -> Vec<(f32, f32, f32)> {
        let a = self.map.to_shown(real, byte_of(real, a16));
        let b = self.map.to_shown(real, byte_of(real, b16));
        let mut out = Vec::new();
        for &(y, rs, re) in &self.rows {
            let (s, e) = (a.max(rs), b.min(re));
            let last = re == self.shown.len() || self.shown.as_bytes().get(re) == Some(&b'\n');
            // The line break is part of the selection when it goes on past this row's end.
            let breaks = last && b > re && a <= re;
            if e <= s && !breaks {
                continue;
            }
            if s > e {
                continue;
            }
            // Along the row, not by place: a row's end is the next one's start where a line wraps.
            let (x0, mut x1) = (self.along(rs, s), self.along(rs, e));
            if breaks {
                x1 += self.line_h * 0.35;
            }
            out.push((x0, y, (x1 - x0).max(0.0)));
        }
        out
    }
}

fn rows_of(lines: &[WrappedLine], starts: &[usize], ys: &[f32], line_h: f32) -> Vec<(f32, usize, usize)> {
    let mut out = Vec::new();
    for (li, l) in lines.iter().enumerate() {
        let mut at = vec![0usize];
        for w in l.wrap_boundaries() {
            if let Some(g) = l.unwrapped_layout.runs.get(w.run_ix).and_then(|r| r.glyphs.get(w.glyph_ix)) {
                at.push(g.index);
            }
        }
        for (ri, s) in at.iter().enumerate() {
            let e = at.get(ri + 1).copied().unwrap_or(l.len());
            out.push((ys[li] + ri as f32 * line_h, starts[li] + s, starts[li] + e));
        }
    }
    out
}
