//! What the two themes draw for themselves: frames of │ and ─, bars of █ and ▒, rails with checkpoints, charts of dots.

use super::{characters, tree};
use crate::scope::cpx;
use crate::shape::{Hand, hand};
use crate::ca;
use gpui::prelude::*;
use gpui::*;

/// Fills the box it stands in with what `paint` paints: places in it in device pixels, so that each comes out sharp.
pub fn drawn(paint: impl Fn(Size<f32>, f32, &mut dyn FnMut(f32, f32, f32, f32, Background)) + 'static) -> Canvas<()> {
    canvas(|_, _, _| {}, move |b, _, window, _| paint_in(b, window, &paint))
}

/// The same where a view paints by itself.
fn paint_in(b: Bounds<Pixels>, window: &mut Window, paint: impl Fn(Size<f32>, f32, &mut dyn FnMut(f32, f32, f32, f32, Background))) {
    let k = window.scale_factor();
    let left = (f32::from(b.left()) * k).round();
    let top = (f32::from(b.top()) * k).round();
    let whole = size((f32::from(b.right()) * k).round() - left, (f32::from(b.bottom()) * k).round() - top);
    paint(whole, f32::from(cpx(1.0)) * k, &mut |x, y, w, h, color| {
        if w > 0.0 && h > 0.0 {
            let at = point(px((left + x) / k), px((top + y) / k));
            window.paint_quad(fill(Bounds::new(at, size(px(w / k), px(h / k))), color));
        }
    });
}

/// How full a square of a calendar is tells its level, 0 to 4: a dot, ░, ▒, ▓, █.
pub fn paint_level(square: Bounds<Pixels>, level: i64, color: Hsla, window: &mut Window) {
    paint_in(square, window, |b, one, put| {
        let one = one.round().max(1.0);
        match level {
            1..=3 => {
                // ▒ is a checkerboard; ░ has only every second row of it, and in ▓ the rows between are full.
                let mut y = 0.0;
                while y < b.height {
                    put(0.0, y, b.width, one.min(b.height - y), checkerboard(color, one));
                    let (next, high) = (y + one, one.min(b.height - y - one));
                    match level {
                        2 => put(-one, next, b.width + one, high, checkerboard(color, one)),
                        3 => put(0.0, next, b.width, high, color.into()),
                        _ => {}
                    }
                    y += one * 2.0;
                }
            }
            4 => put(0.0, 0.0, b.width, b.height, color.into()),
            _ => put(((b.width - 2.0 * one) / 2.0).round(), ((b.height - 2.0 * one) / 2.0).round(), 2.0 * one, 2.0 * one, super::tree().into()),
        }
    });
}

/// A panel's own frame, laid over the box it stands in and its border. LuNiZz's sides are a column of │ from half of the header's
/// height on: the header draws the line at the top itself. Marcus7z's is whole.
pub fn panel_frame(color: Hsla) -> impl IntoElement {
    frame_under(color, 9.0)
}

/// The same under a header whose line is this far below the box's edge, in css px.
pub fn frame_under(color: Hsla, line_at: f32) -> impl IntoElement {
    let characters = hand() == Hand::Characters;
    let frame = drawn(move |b, one, put| {
        let thick = one.round().max(1.0);
        let ink = color.into();
        put(0.0, b.height - thick, b.width, thick, ink);
        if !characters {
            put(0.0, 0.0, b.width, thick, ink);
            put(0.0, thick, thick, b.height - thick * 2.0, ink);
            put(b.width - thick, thick, thick, b.height - thick * 2.0, ink);
            return;
        }
        let (step, long) = ((18.0 * one).round(), (16.0 * one).round());
        let mut y = 0.0;
        while y < b.height - thick {
            for x in [0.0, b.width - thick] {
                put(x, y, thick, long.min(b.height - thick - y), ink);
            }
            y += step;
        }
    });
    let frame = frame.absolute().inset(px(-1.0));
    if characters { frame.top(cpx(line_at)) } else { frame }
}

