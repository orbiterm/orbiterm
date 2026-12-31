//! One row of the history graph, drawn as VS Code's scmHistory does: lanes 11 px apart, curves of 5 px, nodes of 4 px.

use crate::look;
use gpui::*;
use orbiterm_git::history::{GraphRow, Lane, RowKind};
use orbiterm_ui::c;
use orbiterm_ui::hand;

/// Row height, lane width, curve radius and node radius.
const H: f32 = 22.0;
const W: f32 = 11.0;
const CURVE: f32 = 5.0;
const R: f32 = 4.0;
const STROKE: f32 = 2.0;
/// One lane's width in graph pixels.
pub const W_LANES: f32 = W;

/// A piece of an SVG path, in the graph's own pixels.
enum Cmd {
    M(f32, f32),
    L(f32, f32),
    /// A circular arc of radius `r` to the point; `sweep` as SVG's flag.
    A { r: f32, sweep: bool, x: f32, y: f32 },
}

struct Painter {
    at: Point<Pixels>,
    scale: f32,
}

impl Painter {
    fn pt(&self, x: f32, y: f32) -> Point<Pixels> {
        point(self.at.x + px(x * self.scale), self.at.y + px(y * self.scale))
    }

    fn stroke(&self, window: &mut Window, cmds: &[Cmd], color: Hsla, width: f32) {
        let mut b = PathBuilder::stroke(px(width * self.scale));
        for c in cmds {
            match *c {
                Cmd::M(x, y) => b.move_to(self.pt(x, y)),
                Cmd::L(x, y) => b.line_to(self.pt(x, y)),
                Cmd::A { r, sweep, x, y } => b.arc_to(point(px(r * self.scale), px(r * self.scale)), px(0.0), false, sweep, self.pt(x, y)),
            }
        }
        if let Ok(path) = b.build() {
            window.paint_path(path, color);
        }
    }

    fn disc(&self, window: &mut Window, lane: usize, r: f32, color: Hsla) {
        let (cx, cy) = (W * (lane as f32 + 1.0), W);
        let mut b = PathBuilder::fill();
        b.move_to(self.pt(cx - r, cy));
        b.arc_to(point(px(r * self.scale), px(r * self.scale)), px(0.0), false, true, self.pt(cx + r, cy));
        b.arc_to(point(px(r * self.scale), px(r * self.scale)), px(0.0), false, true, self.pt(cx - r, cy));
        b.close();
        if let Ok(path) = b.build() {
            window.paint_path(path, color);
        }
    }

    fn ring(&self, window: &mut Window, lane: usize, r: f32, width: f32, color: Hsla, dashed: bool) {
        let (cx, cy) = (W * (lane as f32 + 1.0), W);
        let mut b = PathBuilder::stroke(px(width * self.scale));
        if dashed {
            b = b.dash_array(&[px(4.0 * self.scale), px(2.0 * self.scale)]);
        }
        // From its right end on, as an SVG circle's dashes are laid.
        b.move_to(self.pt(cx + r, cy));
        b.arc_to(point(px(r * self.scale), px(r * self.scale)), px(0.0), false, true, self.pt(cx - r, cy));
        b.arc_to(point(px(r * self.scale), px(r * self.scale)), px(0.0), false, true, self.pt(cx + r, cy));
        b.close();
        if let Ok(path) = b.build() {
            window.paint_path(path, color);
        }
    }

    /// A node as the CSS draws it: the disc in the lane's colour, the panel colour around it.
    fn node(&self, window: &mut Window, lane: usize, r: f32, color: Hsla) {
        self.disc(window, lane, r, color);
        self.ring(window, lane, r, STROKE, c("panel"), false);
    }

    /// A square in the middle of a row, in one colour, with a hole of `hole` in it: the two themes' nodes.
    fn square(&self, window: &mut Window, lane: usize, side: f32, hole: f32, color: Hsla) {
        let mut put = |side: f32, color: Hsla| {
            let at = self.pt(W * (lane as f32 + 1.0) - side / 2.0, W - side / 2.0);
            window.paint_quad(fill(Bounds::new(at, size(px(side * self.scale), px(side * self.scale))), color));
        };
        put(side, color);
        if hole > 0.0 {
            put(hole, hand::over_page(c("panel")));
        }
    }

    /// The outermost one: nothing is around it in a row under the mouse, which has a colour of its own.
    fn outer(&self, window: &mut Window, lane: usize, r: f32, color: Hsla, over: bool) {
        if over { self.disc(window, lane, r, color) } else { self.node(window, lane, r, color) }
    }
}

/// How wide the lanes' drawing is, in graph pixels.
pub fn width(row: &GraphRow) -> f32 {
    W * row.lanes_wide() as f32
}

