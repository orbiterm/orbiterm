//! Box drawing and block characters drawn as shapes that fit their cell
//! exactly, as Ghostty does. Font glyphs for these rarely span the whole
//! cell, so tables get gaps between rows and block art gets seams.

// Taken from Herdr (https://github.com/herdrdev/herdr-app, Apache-2.0, see vendor/LICENSE-HERDR) and changed for Orbiterm.

use gpui::{Bounds, Hsla, PathBuilder, Pixels, Window, fill, point, px, size};

/// Per direction (up, right, down, left): 0 none, 1 light, 2 heavy, 3 double.
fn lines(c: char) -> Option<[u8; 4]> {
    const LIGHT_HEAVY: &str = "\
        0101 0202 1010 2020 0101 0202 1010 2020 0101 0202 1010 2020 \
        0110 0210 0120 0220 0011 0012 0021 0022 1100 1200 2100 2200 \
        1001 1002 2001 2002 1110 1210 2110 1120 2120 2210 1220 2220 \
        1011 1012 2011 1021 2021 2012 1022 2022 0111 0112 0211 0212 \
        0121 0122 0221 0222 1101 1102 1201 1202 2101 2102 2201 2202 \
        1111 1112 1211 1212 2111 1121 2121 2112 2211 1122 1221 2212 \
        1222 2122 2221 2222 0101 0202 1010 2020";
    const DOUBLE: &str = "\
        0303 3030 0310 0130 0330 0013 0031 0033 1300 3100 3300 1003 \
        3001 3003 1310 3130 3330 1013 3031 3033 0313 0131 0333 1303 \
        3101 3303 1313 3131 3333 0110 0011 1001 1100";
    const SINGLES: &str = "0001 1000 0100 0010 0002 2000 0200 0020 0201 1020 0102 2010";
    let code = c as u32;
    let (table, base) = match code {
        0x2500..=0x254F => (LIGHT_HEAVY, 0x2500),
        0x2550..=0x2570 => (DOUBLE, 0x2550),
        0x2574..=0x257F => (SINGLES, 0x2574),
        _ => return None,
    };
    let word = table.split_whitespace().nth((code - base) as usize)?;
    let mut out = [0u8; 4];
    for (o, b) in out.iter_mut().zip(word.bytes()) {
        *o = b - b'0';
    }
    Some(out)
}

/// Rounded corners (╭╮╯╰): which way their two arms leave the center,
/// (right or left, down or up). Drawn as arcs, as Ghostty does.
fn arc(c: char) -> Option<(f32, f32)> {
    match c {
        '╭' => Some((1.0, 1.0)),
        '╮' => Some((-1.0, 1.0)),
        '╯' => Some((-1.0, -1.0)),
        '╰' => Some((1.0, -1.0)),
        _ => None,
    }
}

/// Dashed lines: (dashes per cell, heavy, horizontal), as Ghostty draws them.
fn dashes(c: char) -> Option<(u8, bool, bool)> {
    Some(match c {
        '┄' => (3, false, true),
        '┅' => (3, true, true),
        '┆' => (3, false, false),
        '┇' => (3, true, false),
        '┈' => (4, false, true),
        '┉' => (4, true, true),
        '┊' => (4, false, false),
        '┋' => (4, true, false),
        '╌' => (2, false, true),
        '╍' => (2, true, true),
        '╎' => (2, false, false),
        '╏' => (2, true, false),
        _ => return None,
    })
}

/// ╱ ╲ ╳: whether it rises, and whether it falls.
fn slants(c: char) -> Option<(bool, bool)> {
    match c {
        '╱' => Some((true, false)),
        '╲' => Some((false, true)),
        '╳' => Some((true, true)),
        _ => None,
    }
}

