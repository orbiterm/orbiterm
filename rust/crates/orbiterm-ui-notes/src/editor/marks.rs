//! What an AI changed, in the text: a molten bar in the margin and a warm wash on each block, the light that crosses it as it
//! lands, and whose it is while the pointer is on the bar. What waits to be changed (`soon`) is only outlined.

use super::draw::{bx, paint_icon, shape_tag};
use super::{geom, NoteEditor};
use crate::{c, ca, glyph};
use gpui::*;
use orbiterm_notes::util::len16;
use orbiterm_ui::hand;
use std::time::Duration;

/// The light's way over a block, how much later it starts on each next one, and how long a new block takes to come.
const SWEEP: f32 = 0.7;
const NEXT: f32 = 0.06;
const RISE: f32 = 0.32;
/// So many blocks light up at most.
const LIT: usize = 10;

impl NoteEditor {
    /// How far the light (or the rise) of a changed block is after `whole` seconds of it: None once it is over.
    fn landing(&self, i: usize, whole: f32) -> Option<f32> {
        let m = self.marks.as_ref().filter(|m| !m.soon)?;
        let since = m.landed.elapsed().as_secs_f32();
        if hand::own() || since > whole + LIT as f32 * NEXT {
            return None;
        }
        let k = m.ids.iter().position(|id| *id == self.blocks[i].id).filter(|k| *k < LIT)?;
        Some((since - k as f32 * NEXT) / whole).filter(|t| *t < 1.0).map(|t| crate::pop::out(t.max(0.0)))
    }

    /// How much a block an AI just made is here: it fades in and comes up a little.
    pub(super) fn risen(&self, i: usize) -> f32 {
        let new = self.marks.as_ref().is_some_and(|m| m.fresh.contains(&self.blocks[i].id));
        if new { self.landing(i, RISE).unwrap_or(1.0) } else { 1.0 }
    }