/// Paints one commit's lanes and node into `bounds`; `open`: its files are listed under it, and its line leads to them;
/// `over`: the mouse is over the row.
pub fn paint_row(window: &mut Window, bounds: Bounds<Pixels>, row: &GraphRow, open: bool, over: bool) {
    let scale = f32::from(bounds.size.height) / H;
    let p = Painter { at: bounds.origin, scale };
    let (input, output) = (&row.input, &row.output);
    let item = &row.item;
    let n = input.iter().position(|l| l.id == item.id);
    let r = n.unwrap_or(input.len());
    let color = look::lane(row.color());
    let mut cc = 0usize;
    for (l, lane) in input.iter().enumerate() {
        let u = look::lane(lane.color);
        let lf = l as f32;
        if lane.id == item.id {
            if l != r {
                p.stroke(window, &[Cmd::M(W * (lf + 1.0), 0.0), Cmd::A { r: W, sweep: true, x: W * lf, y: W }, Cmd::L(W * (r as f32 + 1.0), W)], u, 1.0);
            } else {
                cc += 1;
            }
        } else if cc < output.len() && lane.id == output[cc].id {
            if l == cc {
                p.stroke(window, &[Cmd::M(W * (lf + 1.0), 0.0), Cmd::L(W * (lf + 1.0), H)], u, 1.0);
            } else {
                let ccf = cc as f32;
                p.stroke(
                    window,
                    &[
                        Cmd::M(W * (lf + 1.0), 0.0),
                        Cmd::L(W * (lf + 1.0), 6.0),
                        Cmd::A { r: CURVE, sweep: true, x: W * (lf + 1.0) - CURVE, y: H / 2.0 },
                        Cmd::L(W * (ccf + 1.0) + CURVE, H / 2.0),
                        Cmd::A { r: CURVE, sweep: false, x: W * (ccf + 1.0), y: H / 2.0 + CURVE },
                        Cmd::L(W * (ccf + 1.0), H),
                    ],
                    u,
                    1.0,
                );
            }
            cc += 1;
        }
    }
    for parent in item.parent_ids.iter().skip(1) {
        let Some(u) = output.iter().rposition(|l| &l.id == parent) else { continue };
        let uf = u as f32;
        p.stroke(window, &[Cmd::M(W * uf, H / 2.0), Cmd::A { r: W, sweep: true, x: W * (uf + 1.0), y: H }], look::lane(output[u].color), 1.0);
        p.stroke(window, &[Cmd::M(W * uf, H / 2.0), Cmd::L(W * (r as f32 + 1.0), H / 2.0)], look::lane(output[u].color), 1.0);
    }
    let rx = W * (r as f32 + 1.0);
    if let Some(n) = n {
        p.stroke(window, &[Cmd::M(rx, 0.0), Cmd::L(rx, H / 2.0)], look::lane(input[n].color), if open && item.parent_ids.is_empty() { 3.0 } else { 1.0 });
    }
    if !item.parent_ids.is_empty() {
        p.stroke(window, &[Cmd::M(rx, H / 2.0), Cmd::L(rx, H)], color, if open { 3.0 } else { 1.0 });
    }
    match row.kind {
        // One of your own, where the branch is now, one that is not here yet, a merge.
        RowKind::Node if hand::own() && item.parent_ids.len() <= 1 => p.square(window, r, 6.0, 0.0, color),
        RowKind::Node if hand::own() => p.square(window, r, 8.0, 3.0, color),
        RowKind::Head if hand::own() => p.square(window, r, 8.0, 0.0, color),
        RowKind::Incoming | RowKind::Outgoing if hand::own() => p.square(window, r, 8.0, 6.0, color),
        RowKind::Head => {
            p.outer(window, r, R + 3.0, color, over);
            p.disc(window, r, R, c("panel"));
        }
        RowKind::Incoming | RowKind::Outgoing => {
            p.outer(window, r, R + 3.0, color, over);
            p.disc(window, r, R + 1.0, c("panel"));
            p.ring(window, r, R + 1.0, STROKE + 1.0, c("panel"), false);
            // What leaves has a black middle in main, what comes the panel's colour.
            if row.kind == RowKind::Outgoing {
                p.disc(window, r, R + 1.0, black());
            }
            p.ring(window, r, R + 1.0, 1.0, color, true);
        }
        RowKind::Node if item.parent_ids.len() > 1 => {
            p.outer(window, r, R + 2.0, color, over);
            p.node(window, r, R - 1.0, color);
        }
        RowKind::Node => p.outer(window, r, R + 1.0, color, over),
    }
}

/// Under an opened commit: its lanes go on, its own one thicker.
pub fn paint_lanes(window: &mut Window, bounds: Bounds<Pixels>, lanes: &[Lane], own: Option<usize>) {
    let scale = f32::from(bounds.size.height) / H;
    let p = Painter { at: bounds.origin, scale };
    for (t, l) in lanes.iter().enumerate() {
        let x = W * (t as f32 + 1.0);
        p.stroke(window, &[Cmd::M(x, 0.0), Cmd::L(x, H)], look::lane(l.color), if Some(t) == own { 3.0 } else { 1.0 });
    }
}