/// Rectangles in cell fractions (x0, y0, x1, y1) and an alpha, for block elements.
fn blocks(c: char) -> Option<(Vec<[f32; 4]>, f32)> {
    let e = 1.0 / 8.0;
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| [x0, y0, x1, y1];
    let quads = |ul: bool, ur: bool, ll: bool, lr: bool| {
        let mut v = Vec::new();
        if ul { v.push(r(0.0, 0.0, 0.5, 0.5)) }
        if ur { v.push(r(0.5, 0.0, 1.0, 0.5)) }
        if ll { v.push(r(0.0, 0.5, 0.5, 1.0)) }
        if lr { v.push(r(0.5, 0.5, 1.0, 1.0)) }
        v
    };
    Some(match c {
        '▀' => (vec![r(0.0, 0.0, 1.0, 0.5)], 1.0),
        '▁'..='█' => {
            let n = (c as u32 - '▁' as u32 + 1) as f32;
            (vec![r(0.0, 1.0 - n * e, 1.0, 1.0)], 1.0)
        }
        '▉'..='▏' => {
            let n = (8 - (c as u32 - '▉' as u32 + 1)) as f32;
            (vec![r(0.0, 0.0, n * e, 1.0)], 1.0)
        }
        '▐' => (vec![r(0.5, 0.0, 1.0, 1.0)], 1.0),
        '░' => (vec![r(0.0, 0.0, 1.0, 1.0)], 0.25),
        '▒' => (vec![r(0.0, 0.0, 1.0, 1.0)], 0.5),
        '▓' => (vec![r(0.0, 0.0, 1.0, 1.0)], 0.75),
        '▔' => (vec![r(0.0, 0.0, 1.0, e)], 1.0),
        '▕' => (vec![r(1.0 - e, 0.0, 1.0, 1.0)], 1.0),
        '▖' => (quads(false, false, true, false), 1.0),
        '▗' => (quads(false, false, false, true), 1.0),
        '▘' => (quads(true, false, false, false), 1.0),
        '▙' => (quads(true, false, true, true), 1.0),
        '▚' => (quads(true, false, false, true), 1.0),
        '▛' => (quads(true, true, true, false), 1.0),
        '▜' => (quads(true, true, false, true), 1.0),
        '▝' => (quads(false, true, false, false), 1.0),
        '▞' => (quads(false, true, true, false), 1.0),
        '▟' => (quads(false, true, true, true), 1.0),
        _ => return None,
    })
}

/// ⏺ (Claude Code marks every step with it): few of Windows' terminal fonts have it, and the fallback may draw nothing.
const RECORD: char = '\u{23FA}';

const BRANCH: std::ops::RangeInclusive<char> = '\u{F5D0}'..='\u{F60D}';

pub fn is_sprite(text: &str) -> bool {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => lines(c).is_some() || blocks(c).is_some() || slants(c).is_some() || ('\u{E0B0}'..='\u{E0BF}').contains(&c) || BRANCH.contains(&c) || (cfg!(windows) && c == RECORD),
        _ => false,
    }
}

/// Paints `text` (one sprite character) into `cell`, snapped to device pixels; `light` is how thick its light lines are.
pub fn paint(text: &str, cell: Bounds<Pixels>, light: Pixels, color: Hsla, window: &mut Window) {
    let Some(c) = text.chars().next() else { return };
    // Kitty branch drawing, in the order of Ghostty's sprite/draw/branch.zig.
    // A junction overlays ordinary box strokes in the same cell.
    const TURNS: [&str; 24] = [
        "╭", "╮", "╰", "╯", "│╰", "│╭", "╰╭", "│╯", "│╮", "╯╮",
        "╮─", "╭─", "╭╮", "╯─", "╰─", "╰╯", "│╯╰", "│╮╭",
        "─╮╯", "─╰╭", "│╯╭", "│╰╮", "─╯╭", "─╰╮",
    ];
    match c {
        '\u{F5D0}' => paint_part('─', cell, light, color, window),
        '\u{F5D1}' => paint_part('│', cell, light, color, window),
        '\u{F5D6}'..='\u{F5ED}' => {
            for part in TURNS[c as usize - 0xF5D6].chars() {
                paint_part(part, cell, light, color, window);
            }
        }
        _ => paint_part(c, cell, light, color, window),
    }
}