    pub(super) fn paint_marks(&mut self, window: &mut Window, cx: &App) {
        let Some(m) = &self.marks else { return };
        let u = self.unit;
        let mut any = false;
        for (i, top, _) in &self.vis {
            if !m.ids.contains(&self.blocks[*i].id) {
                continue;
            }
            // The block without its margins.
            let g = geom(&self.blocks[*i], u, *i == 0);
            let at = self.on_window(0.0, top + g.top);
            let (x, y, h) = (f32::from(at.x), f32::from(at.y), self.height_of(*i) - g.top - g.bottom);
            let left = f32::from(self.area.origin.x) + 2.0 * u;
            if !any {
                // A sparkle over the first bar.
                let spot = bx(left + (if m.soon { 1.0 } else { 1.5 } - 4.5) * u, y - 12.0 * u, 9.0 * u, 9.0 * u);
                if !m.soon {
                    window.paint_drop_shadows(Bounds::centered_at(spot.center(), size(px(5.0 * u), px(5.0 * u))), Corners::all(px(2.5 * u)), &[BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.6)).blur_radius(px(6.0 * u))]);
                }
                paint_icon(glyph::CUT_SPARK, spot, if m.soon { c(hand::either("accent-soft", "amber")) } else { c("amber") }, window, cx);
            }
            any = true;
            if m.soon {
                self.paint_soon(*i, *top, bx(left, y, 2.0 * u, h), window);
                continue;
            }
            self.paint_wash(*i, bx(x, y, self.width, h), window);
            let bar = bx(left, y, 3.0 * u, h);
            if hand::own() {
                window.paint_quad(fill(bar, c("amber")));
                continue;
            }
            let (from, to): (Hsla, Hsla) = (rgb(0xffd23f).into(), rgb(0xf88008).into());
            window.paint_drop_shadows(bar, Corners::all(px(2.0 * u)), &[BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.55)).blur_radius(px(6.0 * u))]);
            window.paint_quad(fill(bar, linear_gradient(180.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0))).corner_radii(px(1.5 * u)));
        }
        if any && !m.soon && !hand::own() && m.landed.elapsed() < Duration::from_secs_f32(SWEEP + LIT as f32 * NEXT) {
            window.request_animation_frame();
        }
    }

    /// The wash on a changed block, and the light that crosses it once.
    fn paint_wash(&self, i: usize, block: Bounds<Pixels>, window: &mut Window) {
        if hand::own() {
            return window.paint_quad(fill(block, ca("amber", 0.13)));
        }
        let r = px(4.0 * self.unit);
        let (x, y, w, h) = (f32::from(block.origin.x), f32::from(block.origin.y), f32::from(block.size.width), f32::from(block.size.height));
        let warm = |a: f32| ca("accent-soft", a);
        let across = |a: Hsla, b: Hsla| linear_gradient(90.0, linear_color_stop(a, 0.0), linear_color_stop(b, 1.0));
        window.paint_quad(fill(bx(x, y, w * 0.65, h), across(warm(0.11), warm(0.035))).corner_radii(Corners { top_left: r, bottom_left: r, ..Default::default() }));
        window.paint_quad(fill(bx(x + w * 0.65, y, w * 0.35, h), across(warm(0.035), warm(0.0))));
        if let Some(k) = self.landing(i, SWEEP) {
            let (mid, half) = (x + w * (2.56 * k - 0.3), w * 0.39);
            window.with_content_mask(Some(ContentMask { bounds: block }), |window| {
                window.paint_quad(fill(bx(mid - half, y, half, h), across(ca("amber", 0.0), ca("amber", 0.32))));
                window.paint_quad(fill(bx(mid, y, half, h), across(ca("amber", 0.32), ca("amber", 0.0))));
            });
        }
    }

    /// A dashed bar, and the words that will change on a faint ground, a dashed line under each row.
    fn paint_soon(&self, i: usize, top: f32, bar: Bounds<Pixels>, window: &mut Window) {
        let u = self.unit;
        let own = hand::own();
        let color = if own { c("amber") } else { c("accent-soft").opacity(0.85) };
        // Dashes twice as long as the bar is wide, the gaps between them such that it ends in one (as the browser draws a border).
        let (tall, dash) = (f32::from(bar.size.height), 4.0 * u);
        let gaps = ((tall - dash) / (2.0 * dash)).round().max(1.0);
        for k in 0..=gaps as usize {
            let from = bar.origin + point(px(0.0), px((tall - dash) / gaps * k as f32));
            window.paint_quad(fill(Bounds::new(from, size(bar.size.width, px(dash))), color));
        }
        let Some((_, _, s)) = self.vis.iter().find(|(j, _, _)| *j == i) else { return };
        let b = &self.blocks[i];
        let g = geom(b, u, i == 0);
        let text = self.on_window(g.x, top + g.top + g.pad_t);
        if !own {
            window.paint_quad(fill(Bounds::new(text, size(px(self.width - g.x - g.right), px(s.height))), c("accent-soft").opacity(0.08)).corner_radii(px(2.0 * u)));
        }
        for (x, y, w) in s.span_rects(&b.text, 0, len16(&b.text)) {
            // 3 px under the base line.
            let under = text + point(px(x), px(y + s.line_h / 2.0 + g.font_px * 0.355 + 3.0 * u));
            let mut d = 0.0;
            while d < w {
                window.paint_quad(fill(Bounds::new(under + point(px(d), px(0.0)), size(px((2.0 * u).min(w - d)), px(u))), color));
                d += 4.0 * u;
            }
        }
    }

    /// Whose a bar is, while the pointer is on it.
    pub(super) fn paint_whose(&self, window: &mut Window, cx: &mut App) {
        let Some(m) = &self.marks else { return };
        if self.pointer.x >= self.area.origin.x + px(14.0 * self.unit) || !self.area.contains(&self.pointer) {
            return;
        }
        let u = self.unit;
        let (_, y) = self.local(self.pointer);
        let Some((i, top, _)) = self.vis.iter().find(|(i, top, _)| y >= *top && y < top + self.height_of(*i) && m.ids.contains(&self.blocks[*i].id)) else { return };
        let g = geom(&self.blocks[*i], u, *i == 0);
        let ink = if m.soon { c(hand::either("accent-soft", "amber")) } else { c("ink") };
        let label = shape_tag(if crate::state::streamer(cx) { "" } else { &m.label }, 650.0, 10.0 * u, ink, window);
        let from = self.on_window(0.0, top + g.top).y;
        let below = from - px(13.0 * u) < self.area.origin.y;
        let at = if below { from + px(self.height_of(*i) - g.top - g.bottom + u) } else { from - px(13.0 * u) };
        // 3 px, the sparkle, 3 px, the name, 5 px.
        let tag = Bounds::new(point(self.area.origin.x + px(u), at), size(label.width() + px(20.0 * u), px(12.0 * u)));
        let r = px(3.0 * u);
        let round = Corners { top_left: if below { px(0.0) } else { r }, top_right: r, bottom_right: r, bottom_left: if below { r } else { px(0.0) } };
        if hand::own() {
            window.paint_quad(fill(tag, if m.soon { c("bg") } else { c("amber") }));
            if m.soon {
                window.paint_quad(outline(tag, c("amber"), BorderStyle::Dashed));
            }
        } else if m.soon {
            window.paint_quad(fill(tag, ca("glass-top", 0.9)).corner_radii(round).border_widths(px(1.0)).border_color(c("accent-soft").opacity(0.8)));
        } else {
            molten(tag, round, window);
        }
        paint_icon(glyph::CUT_SPARK, Bounds::new(tag.origin + point(px(3.0 * u), px(1.5 * u)), size(px(9.0 * u), px(9.0 * u))), ink, window, cx);
        let _ = label.paint(tag.origin + point(px(15.0 * u), px(0.0)), px(12.0 * u), TextAlign::Left, None, window, cx);
    }
}

