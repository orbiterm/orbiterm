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

/// What stands for a hidden letter: WebKit's `-webkit-text-security: disc` takes the password dot of the Mac's own font.
const DOT: char = if cfg!(target_os = "macos") { '\u{f79a}' } else { '\u{2022}' };
/// In a font without it.
const PLAIN_DOT: char = '\u{2022}';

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
}

#[derive(Clone, Copy, PartialEq)]
enum Line {
    None,
    Link,
    /// Under the dots of something hidden by hand.
    Hidden,
}

/// What a block needs to be shaped, besides its own text.
pub struct Look {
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
    (&b.text, &b.kind, &b.hide, &b.show, look.done, look.open.is_some()).hash(&mut h);
    for v in [look.width, look.font_px, geom.x] {
        ((v * 4.0) as i64).hash(&mut h);
    }
    let accent = crate::c("accent");
    for c in [look.color, accent] {
        for v in [c.h, c.s, c.l, c.a] {
            v.to_bits().hash(&mut h);
        }
    }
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

/// How much of a long address stands before its "…" where it is wider than a line: it is written whole only while its block is
/// written in.
fn fits(window: &mut Window, address: &str, font: &Font, look: &Look) -> Option<usize> {
    // (No letter is wider than the text is high.)
    if address.len() as f32 * look.font_px <= look.width {
        return None;
    }
    let line = |s: &str| {
        let run = TextRun { len: s.len(), font: font.clone(), color: look.color, background_color: None, underline: None, strikethrough: None };
        window.text_system().shape_line(s.to_owned().into(), px(look.font_px), &[run], None)
    };
    let whole = line(address);
    if f32::from(whole.width()) <= look.width {
        return None;
    }
    let room = px(look.width) - line("\u{2026}").width();
    whole.index_for_x(room)
}

/// A stretch of the real text that is shown as something else: `with`, or a dot for each letter.
struct Cut {
    s: usize,
    e: usize,
    with: &'static str,
    dots: bool,
}

/// What isn't shown as it is written: the secrets, a link's brackets, the end of an address too long for a line. `breaks` are the
/// places a line is begun at.
fn cuts_of(real: &str, masks: &[Run], links: &[Link], open_link: Option<usize>, look: &Look, breaks: &[usize], mut fits: impl FnMut(&str) -> Option<usize>) -> Vec<Cut> {
    let mut cuts: Vec<Cut> = breaks.iter().map(|at| Cut { s: *at, e: *at, with: "\n", dots: false }).collect();
    let closed = masks.iter().filter(|m| !look.open.is_some_and(|at| opens(m, at)));
    cuts.extend(closed.map(|m| Cut { s: byte_of(real, m.s), e: byte_of(real, m.e), with: "", dots: true }));
    for (i, k) in links.iter().enumerate() {
        let (s, e) = (byte_of(real, k.s), byte_of(real, k.e));
        if k.md && Some(i) != open_link {
            cuts.push(Cut { s, e: byte_of(real, k.ts), with: "", dots: false });
            cuts.push(Cut { s: byte_of(real, k.te), e, with: "", dots: false });
        } else if !k.md
            && look.open.is_none()
            && let Some(n) = fits(&real[s..e]) {
                cuts.push(Cut { s: s + n, e, with: "\u{2026}", dots: false });
            }
    }
    cuts.sort_by_key(|c| c.s);
    cuts
}

fn shown_of(real: &str, cuts: &[Cut], mono: bool) -> (String, Mapping) {
    let mut shown = String::with_capacity(real.len());
    let mut reps: Vec<Rep> = Vec::new();
    let mut at = 0;
    for c in cuts {
        if c.s < at || c.e < c.s || c.e == c.s && c.with.is_empty() {
            continue;
        }
        shown.push_str(&real[at..c.s]);
        let ds = shown.len();
        shown.push_str(c.with);
        if c.dots {
            shown.extend(real[c.s..c.e].chars().map(|c| if c == '\n' { '\n' } else if mono { PLAIN_DOT } else { DOT }));
        }
        // A newline inside dots stays one, and is not a dot: keep the map per letter only when there is none.
        let per_char = c.dots && !real[c.s..c.e].contains('\n');
        reps.push(Rep { rs: c.s, re: c.e, ds, de: shown.len(), per_char });
        at = c.e;
    }
    shown.push_str(&real[at..]);
    (shown, Mapping { reps })
}

/// The looks: links, hand-hidden dots.
fn patches_of(real: &str, masks: &[Run], links: &[Link], open_link: Option<usize>, map: &Mapping) -> Vec<Patch> {
    let shown_at = |at: usize| map.to_shown(real, byte_of(real, at));
    let mut patches: Vec<Patch> = Vec::new();
    for (i, k) in links.iter().enumerate() {
        let (s, e) = if k.md { (k.ts, k.te) } else { (k.s, k.e) };
        if Some(i) == open_link {
            // The brackets and the address, seen while the caret is in them.
            for (a, z) in [(k.s, k.ts), (k.te, k.e)] {
                patches.push(Patch { s: shown_at(a), e: shown_at(z), color: Some(crate::c("dim")), line: Line::None });
            }
        }
        if e > s {
            patches.push(Patch { s: shown_at(s), e: shown_at(e), color: Some(crate::c("accent")), line: Line::Link });
        }
    }
    patches.extend(masks.iter().filter(|m| m.man).map(|m| Patch { s: shown_at(m.s), e: shown_at(m.e), color: None, line: Line::Hidden }));
    patches
}

fn runs_of(len: usize, patches: &[Patch], font: &Font, look: &Look) -> Vec<TextRun> {
    let plain = |len: usize| TextRun { len, font: font.clone(), color: look.color, background_color: None, underline: None, strikethrough: look.done.then(|| StrikethroughStyle { thickness: px(1.0), color: None }) };
    let mut points: Vec<usize> = vec![0, len];
    points.extend(patches.iter().flat_map(|p| [p.s.min(len), p.e.min(len)]));
    points.sort_unstable();
    points.dedup();
    let mut runs: Vec<TextRun> = Vec::new();
    for w in points.windows(2) {
        let (s, e) = (w[0], w[1]);
        let mut run = plain(e - s);
        for p in patches.iter().filter(|p| p.s <= s && p.e >= e) {
            if let Some(c) = p.color {
                run.color = c.opacity(look.color.a);
            }
            if p.line != Line::None {
                let k = if p.line == Line::Link { 0.5 } else { 0.55 };
                run.underline = Some(UnderlineStyle { thickness: px(1.0), color: Some(crate::ca("accent", k * look.color.a)), wavy: false });
            }
        }
        runs.push(run);
    }
    if runs.is_empty() {
        runs.push(plain(0));
    }
    runs
}

impl Shaped {
    pub fn build(window: &mut Window, b: &Block, look: &Look, key: u64, family: &SharedString) -> Shaped {
        let mut breaks: Vec<usize> = Vec::new();
        loop {
            let s = Self::lay(window, b, look, key, family, &breaks);
            // An address isn't broken over lines while nobody writes in its block: it goes to the next one whole.
            match s.broken_address(&b.text).filter(|at| look.open.is_none() && !breaks.contains(at)) {
                Some(at) => breaks.push(at),
                None => return s,
            }
        }
    }