fn paint_part(c: char, cell: Bounds<Pixels>, light: Pixels, color: Hsla, window: &mut Window) {
    let pen = Pen::new(cell, light, color, window.scale_factor());
    let Pen { x, y, w, h, .. } = pen;
    let snap = |v| pen.snap(v);
    if c == RECORD {
        let d = snap((w * 0.62).min(h * 0.5));
        let (x0, y0) = (snap(x + (w - d) / 2.0), snap(y + (h - d) / 2.0));
        window.paint_quad(fill(Bounds::new(point(px(x0), px(y0)), size(px(d), px(d))), color).corner_radii(px(d / 2.0)));
        return;
    }
    if ('\u{E0B0}'..='\u{E0BF}').contains(&c) {
        powerline(c, (x, y, w, h), pen.light, color, window);
        return;
    }
    if let Some((rects, alpha)) = blocks(c) {
        let pen = Pen { color: Hsla { a: color.a * alpha, ..color }, ..pen };
        for [x0, y0, x1, y1] in rects {
            pen.rect(window, x + x0 * w, y + y0 * h, x + x1 * w, y + y1 * h);
        }
        return;
    }
    if matches!(c, '\u{F5D2}'..='\u{F5D5}' | '\u{F5EE}'..='\u{F60D}') {
        return pen.graph(c, window);
    }
    if let Some(toward) = arc(c) {
        return pen.corner(toward, window);
    }
    if let Some(ways) = slants(c) {
        return pen.slanted(ways, window);
    }
    if let Some(dashes) = dashes(c) {
        return pen.dashed(dashes, window);
    }
    if let Some(dirs) = lines(c) {
        pen.crossing(dirs, window);
    }
}

/// A heavy line, in light ones.
const HEAVY: f32 = if cfg!(windows) { 3.0 } else { 2.0 };

/// One cell to draw in: its place and size in points, its middle, the thickness of a light line and the colour.
#[derive(Clone, Copy)]
struct Pen {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scale: f32,
    light: f32,
    cx: f32,
    cy: f32,
    color: Hsla,
}

impl Pen {
    fn new(cell: Bounds<Pixels>, light: Pixels, color: Hsla, scale: f32) -> Pen {
        let (x, y, w, h) = (f32::from(cell.origin.x), f32::from(cell.origin.y), f32::from(cell.size.width), f32::from(cell.size.height));
        let light = f32::from(light);
        let mut pen = Pen { x, y, w, h, scale, light, cx: 0.0, cy: 0.0, color };
        // A line that can't lie in the middle lies a pixel to the left and up on the Mac, to the right and down on Windows.
        let middle = |from: f32, long: f32| {
            let free = (long * scale).round() - (light * scale).round();
            pen.snap(from) + (if cfg!(windows) { (free / 2.0).ceil() } else { (free / 2.0).floor() }) / scale + light / 2.0
        };
        (pen.cx, pen.cy) = (middle(x, w), middle(y, h));
        pen
    }

    fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }

    fn rect(&self, window: &mut Window, x0: f32, y0: f32, x1: f32, y1: f32) {
        let (x0, y0, x1, y1) = (self.snap(x0), self.snap(y0), self.snap(x1), self.snap(y1));
        if x1 > x0 && y1 > y0 {
            window.paint_quad(fill(Bounds::new(point(px(x0), px(y0)), size(px(x1 - x0), px(y1 - y0))), self.color));
        }
    }

    /// Center curves and nodes between the pixel-aligned edges of the solid arms.
    fn edges(&self, v: f32) -> (f32, f32) {
        (self.snap(v - self.light / 2.0), self.snap(v + self.light / 2.0))
    }

    /// A commit graph's fading line or node.
    fn graph(&self, c: char, window: &mut Window) {
        let Pen { x, y, w, h, cx, cy, color, .. } = *self;
        let snap = |v| self.snap(v);
        use gpui::{BorderStyle, linear_color_stop, linear_gradient, outline};

        let ((x0, x1), (y0, y1)) = (self.edges(cx), self.edges(cy));
        let (left, right, top, bottom) = (snap(x), snap(x + w), snap(y), snap(y + h));
        if c <= '\u{F5D5}' {
            let angle = [90., 270., 180., 0.][c as usize - 0xF5D2];
            let bounds = if c <= '\u{F5D3}' {
                Bounds::new(point(px(left), px(y0)), size(px(right - left), px(y1 - y0)))
            } else {
                Bounds::new(point(px(x0), px(top)), size(px(x1 - x0), px(bottom - top)))
            };
            let clear = Hsla { a: 0., ..color };
            window.paint_quad(fill(bounds, linear_gradient(angle, linear_color_stop(color, 0.), linear_color_stop(clear, 1.))));
            return;
        }

        // Each set of arms has a filled node followed by a hollow one.
        const ARMS: [&str; 16] = [
            "", "r", "l", "rl", "d", "u", "ud", "rd",
            "dl", "ur", "ul", "urd", "udl", "rdl", "url", "urdl",
        ];
        let index = c as usize - 0xF5EE;
        let arms = ARMS[index / 2];
        let (cx, cy) = ((x0 + x1) / 2., (y0 + y1) / 2.);
        let r = (cx - left).min(right - cx).min(cy - top).min(bottom - cy);
        if r <= 0. { return; }
        let stroke = x1 - x0;
        let join = (r - stroke / 2.).max(0.);
        if arms.contains('u') { self.rect(window, x0, top, x1, cy - join); }
        if arms.contains('r') { self.rect(window, cx + join, y0, right, y1); }
        if arms.contains('d') { self.rect(window, x0, cy + join, x1, bottom); }
        if arms.contains('l') { self.rect(window, left, y0, cx - join, y1); }
        let bounds = Bounds::new(point(px(cx - r), px(cy - r)), size(px(2. * r), px(2. * r)));
        let node = if index % 2 == 0 {
            fill(bounds, color)
        } else {
            outline(bounds, color, BorderStyle::Solid).border_widths(px(stroke))
        };
        window.paint_quad(node.corner_radii(px(r)));
    }

    /// A rounded corner toward (sx, sy).
    fn corner(&self, (sx, sy): (f32, f32), window: &mut Window) {
        let Pen { x, y, w, h, cx, cy, color, .. } = *self;
        let snap = |v| self.snap(v);
        let ((x0, x1), (y0, y1)) = (self.edges(cx), self.edges(cy));
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let ex = snap(if sx > 0.0 { x + w } else { x });
        let ey = snap(if sy > 0.0 { y + h } else { y });
        // Keep the turn inside the snapped cell, without doubling back.
        let (r, k) = ((ex - cx).abs().min((ey - cy).abs()), 0.25);
        let mut path = PathBuilder::stroke(px(x1 - x0));
        path.move_to(point(px(cx), px(ey)));
        path.line_to(point(px(cx), px(cy + sy * r)));
        path.cubic_bezier_to(point(px(cx + sx * r), px(cy)), point(px(cx), px(cy + sy * k * r)), point(px(cx + sx * k * r), px(cy)));
        path.line_to(point(px(ex), px(cy)));
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }

    /// From corner to corner. The Mac's is a pixel thicker than a light line and reaches half a pixel past the corners.
    fn slanted(&self, (rises, falls): (bool, bool), window: &mut Window) {
        let Pen { w, h, scale, .. } = *self;
        let (x, y) = (self.snap(self.x), self.snap(self.y));
        let (thick, past) = if cfg!(windows) { (self.light, (0.0, 0.0)) } else {
            let line = self.light * scale;
            ((if line > 1.0 { line + 1.0 } else { line }) / scale, ((w / h).min(1.0) * 0.5 / scale, (h / w).min(1.0) * 0.5 / scale))
        };
        let (left, right, top, bottom) = (px(x - past.0), px(x + w + past.0), px(y - past.1), px(y + h + past.1));
        for (from, to) in [rises.then_some((point(left, bottom), point(right, top))), falls.then_some((point(left, top), point(right, bottom)))].into_iter().flatten() {
            let mut path = PathBuilder::stroke(px(thick));
            path.move_to(from);
            path.line_to(to);
            if let Ok(path) = path.build() {
                window.paint_path(path, self.color);
            }
        }
    }

    fn dashed(&self, (n, heavy, horizontal): (u8, bool, bool), window: &mut Window) {
        let Pen { x, y, w, h, cx, cy, light, scale, .. } = *self;
        // In whole pixels. Gaps are at most half the cell; a horizontal line keeps half a gap at each end and a vertical one
        // its gap below, so neighbors tile evenly. What doesn't divide goes to the first dashes.
        let t = if heavy { light * HEAVY } else { light };
        let (from, to) = if horizontal { (x, x + w) } else { (y, y + h) };
        let from = (from * scale).round() as i32;
        let (len, n, line) = ((to * scale).round() as i32 - from, n as i32, (light * scale).round() as i32);
        let wanted = if n > 2 { line.max(4) } else if heavy || !horizontal { line * 2 } else { line };
        let gap = (len / (2 * n)).min(wanted);
        let (dash, more) = ((len - gap * n) / n, (len - gap * n) % n);
        let mut at = from + if horizontal { gap / 2 } else { 0 };
        for i in 0..n {
            let end = at + dash + i32::from(i < more);
            let (a, b) = (at as f32 / scale, end as f32 / scale);
            if horizontal {
                self.rect(window, a, cy - t / 2.0, b, cy + t / 2.0);
            } else {
                self.rect(window, cx - t / 2.0, a, cx + t / 2.0, b);
            }
            at = end + gap;
        }
    }

    /// Lines from the middle: `dirs` up, right, down, left, each 0 none, 1 light, 2 heavy, 3 double.
    fn crossing(&self, dirs: [u8; 4], window: &mut Window) {
        let Pen { x, y, w, h, cx, cy, light, .. } = *self;
        let thick = |k: u8| if k == 2 { light * HEAVY } else { light };
        // Where a line along an arm starts, measured from the center toward the
        // arm: `before` and `after` are the crossing arms on this line's side and
        // the other side. Negative reaches past the center so joins close.
        let cover = |k: u8| if k == 3 { light * 1.5 } else { thick(k) / 2.0 };
        let start = |before: u8, after: u8, double: bool| -> f32 {
            match (before, after) {
                // A double line stops at a double crossing on its side (inner corner).
                (3, _) if double => light / 2.0,
                (0, 0) => 0.0,
                (0, k) | (k, _) => -cover(k),
            }
        };
        // Arms: (direction, sign along the axis, horizontal?).
        for (i, sign, horizontal) in [(0usize, -1.0f32, false), (1, 1.0, true), (2, 1.0, false), (3, -1.0, true)] {
            let k = dirs[i];
            if k == 0 {
                continue;
            }
            // The crossing arms on each side of this arm (up/down for a horizontal arm).
            let (side_a, side_b) = if horizontal { (dirs[0], dirs[2]) } else { (dirs[3], dirs[1]) };
            let lines: Vec<(f32, f32, u8, u8)> = if k == 3 {
                vec![(-light, light, side_a, side_b), (light, light, side_b, side_a)]
            } else {
                let (a, b) = if side_a >= side_b { (side_a, side_b) } else { (side_b, side_a) };
                vec![(0.0, thick(k), a, b)]
            };
            for (off, t, before, after) in lines {
                // A lone arm at a double line begins at the line on its side.
                let near = if k != 3 && after == 3 && dirs[(i + 2) % 4] == 0 { light / 2.0 } else { start(before, after, k == 3) };
                let (c, edge) = if horizontal { (cx, if sign > 0.0 { x + w } else { x }) } else { (cy, if sign > 0.0 { y + h } else { y }) };
                let from = c + sign * near;
                let (a0, a1) = if sign > 0.0 { (from, edge) } else { (edge, from) };
                if horizontal {
                    self.rect(window, a0, cy + off - t / 2.0, a1, cy + off + t / 2.0);
                } else {
                    self.rect(window, cx + off - t / 2.0, a0, cx + off + t / 2.0, a1);
                }
            }
        }
    }
}

