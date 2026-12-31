use crate::c;
use gpui::*;

/// How often a turning edge is presented while nothing else moves.
const EDGE_FPS: f32 = 30.0;

/// A dialog's edge, two pixels wide: accent, amber, cyan and back round it, turned by `turn` (0 to 1).
pub fn edge(turn: f32) -> impl IntoElement {
    ring(turn, 12.0, 2.0)
}

/// The same for a box with this corner radius and a line this wide.
pub fn ring(turn: f32, radius: f32, width: f32) -> impl IntoElement {
    conic(Vec::new(), turn, 0.0, radius, width)
}

/// (The themes with a hand of their own have frames that stand still, and none of these.) An edge of your own colours (first to last, evenly round the box), turning once in `seconds` (0 for one that stays at
/// `turn`). The window presents it by itself, so only the angle changes; it stands still with reduced motion.
pub fn conic(colors: Vec<Hsla>, turn: f32, seconds: f32, radius: f32, width: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, window, cx| {
            if crate::hand::own() {
                return;
            }
            let own = [c("accent"), c("amber"), c("cyan"), c("accent")];
            let colors = if colors.is_empty() { &own[..] } else { &colors[..] };
            let seconds = if cx.reduce_motion() { 0.0 } else { seconds };
            window.paint_ring(b, px(radius), px(width), colors, turn, seconds, EDGE_FPS);
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// An edge that turns with time, `seconds` for one round (the pages' `cw-spin`), all of them in step.
pub fn turning(seconds: f32, radius: f32, width: f32) -> impl IntoElement {
    conic(Vec::new(), 0.0, seconds, radius, width)
}

/// `turning` laid over a box's own border.
pub fn over_border_turning(seconds: f32, radius: f32, width: f32, border: f32) -> Div {
    div().absolute().top(px(-border)).left(px(-border)).right(px(-border)).bottom(px(-border)).child(turning(seconds, radius, width))
}
