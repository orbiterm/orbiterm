//! Light the kit's two-colour fills can't show: gradients of more colours, round light, a window's ground, lit edges. The
//! gradients are small pictures stretched over their place; the same text is the same picture (gpui keeps it).
use super::*;
use std::fmt::Write as _;
use std::sync::Arc;

/// Where on the way (0 to 1) which colour stands.
pub(super) type Stop = (f32, Hsla);

fn stops(all: &[Stop]) -> String {
    all.iter().fold(String::new(), |mut out, (at, color)| {
        let o = Rgba::from(*color);
        let byte = |v: f32| (v * 255.0).round() as u8;
        let _ = write!(out, r##"<stop offset="{at}" stop-color="#{:02x}{:02x}{:02x}" stop-opacity="{:.3}"/>"##, byte(o.r), byte(o.g), byte(o.b), o.a);
        out
    })
}

fn picture(svg: String) -> Img {
    img(Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))).absolute().inset_0().size_full().object_fit(ObjectFit::Fill)
}

/// `gradient` (its id is `g`) over a square of `size` rem.
fn square(size: f32, gradient: String) -> Img {
    let px = (size * 24.0).ceil() as u32;
    picture(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="{px}" height="{px}"><defs>{gradient}</defs><rect width="{px}" height="{px}" fill="url(#g)"/></svg>"##))
}

/// Down and a little to the right (css's 155 degrees), as a project's tile is lit.
pub(super) fn molten(size: f32, all: &[Stop]) -> Img {
    square(size, format!(r##"<linearGradient id="g" x1=".29" y1=".05" x2=".71" y2=".95">{}</linearGradient>"##, stops(all)))
}

/// Light from the upper left of a face; `reach`: how far it goes, in widths and in heights.
pub(super) fn round_light(size: f32, reach: (f32, f32), all: &[Stop]) -> Img {
    let (x, y) = reach;
    square(size, format!(r##"<radialGradient id="g" cx="0" cy="0" r="1" gradientTransform="translate(.3 .2) scale({x} {y})">{}</radialGradient>"##, stops(all)))
}

/// An ellipse of accent light that fills its box: `alpha` in its middle, nothing at its edge.
pub fn bloom(alpha: f32) -> Img {
    square(4.0, format!(r##"<radialGradient id="g">{}</radialGradient>"##, stops(&[(0.0, ca("accent", alpha)), (1.0, ca("accent", 0.0))])))
}

/// The molten accent: pale, soft, itself, toward ink.
pub(super) fn accent_stops() -> [Stop; 4] {
    [(0.0, c("accent-pale")), (0.3, c("accent-soft")), (0.64, c("accent")), (1.0, mix(c("accent"), c("ink"), 0.45))]
}

/// The same over a button.
pub fn molten_accent() -> Img {
    molten(4.0, &accent_stops())
}

/// A window starts in the terminal's ground and sinks into the app's.
pub fn win_top() -> Hsla {
    hand::over_page(mix(c("code-bg"), c("bg"), 0.2))
}

pub fn win_bottom() -> Hsla {
    hand::over_page(mix(c("code-bg"), c("bg"), 0.58))
}

/// The ellipse of accent light over a window's top edge, in rem: its middle, its radii, how strong it is.
struct Top {
    x: f32,
    y: f32,
    rx: f32,
    ry: f32,
    alpha: f32,
}

impl Top {
    /// What of it is inside, `w` rem wide; the picture's upper corners are cut by `corner`.
    fn cut(&self, w: f32, corner: f32) -> (Img, f32) {
        let h = self.ry * 0.7 + self.y;
        let light = stops(&[(0.0, ca("accent", self.alpha)), (0.7, ca("accent", 0.0))]);
        let Top { x, y, rx, ry, .. } = self;
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {w} {h}"><defs><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" gradientTransform="translate({x} {y}) scale({rx} {ry})">{light}</radialGradient></defs><path d="M0 {h}V{corner}A{corner} {corner} 0 0 1 {corner} 0H{}A{corner} {corner} 0 0 1 {w} {corner}V{h}Z" fill="url(#g)"/></svg>"##,
            (w * 12.0) as u32,
            (h * 12.0) as u32,
            w - corner,
        );
        (picture(svg), h)
    }
}

/// The ground of a page: from `win_top` down to `win_bottom` with light from above.
pub fn ground() -> Div {
    if hand::own() {
        return div().absolute().inset_0().bg(win_top());
    }
    let top = Top { x: 42.0, y: -6.0, rx: 60.0, ry: 22.0, alpha: 0.14 };
    let (light, h) = top.cut(84.0, 0.0);
    // The picture is a little larger than what shows: at its very edge it would take in what lies beside it in the atlas.
    let light = light.top(relative(-0.02)).left(relative(-0.02)).w(relative(1.04)).h(relative(1.04));
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(down(win_top(), win_bottom()))
        .child(div().absolute().top_0().left(relative(0.62)).ml(r(-42.0)).w(r(84.0)).h(r(h)).overflow_hidden().child(light))
}

/// From nothing down to `color`, which it is from `at` on.
pub fn fade_in(color: Hsla, at: f32) -> Background {
    if hand::own() {
        return color.into();
    }
    linear_gradient(180.0, linear_color_stop(color.opacity(0.0), 0.0), linear_color_stop(color, at))
}

/// The ground of a sheet `w` rem wide with corners of `corner` rem; `share`: the share sheet's light is lower and at the left.
pub fn sheet_ground(w: f32, corner: f32, share: bool) -> Div {
    if hand::own() {
        return ground();
    }
    let top = if share { Top { x: 0.22 * w, y: -5.0, rx: 40.0, ry: 16.0, alpha: 0.2 } } else { Top { x: 0.62 * w, y: -6.0, rx: 60.0, ry: 22.0, alpha: 0.14 } };
    let (light, h) = top.cut(w, corner);
    div().absolute().inset_0().rounded(r(corner)).bg(down(win_top(), win_bottom())).child(div().absolute().top_0().left_0().right_0().h(r(h)).child(light))
}

/// A dashed line of `width` px just inside a box whose own border is as wide and unseen; `corner` in rem, none for a capsule.
/// `dash`: how long a dash and a gap are, in px.
pub fn dashes(width: f32, corner: Option<f32>, color: Hsla, dash: [f32; 2]) -> Canvas<()> {
    let corner = if hand::own() { Some(0.0) } else { corner };
    let paint = move |b: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
        let b = b.inset(px(width / 2.0));
        let half = b.size.width.min(b.size.height) / 2.0;
        let round = corner.map_or(half, |x| (r(x).to_pixels(window.rem_size()) - px(width / 2.0)).clamp(px(0.0), half));
        let mut line = PathBuilder::stroke(px(width)).dash_array(&[px(dash[0]), px(dash[1])]);
        let (left, right, top, bottom) = (b.left(), b.right(), b.top(), b.bottom());
        let radii = point(round, round);
        line.move_to(point(left + round, top));
        for (to, end) in [
            (point(right - round, top), point(right, top + round)),
            (point(right, bottom - round), point(right - round, bottom)),
            (point(left + round, bottom), point(left, bottom - round)),
            (point(left, top + round), point(left + round, top)),
        ] {
            line.line_to(to);
            line.arc_to(radii, px(0.0), false, true, end);
        }
        if let Ok(path) = line.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), paint).absolute().top(px(-width)).bottom(px(-width)).left(px(-width)).right(px(-width))
}

/// A lit upper edge inside a shape, and a shaded lower one when `shade` isn't 0.
pub fn edges(light: Hsla, shade: f32) -> Vec<BoxShadow> {
    if hand::own() {
        return Vec::new();
    }
    let line = |color: Hsla, y: f32| BoxShadow { color, offset: point(px(0.0), px(y)), blur_radius: px(0.0), spread_radius: px(0.0), inset: true };
    let mut out = vec![line(light, 1.0)];
    if shade > 0.0 {
        out.push(line(black().opacity(shade), -1.0));
    }
    out
}

/// What has the keyboard: a bright edge on the Mac, on Windows a ring a little off it.
pub fn focused(s: StyleRefinement) -> StyleRefinement {
    if !cfg!(windows) {
        return s.border_color(c("hi"));
    }
    let ring = |color: Hsla, wide: f32| BoxShadow { color, offset: Point::default(), blur_radius: px(0.0), spread_radius: px(wide), inset: false };
    s.shadow(vec![ring(c("accent-soft"), 4.0), ring(win_top(), 2.0)])
}

/// A colour's shadow: `y` and `blur` (css's: twice the radius SwiftUI is told) in rem.
pub fn shade(color: Hsla, y: f32, blur: f32) -> BoxShadow {
    let px_of = |x: f32| px(x * 16.0 * orbiterm_ui::scope::zoom());
    BoxShadow { color, offset: point(px(0.0), px_of(y)), blur_radius: px_of(blur), spread_radius: px(0.0), inset: false }
}
