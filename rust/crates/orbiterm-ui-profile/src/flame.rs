//! Flames for the tiers (fire.js, the API's fire.ts): the mark beside a name, and the tongues that burn along the foot of a card
//! behind its text. Tier 1 is the orange flame of the day's top fifth, tier 2 the blue-white hottest one (five fire days in a
//! week).
//!
//! The tongues themselves are `orbiterm_flame::flame` (the roadmap's reward and the full-screen flames burn with the same shader).

use crate::common::{self, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_ui::{c, hand, sysmono, tip};

pub use orbiterm_flame::flame;

pub const GLYPH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 12"><path fill="#000" d="M5 0c.4 2.2 3.8 3.6 3.8 7.2A3.8 3.8 0 0 1 1.2 7.2c0-1.6.8-2.6 1.6-3.2-.1 1.2.4 2 1.1 2.4C3.6 4.2 4.2 2 5 0z"/></svg>"##;

/// What a tier says: its tooltip and its words for VoiceOver.
pub fn words(fire: i64) -> String {
    t(if fire >= 2 { "leaderboard.fire.hottestShort" } else { "leaderboard.fire.todayLong" })
}

/// The small flame beside a name: orange, or blue with a 5 for the hottest.
pub fn mark(fire: i64, cx: &mut App) -> Stateful<Div> {
    let (ink, light, strength) = if fire >= 2 { (0x9fd0ff, 0x5aa0ff, 0.9) } else { (0xff9a1f, 0xff780a, 0.8) };
    if hand::own() {
        let color = c(if fire >= 2 { "sky" } else { "warn" });
        return div()
            .id("flame")
            .flex()
            .flex_none()
            .items_center()
            .gap(u(2.0))
            .role(Role::Image)
            .aria_label(words(fire))
            .tooltip(tip(words(fire)))
            .child(orbiterm_ui::picture(GLYPH).size(u(16.0)).text_color(color))
            .when(fire >= 2, |d| d.child(div().text_color(color).font_weight(FontWeight::BOLD).text_size(u(11.0)).line_height(u(14.0)).child("5")));
    }
    div()
        .id("flame")
        .flex()
        .flex_none()
        .items_center()
        .gap(u(2.0))
        .role(Role::Image)
        .aria_label(words(fire))
        .tooltip(tip(words(fire)))
        .child(common::shining(GLYPH, (12.0, 14.0), ink, 4.0, light, strength, cx))
        .when(fire >= 2, |d| d.child(div().text_color(rgb(ink)).font_family(sysmono()).font_weight(FontWeight::EXTRA_BOLD).text_size(u(11.0)).line_height(u(14.0)).child("5")))
}