/// Nerd Font powerline separators (U+E0B0..E0BF): arrows, half circles and
/// slants, drawn to fill the cell exactly as Ghostty does. Fonts that have
/// them rarely match the cell, and fonts that don't fall back to whatever
/// font has those codes (on Linux, sometimes digits).
fn powerline(c: char, (x, y, w, h): (f32, f32, f32, f32), line: f32, color: Hsla, window: &mut Window) {
    let solid = (c as u32).is_multiple_of(2);
    // A solid shape's flat side reaches a device pixel past its cell, so it meets the neighbor's color without a seam.
    let ext = if solid { 1.0 / window.scale_factor() } else { 0.0 };
    let flat_left = matches!(c, '\u{E0B0}' | '\u{E0B4}' | '\u{E0B8}' | '\u{E0BC}');
    let p = |px_: f32, py_: f32| point(px(x + px_ * w + if flat_left { (px_ - 1.0) * ext } else { px_ * ext }), px(y + py_ * h));
    let mut path = if solid { PathBuilder::fill() } else { PathBuilder::stroke(px(line)) };
    // Half an ellipse filling the cell: four quarter arcs as cubics.
    const K: f32 = 0.552_284_8;
    match c {
        '\u{E0B0}' | '\u{E0B1}' => path.add_polygon(&[p(0.0, 0.0), p(1.0, 0.5), p(0.0, 1.0)], solid),
        '\u{E0B2}' | '\u{E0B3}' => path.add_polygon(&[p(1.0, 0.0), p(0.0, 0.5), p(1.0, 1.0)], solid),
        '\u{E0B4}' | '\u{E0B5}' => {
            path.move_to(p(0.0, 0.0));
            path.cubic_bezier_to(p(1.0, 0.5), p(K, 0.0), p(1.0, 0.5 - K / 2.0));
            path.cubic_bezier_to(p(0.0, 1.0), p(1.0, 0.5 + K / 2.0), p(K, 1.0));
            if solid {
                path.close();
            }
        }
        '\u{E0B6}' | '\u{E0B7}' => {
            path.move_to(p(1.0, 0.0));
            path.cubic_bezier_to(p(0.0, 0.5), p(1.0 - K, 0.0), p(0.0, 0.5 - K / 2.0));
            path.cubic_bezier_to(p(1.0, 1.0), p(0.0, 0.5 + K / 2.0), p(1.0 - K, 1.0));
            if solid {
                path.close();
            }
        }
        '\u{E0B8}' => path.add_polygon(&[p(0.0, 0.0), p(1.0, 1.0), p(0.0, 1.0)], true),
        '\u{E0BA}' => path.add_polygon(&[p(1.0, 0.0), p(1.0, 1.0), p(0.0, 1.0)], true),
        '\u{E0BC}' => path.add_polygon(&[p(0.0, 0.0), p(1.0, 0.0), p(0.0, 1.0)], true),
        '\u{E0BE}' => path.add_polygon(&[p(0.0, 0.0), p(1.0, 0.0), p(1.0, 1.0)], true),
        '\u{E0B9}' | '\u{E0BF}' => path.add_polygon(&[p(0.0, 0.0), p(1.0, 1.0)], false),
        _ => path.add_polygon(&[p(0.0, 1.0), p(1.0, 0.0)], false), // E0BB, E0BD
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}