    /// Where the first address begins that goes on in another row (a byte of the real text).
    fn broken_address(&self, real: &str) -> Option<usize> {
        self.links.iter().filter(|k| !k.md).find_map(|k| {
            let from = byte_of(real, k.s);
            let (a, z) = (self.map.to_shown(real, from), self.map.to_shown(real, byte_of(real, k.e)));
            self.rows.iter().any(|r| a > r.1 && a < r.2 && z > r.2).then_some(from)
        })
    }

    fn lay(window: &mut Window, b: &Block, look: &Look, key: u64, family: &SharedString, breaks: &[usize]) -> Shaped {
        let real = b.text.as_str();
        let masks = secrets::masks(real, &b.hide, &b.show);
        // Code shows its addresses as text.
        let links = if b.kind == "code" { Vec::new() } else { links_in(real, &masks) };
        let open_link = look.open.filter(|(a, z)| a == z).and_then(|(c, _)| links.iter().position(|k| in_link(k, c)));
        let mut font = Font { family: family.clone(), features: Default::default(), fallbacks: None, weight: FontWeight::NORMAL, style: FontStyle::Normal };
        if look.bold {
            font.weight = FontWeight::SEMIBOLD;
        }
        let cuts = cuts_of(real, &masks, &links, open_link, look, breaks, |address| fits(window, address, &font, look));
        let (shown, map) = shown_of(real, &cuts, look.mono);
        let runs = runs_of(shown.len(), &patches_of(real, &masks, &links, open_link, &map), &font, look);
        let shown: SharedString = shown.into();
        let lines = window
            .text_system()
            .shape_text(shown.clone(), px(look.font_px), &runs, Some(px(look.width.max(20.0))), None)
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
        Shaped { key, shown, map, lines, starts, ys, line_h: look.line_h, height, rows, masks, links }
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
