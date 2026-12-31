//! What shows of a tab or a terminal on its way, over every window (main's TabDragGhost, dragoverlay.js): a chip with its name under the
//! pointer and, where letting go makes a window of its own, that window's outline. Neither takes the keys or the pointer.

use crate::panel::{self, Native};
use crate::ui::{c, ca, sysmono};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::hand;
use std::cell::Cell;
use std::rc::Rc;

/// How far a tab or a terminal's bar is pulled before it comes along: less is a click.
pub const SLOP: f64 = 5.0;
const CHIP: Size<Pixels> = Size { width: px(260.0), height: px(26.0) };

struct Ghost {
    chip: (AnyWindowHandle, Native),
    outline: (AnyWindowHandle, Native),
    /// Where the outline shows.
    framed: Option<Bounds<Pixels>>,
    /// Off once it goes: what was still to be moved then stays away.
    live: Rc<Cell<bool>>,
}

#[derive(Default)]
struct Ghosts(Option<Ghost>);
impl Global for Ghosts {}

struct Chip(SharedString);

impl Render for Chip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let name = div().truncate().child(self.0.clone());
        let chip = div().flex().items_center().h_full().min_w(px(110.0)).max_w(CHIP.width).px(px(12.0)).rounded(px(6.0));
        // The Mac's name starts at the left, with six points more after it.
        let chip = if cfg!(windows) { chip.justify_center() } else { chip.pr(px(18.0)) };
        let (ground, ink) = if hand::own() { (c("bg"), hand::on()) } else { (ca("accent", 0.32), c("accent-soft")) };
        let chip = chip.border_1().border_color(hand::rim(0.85)).bg(ground).text_color(ink);
        div().size_full().flex().justify_center().font_family(sysmono()).text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).child(chip.child(name))
    }
}

struct Outline;

impl Render for Outline {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().rounded(px(if cfg!(windows) { 8.0 } else { 12.0 })).border_2().border_color(hand::rim(0.9)).bg(hand::touch(0.07))
    }
}

/// The view GPUI draws in the window while something is dragged: nothing, the chip shows it everywhere. With it the chip goes, however
/// the drag ends.
pub fn dragged(cx: &mut App) -> Entity<Carried> {
    cx.new(|cx| {
        cx.on_release(|_, cx| close(cx)).detach();
        Carried
    })
}

pub struct Carried;

impl Render for Carried {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

fn open<V: Render>(size: Size<Pixels>, view: V, cx: &mut App) -> Option<(AnyWindowHandle, Native)> {
    let handle: AnyWindowHandle = match cx.open_window(panel::options(size), |_, cx| cx.new(|_| view)) {
        Ok(handle) => handle.into(),
        Err(e) => {
            tracing::error!("cannot show what is dragged: {e:#}");
            return None;
        }
    };
    let native = handle.update(cx, |_, window, _| Native::of(window)).ok().flatten()?;
    Some((handle, native))
}

/// What is dragged is at `at` on the screen; `frame`: where its own window would be, when letting go makes one. `scale`: of the window it
/// comes from, whose points these are.
pub fn show(name: SharedString, at: Point<Pixels>, frame: Option<Bounds<Pixels>>, size: Size<Pixels>, scale: f32, cx: &mut App) {
    // The window it comes from is still being updated.
    cx.defer(move |cx| {
        // Let go meanwhile.
        if !cx.has_active_drag() {
            return;
        }
        if cx.default_global::<Ghosts>().0.is_none() {
            let (Some(outline), Some(chip)) = (open(size, Outline, cx), open(CHIP, Chip(name), cx)) else { return };
            for native in [outline.1.clone(), chip.1.clone()] {
                panel::later(cx, move || native.click_through(true));
            }
            cx.global_mut::<Ghosts>().0 = Some(Ghost { chip, outline, framed: None, live: Rc::new(Cell::new(true)) });
        }
        let Some(ghost) = &mut cx.global_mut::<Ghosts>().0 else { return };
        let moved = std::mem::replace(&mut ghost.framed, frame) != frame;
        let (chip, outline, live) = (ghost.chip.1.clone(), ghost.outline.1.clone(), ghost.live.clone());
        let under = Bounds::new(at + point(-CHIP.width / 2.0, px(6.0)), CHIP);
        panel::later(cx, move || {
            if !live.get() {
                return;
            }
            match frame {
                Some(frame) if moved => outline.over(frame, scale),
                None if moved => outline.hide(),
                _ => {}
            }
            chip.over(under, scale);
        });
    });
}

fn close(cx: &mut App) {
    let Some(ghost) = cx.default_global::<Ghosts>().0.take() else { return };
    ghost.live.set(false);
    cx.defer(move |cx| {
        for (handle, native) in [ghost.chip, ghost.outline] {
            native.hide();
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    });
}
