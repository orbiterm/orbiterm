//! Pieces of window chrome that several screens share.

use crate::{ca, front, hand, motion::phase};
use gpui::prelude::*;
use gpui::*;
use std::sync::OnceLock;
use std::time::Duration;

/// `repeating-linear-gradient(90deg, glow .07 0 1px, transparent 1px 18px)` of a title bar (`.pk-title`, `.cw-title`):
/// a line every 18 px, moving right once in 3 s (`cw-grid`). The window moves it, without anything drawn again; it stands still
/// while another app is in front. Put it as the first child of a `relative` bar. `unit`: one css pixel of that page.
pub fn title_grid(unit: Pixels) -> TitleGrid {
    TitleGrid(unit)
}

#[derive(IntoElement)]
pub struct TitleGrid(Pixels);

/// Between two lines, and how many of them one picture has; the pictures lie side by side.
const STEP: f32 = 18.0;
const LINES: usize = 32;

fn picture() -> &'static str {
    static SVG: OnceLock<String> = OnceLock::new();
    SVG.get_or_init(|| {
        let lines: String = (0..LINES).map(|i| format!(r#"<rect x="{}" width="1" height="40"/>"#, i as f32 * STEP)).collect();
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} 40">{lines}</svg>"#, LINES as f32 * STEP)
    })
}

impl RenderOnce for TitleGrid {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if hand::own() {
            return div().into_any_element();
        }
        const PERIOD: Duration = Duration::from_secs(3);
        let moves = front::app(window, cx);
        let scale = f32::from(self.0);
        let color = ca("accent", 0.07);
        canvas(
            move |b, window, cx| {
                let (one, tall) = (LINES as f32 * STEP * scale, 40.0 * scale);
                let pose = |at: f32| {
                    let up = size(1.0, f32::from(b.size.height) / tall);
                    Transformation::scale(up).with_translation(point(px(at * STEP * scale), (b.size.height - px(tall)) / 2.0))
                };
                let count = ((f32::from(b.size.width) + STEP * scale) / one).ceil() as usize;
                let lines = (0..count).map(|i| {
                    let light = svg().data(picture().as_bytes()).absolute().top_0().left(px(i as f32 * one - STEP * scale)).w(px(one)).h(px(tall)).text_color(color);
                    if moves {
                        light.with_timed_transformation(TimedTransformation::new(PERIOD).from(pose(0.0)).to(pose(1.0)).with_max_fps(30.0).always())
                    } else {
                        light.with_transformation(pose(phase(PERIOD)))
                    }
                });
                let mut lines = div().relative().size_full().overflow_hidden().children(lines).into_any_element();
                lines.prepaint_as_root(b.origin, b.size.map(AvailableSpace::Definite), window, cx);
                lines
            },
            |_, mut lines, window, cx| lines.paint(window, cx),
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }
}
