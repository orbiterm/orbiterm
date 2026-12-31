//! What floats over the notes: its glass, and a card that hangs on a button with an arrow pointing at it.

use crate::{c, ca, pt};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::menu::ButtonPlace;

/// The glass of what floats over a note. `glow`: how strong the light around it is.
pub(crate) fn popover(glow: f32) -> Div {
    let glass = |d: Div| {
        d.bg(ca("glass-top", 0.9)).shadow(vec![
            BoxShadow::new(px(0.0), px(1.0), rgba(0xffec_d61f).into()).inset(),
            BoxShadow::new(px(0.0), px(0.0), ca("accent-soft", 0.32)).spread_radius(px(1.0)),
            BoxShadow::new(px(0.0), pt(12.0), black().opacity(0.55)).blur_radius(pt(32.0)),
            BoxShadow::new(px(0.0), px(0.0), ca("accent", glow)).blur_radius(pt(24.0)),
        ])
    };
    div()
        .occlude()
        .map(|d| if hand::own() { d.border_1().as_float() } else { glass(d) })
        .font_family(orbiterm_ui::shape::sans())
        .font_weight(FontWeight::NORMAL)
        .text_size(pt(12.0))
        .text_color(c("txt2"))
        .whitespace_normal()
}

/// The ground of the small menus and boxes over a note, and of the AI card.
pub(crate) fn ground() -> Background {
    linear_gradient(170.0, linear_color_stop(ca("glass-top", 0.97), 0.0), linear_color_stop(ca("surface", 0.98), 0.6))
}

/// A part of a card under a line, which is one of dashes where all is characters.
pub(crate) fn parted<D: Styled + ParentElement>(d: D) -> D {
    match hand::over_row() {
        Some(dashes) => d.relative().child(dashes),
        None => d.border_t_1().border_color(crate::hair()),
    }
}

/// How a card hangs on its button.
pub(crate) struct Hang {
    pub width: f32,
    /// How far it reaches past the button's right edge.
    pub past: f32,
    /// It may stand over the button when there is no room under it.
    pub over: bool,
    /// The arrow's rim. With `behind` the card lies over the arrow's foot, and its tip is sharp.
    pub rim: Hsla,
    pub behind: bool,
}

/// `card` under the element this is put in, whole in the window: one with more in it than there is room for has to scroll
/// (it gets the room as its height).
pub(crate) fn hang(card: impl IntoElement, how: Hang) -> impl IntoElement {
    let mut card = card.into_any_element();
    canvas(
        move |mark, window, cx| {
            let (view, edge, gap) = (window.viewport_size(), px(8.0), pt(9.0));
            let w = pt(how.width).min(view.width - edge * 2.0);
            let wide = AvailableSpace::Definite(w);
            let mut h = card.layout_as_root(size(wide, AvailableSpace::MinContent), window, cx).height;
            let (under, above) = (view.height - edge - mark.bottom() - gap, mark.top() - gap - edge);
            let below = !how.over || h <= under || under >= above;
            let room = (if below { under } else { above }).max(pt(48.0));
            if h > room {
                h = card.layout_as_root(size(wide, AvailableSpace::Definite(room)), window, cx).height;
            }
            let x = (mark.right() - w + pt(how.past)).min(view.width - edge - w).max(edge).round();
            let y = (if below { mark.bottom() + gap } else { mark.top() - gap - h }).round();
            card.prepaint_at(point(x, y), window, cx);
            let tip = mark.center().x.clamp(x + pt(14.0), x + w - pt(14.0)).round();
            (card, point(tip, if below { y } else { y + h }), if below { -1.0 } else { 1.0 })
        },
        move |_, (mut card, foot, way), window, cx| {
            if how.behind {
                arrow(foot, way, &how, window);
            }
            card.paint(window, cx);
            if !how.behind {
                arrow(foot, way, &how, window);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// A square of 10 on its corner, half of it outside the card; `way`: -1 up, 1 down. The frames of the two themes have none.
fn arrow(foot: Point<Pixels>, way: f32, how: &Hang, window: &mut Window) {
    if hand::own() {
        return;
    }
    let half = pt(10.0 * std::f32::consts::FRAC_1_SQRT_2);
    let mut draw = |out: Pixels, back: bool, color: Hsla| {
        // The tip is as round as css draws `border-radius: 2px` on the turned square.
        let cut = if how.behind { px(0.0) } else { pt(2.0 * std::f32::consts::FRAC_1_SQRT_2) };
        let tip = |dx: Pixels, dy: Pixels| foot + point(dx, dy * way);
        let mut path = PathBuilder::fill();
        path.move_to(tip(-half - out, px(0.0)));
        path.line_to(tip(-cut, half + out - cut));
        path.curve_to(tip(cut, half + out - cut), tip(px(0.0), half + out));
        path.line_to(tip(half + out, px(0.0)));
        if back {
            path.line_to(tip(px(0.0), -half));
        }
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    draw(px(std::f32::consts::SQRT_2), false, how.rim);
    draw(px(0.0), !how.behind, c("glass-top"));
}

/// The way a card comes: `cubic-bezier(0.22, 1, 0.36, 1)`.
pub(crate) fn out(t: f32) -> f32 {
    orbiterm_ui::ease::bezier(0.22, 1.0, 0.36, 1.0, t)
}

/// One of the buttons side by side in a small bar over the note, as the two themes have them.
pub(crate) fn band_key(d: Stateful<Div>) -> Stateful<Div> {
    d.min_h(pt(24.0)).text_color(c("accent")).hover(|s| s.bg(hand::pick(0.0)).text_color(hand::on()))
}

/// The page's own tooltip (`data-tip`), under the middle of what is at `place`, or over it where there is no room. "What is ·
/// what a click does" is a line for each, the first one lit.
pub(crate) fn tip_at(place: ButtonPlace, text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip { place: place.clone(), text: text.clone() }).into()
}

struct Tip {
    place: ButtonPlace,
    text: SharedString,
}

impl Render for Tip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (is, does) = self.text.split_once(" · ").map_or((&*self.text, None), |(is, does)| (is, Some(does.to_owned())));
        let (b, gap) = (self.place.bounds(), px(6.0));
        let high = pt(if does.is_some() { 41.8 } else { 25.4 }) + px(2.0);
        let over = b.bottom() + gap + high > window.viewport_size().height - gap;
        let (at, anchor) = if over { (point(b.center().x, b.top() - gap), Anchor::BottomCenter) } else { (point(b.center().x, b.bottom() + gap), Anchor::TopCenter) };
        let body = div()
            .px(pt(9.0))
            .py(pt(5.0))
            .border_1()
            .border_color(c("accent-soft"))
            .bg(ca("surface", 0.94))
            .shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.3)).blur_radius(pt(24.0))])
            .text_color(c("txt"))
            .font_family(orbiterm_ui::mono())
            .text_size(pt(11.0))
            .line_height(pt(15.4))
            .whitespace_nowrap()
            .as_float()
            .child(div().text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD).child(is.to_owned()))
            .children(does.map(|does| div().mt(pt(1.0)).child(does)))
            .backdrop(16.0, 1.4, px(0.0));
        anchored().position(at).anchor(anchor).snap_to_window_with_margin(gap).child(body)
    }
}