/// The strip at the left, the note's own window: the same with a whole line at its top.
pub fn strip_frame(color: Hsla) -> impl IntoElement {
    let top = (hand() == Hand::Characters).then(|| div().absolute().top(px(-1.0)).left(px(-1.0)).right(px(-1.0)).h(cpx(1.0)).bg(color));
    div().absolute().inset_0().child(panel_frame(color)).children(top)
}

/// How a rail is drawn: how many steps it has after its first checkpoint, and how large they are.
#[derive(Clone, Copy)]
pub struct Rail(pub f32, pub f32);

/// The rail of most bars.
pub const RAIL: Rail = Rail(10.0, 5.0);

/// A bar that is `share` full, as large as the box it stands in: █████▒▒▒▒▒, or a rail whose checkpoints light up. Nothing for the
/// other themes, whose screens have their own.
pub fn bar(share: f32, color: Hsla, rail: Rail) -> Option<AnyElement> {
    let share = if share.is_finite() { share.clamp(0.0, 1.0) } else { 0.0 };
    Some(match hand() {
        Hand::Usual => return None,
        Hand::Characters => drawn(move |b, one, put| {
            let full = (b.width * share).round();
            put(0.0, 0.0, full, b.height, color.into());
            put(full, 0.0, b.width - full, b.height, checkerboard(color.opacity(0.6), one.round().max(1.0)));
        })
        .size_full()
        .into_any_element(),
        Hand::Blocks => {
            let rest = Hsla::from(rgb(0x8f7fc0)).opacity(0.42);
            drawn(move |b, one, put| {
                let full = (b.width * share).round();
                let mut both = |x: f32, y: f32, w: f32, h: f32| {
                    // Squeezed together until nothing is between two of them.
                    let w = w.max(0.0);
                    let lit = (full - x).clamp(0.0, w);
                    put(x, y, lit, h, color.into());
                    put(x + lit, y, w - lit, h, rest.into());
                };
                let (thick, side) = (one.round().max(1.0), (rail.1 * one).round());
                let (line, top) = (((b.height - thick) / 2.0).round(), ((b.height - side) / 2.0).round());
                let step = (b.width - side) / rail.0;
                // The line goes from one checkpoint to the next: under one it would shine through what is see-through.
                for i in 0..=rail.0 as usize {
                    let x = (step * i as f32).round();
                    both(x, top, side, side);
                    if i < rail.0 as usize {
                        both(x + side, line, (step * (i + 1) as f32).round() - x - side, thick);
                    }
                }
            })
            .size_full()
            .into_any_element()
        }
    })
}

/// What a bar of several colours lies on.
pub fn rest_of_bar() -> Option<AnyElement> {
    let characters = match hand() {
        Hand::Usual => return None,
        hand => hand == Hand::Characters,
    };
    let rest = drawn(move |b, one, put| {
        let ground = if characters { checkerboard(ca("rule", 0.26), one.round().max(1.0)) } else { ca("rule", 0.16).into() };
        put(0.0, 0.0, b.width, b.height, ground);
    });
    Some(rest.absolute().inset_0().into_any_element())
}

/// How often the little charts' rows (and columns) come and how much of each is seen, in css px.
fn grain(b: Bounds<Pixels>, window: &Window) -> (f32, f32, f32) {
    let one = (f32::from(cpx(1.0)) * window.scale_factor()).max(1.0);
    (one, f32::from(b.size.width) * window.scale_factor(), f32::from(b.size.height) * window.scale_factor())
}

/// The ground of a picture that is still on its way: a dot every 14 px.
pub fn paper() -> Canvas<()> {
    drawn(|b, one, put| {
        let (dot, step) = ((2.0 * one).round(), 14.0 * one);
        for row in 0..(b.height / step).ceil() as usize {
            for column in 0..(b.width / step).ceil() as usize {
                put((column as f32 * step).round(), (row as f32 * step).round(), dot, dot, tree().into());
            }
        }
    })
}