/// `--np-molten` on a rectangle: a gradient of four colours at css's 155 degrees, laid down in upright slices (a quad takes two).
fn molten(place: Bounds<Pixels>, round: Corners<Pixels>, window: &mut Window) {
    const SLICES: usize = 12;
    const STOPS: [(f32, u32); 4] = [(0.0, 0xffe08a), (0.28, 0xffb057), (0.62, 0xf88008), (1.0, 0xb83c00)];
    let (sin, cos) = 155f32.to_radians().sin_cos();
    let (w, h) = (f32::from(place.size.width), f32::from(place.size.height));
    let long = |w: f32| (w * sin).abs() + (h * cos).abs();
    let color = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        let i = STOPS.iter().rposition(|s| s.0 <= t).unwrap_or(0).min(STOPS.len() - 2);
        let ((a, from), (b, to)) = (STOPS[i], STOPS[i + 1]);
        orbiterm_ui::mix(rgb(from).into(), rgb(to).into(), (t - a) / (b - a))
    };
    let each = w / SLICES as f32;
    for i in 0..SLICES {
        // Where the slice's own line begins and ends along the whole one's.
        let mid = 0.5 + (each * (i as f32 + 0.5) - w / 2.0) * sin / long(w);
        let half = long(each) / long(w) / 2.0;
        let ground = linear_gradient(155.0, linear_color_stop(color(mid - half), 0.0), linear_color_stop(color(mid + half), 1.0));
        let slice = Bounds::new(place.origin + point(px(each * i as f32), px(0.0)), size(px(each), place.size.height));
        let corners = Corners {
            top_left: if i == 0 { round.top_left } else { px(0.0) },
            bottom_left: if i == 0 { round.bottom_left } else { px(0.0) },
            top_right: if i + 1 == SLICES { round.top_right } else { px(0.0) },
            bottom_right: if i + 1 == SLICES { round.bottom_right } else { px(0.0) },
        };
        window.paint_quad(fill(slice, ground).corner_radii(corners));
    }
}