/// A chart's line in dots, one for each three px along it, on a grid of three px; `under`: every other place of the grid below it too,
/// dim.
pub fn dots(values: Vec<f64>, color: Hsla, under: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            if values.len() < 2 {
                return;
            }
            let k = window.scale_factor();
            let (one, wide, high) = grain(b, window);
            let (cell, step) = ((2.0 * one).round(), (3.0 * one).round());
            let max = values.iter().copied().fold(1e-9, f64::max);
            let value = |i: usize| values[i.min(values.len() - 1)];
            // A little smoothed, so that one minute alone isn't a needle.
            let soft: Vec<f64> = (0..values.len()).map(|i| (value(i) * 2.0 + value(i.saturating_sub(1)) + value(i + 1)) / 4.0).collect();
            let n = (wide / step).floor() as usize;
            let (left, foot) = ((f32::from(b.left()) * k).round(), (f32::from(b.bottom()) * k).round());
            let mut put = |x: f32, y: f32, color: Hsla| window.paint_quad(fill(Bounds::new(point(px(x / k), px(y / k)), size(px(cell / k), px(cell / k))), color));
            for i in 0..n {
                let at = i as f64 / (n.max(2) - 1) as f64 * (values.len() - 1) as f64;
                let from = at.floor() as usize;
                let to = (from + 1).min(values.len() - 1);
                let v = soft[from] + (soft[to] - soft[from]) * at.fract();
                let rows = ((v / max) as f32 * (high - step) / step).round();
                let (x, y) = (left + i as f32 * step, foot - cell - rows * step);
                put(x, y, color);
                let mut below = y + step + (i % 2) as f32 * step;
                while under && below < foot {
                    put(x, below, color.opacity(0.32));
                    below += step * 2.0;
                }
            }
        },
    )
    .size_full()
}

/// What stands in a chart's bar: `color` in rows of two px with one between (LuNiZz), or in dots of three px (Marcus7z). A plain
/// ground in the other themes.
pub fn column(color: Hsla) -> impl IntoElement {
    grid(color, match hand() {
        Hand::Usual => None,
        Hand::Characters => Some((2.0, 3.0, false)),
        Hand::Blocks => Some((3.0, 5.0, true)),
    })
}

/// The same for a chart with room for more: rows of three px in LuNiZz.
pub fn tall_column(color: Hsla) -> impl IntoElement {
    grid(color, match hand() {
        Hand::Usual => None,
        Hand::Characters => Some((3.0, 4.0, false)),
        Hand::Blocks => Some((3.0, 5.0, true)),
    })
}

/// The same for the highest charts: rows of four px with two between in LuNiZz.
pub fn high_column(color: Hsla) -> impl IntoElement {
    grid(color, match hand() {
        Hand::Usual => None,
        Hand::Characters => Some((4.0, 6.0, false)),
        Hand::Blocks => Some((3.0, 5.0, true)),
    })
}

/// A ground as if it was typed in ░, or a field of small dots, over the box it stands in.
pub fn shading(color: Hsla) -> impl IntoElement {
    let characters = characters();
    drawn(move |b, one, put| {
        if characters {
            return put(0.0, 0.0, b.width, b.height, checkerboard(color, one.round().max(1.0)));
        }
        let (dot, step) = ((2.0 * one).round(), (6.0 * one).round());
        let (mut y, wide, high) = (0.0, b.width, b.height);
        while y < high {
            let mut x = 0.0;
            while x < wide {
                put(x, y, dot.min(wide - x), dot.min(high - y), color.into());
                x += step;
            }
            y += step;
        }
    })
    .absolute()
    .inset_0()
}

/// The same for the smallest charts: dots of two px in Marcus7z.
pub fn small_column(color: Hsla) -> impl IntoElement {
    grid(color, match hand() {
        Hand::Usual => None,
        hand => Some((2.0, 3.0, hand == Hand::Blocks)),
    })
}

/// `seen` of every `step` px from the foot up, and from the left on where it is in `columns` too.
fn grid(color: Hsla, cells: Option<(f32, f32, bool)>) -> impl IntoElement {
    drawn(move |b, one, put| {
        let Some((seen, step, columns)) = cells else { return put(0.0, 0.0, b.width, b.height, color.into()) };
        let (seen, step) = ((seen * one).round().max(1.0), (step * one).round().max(2.0));
        let mut y = b.height - seen;
        while y > -seen {
            let (top, high) = (y.max(0.0), seen + y.min(0.0));
            if columns {
                let mut x = 0.0;
                while x < b.width {
                    put(x, top, seen.min(b.width - x), high, color.into());
                    x += step;
                }
            } else {
                put(0.0, top, b.width, high, color.into());
            }
            y -= step;
        }
    })
    .size_full()
}

/// A line of dashes across the box it stands in, 1 px high: the line between two rows. Whole in Marcus7z.
pub fn dashes() -> Div {
    div().h(cpx(1.0)).w_full().child(drawn(|b, one, put| {
        if hand() != Hand::Characters {
            return put(0.0, 0.0, b.width, b.height, crate::hair().into());
        }
        let mut x = 0.0;
        while x < b.width {
            put(x, 0.0, (5.0 * one).round().min(b.width - x), b.height, crate::hair().into());
            x += (8.0 * one).round();
        }
    })
    .size_full())
}

/// The same line where a view paints by itself.
pub fn paint_dashes(row: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    if hand() != Hand::Characters {
        return window.paint_quad(fill(row, color));
    }
    let (dash, step) = (cpx(5.0), cpx(8.0));
    let mut x = px(0.0);
    while x < row.size.width {
        window.paint_quad(fill(Bounds::new(point(row.left() + x, row.top()), size(dash.min(row.size.width - x), row.size.height)), color));
        x += step;
    }
}

/// A line of dashes from the top of the box it stands in to its foot, 1 px wide: what parts two columns. Whole in Marcus7z.
pub fn upright() -> Div {
    div().w(cpx(1.0)).h_full().child(drawn(|b, one, put| {
        if hand() != Hand::Characters {
            return put(0.0, 0.0, b.width, b.height, crate::hair().into());
        }
        let mut y = 0.0;
        while y < b.height {
            put(0.0, y, b.width, (5.0 * one).round().min(b.height - y), crate::hair().into());
            y += (8.0 * one).round();
        }
    })
    .size_full())
}

/// Two columns of stacked │ characters with a gap between: what parts two terminals side by side in LuNiZz.
pub fn pipes(color: Hsla) -> Div {
    div().w(cpx(4.0)).h_full().child(drawn(move |b, one, put| {
        let (dash, step, thin) = ((16.0 * one).round(), (18.0 * one).round(), one.round().max(1.0));
        let mut y = 0.0;
        while y < b.height {
            for x in [0.0, b.width - thin] {
                put(x, y, thin, dash.min(b.height - y), color.into());
            }
            y += step;
        }
    })
    .size_full())
}

/// A slider in stripes of two px with one between: how the two themes draw a scroll bar's thumb.
pub fn paint_stripes(thumb: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let (long, step) = (cpx(2.0), cpx(3.0));
    let mut y = px(0.0);
    while y < thumb.size.height {
        window.paint_quad(fill(Bounds::new(point(thumb.left(), thumb.top() + y), size(thumb.size.width, long.min(thumb.size.height - y))), color));
        y += step;
    }
}

/// The same laid over a slider's box, amber while the pointer is on it or `held`. The box needs a `hover`, or it isn't drawn anew.
pub fn slider(held: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let lit = held || b.contains(&window.mouse_position());
            paint_stripes(b, if lit { super::on().opacity(0.6) } else { ca("rule", 0.38) }, window);
        },
    )
    .size_full()
}

/// Leaders: dots of a px or two along a line, between a name and what is told of it.
pub fn leaders() -> Div {
    let color = super::tree();
    div().h(cpx(2.0)).flex_1().child(drawn(move |b, one, put| {
        let (dot, step) = ((2.0 * one).round(), (5.0 * one).round());
        let mut x = 0.0;
        while x + dot <= b.width {
            put(x, 0.0, dot, b.height, color.into());
            x += step;
        }
    })
    .size_full())
}
