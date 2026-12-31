//! The theme's colours on the map (readTheme of theme.js), read from the app's theme.
use super::util::{Rgb8, from_hsl, get_hsl, to_rgb8};
use crate::sim::colors::Colors;
use crate::sim::plan::Plan;
use orbiterm_base::themes::Theme;
use orbiterm_gpu::scene::Color;

// The default theme's tokens: the map was drawn in its orange.
const DEFAULT_ACCENT: u32 = 0xf88008;

/// What the map is drawn in: light, as it always was, or a theme's own way (`--map`): characters, or small squares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Drawn {
    #[default]
    Light,
    Letters,
    Dots,
}

impl Drawn {
    /// Cut into cells: what has words on it is then drawn over them.
    pub fn in_cells(self) -> bool {
        self != Drawn::Light
    }
    pub fn plan(self) -> Plan {
        if self == Drawn::Dots { Plan::Disc } else { Plan::Atom }
    }
}

#[derive(Clone, Debug)]
pub struct MapTheme {
    /// Changes when anything the map draws from changes (compare to see a theme change).
    pub key: String,
    pub drawn: Drawn,
    pub colors: Colors,
    pub accent: Color,
    pub soft: Color,
    pub txt: Color,
    pub txt2: Color,
    pub hi: Color,
    /// The space behind everything.
    pub bg: Color,
    turn: f32,
    sat: f32,
}

impl MapTheme {
    /// A warm colour of the default theme's in the accent's hue: turned as far as the accent is from the default one,
    /// as saturated as the accent is next to it, and as light as it was.
    pub fn tint(&self, c: Color) -> Color {
        let (h, s, l) = get_hsl(c);
        from_hsl(((h + self.turn) % 1.0 + 1.0) % 1.0, (s * self.sat).min(1.0), l)
    }
    pub fn tint_hex(&self, hex: u32) -> Color {
        self.tint(Color::hex(hex))
    }
    /// The ground under words drawn over the map: the map's, a little seen through.
    pub fn ground(&self) -> (Rgb8, f32) {
        (to_rgb8(self.bg), 0.9)
    }
}

fn col(t: &Theme, token: &str) -> Color {
    let c = t.rgb(token);
    Color::srgb(c.r as f32, c.g as f32, c.b as f32)
}

/// The tools', states', sessions' and context's colours by the theme's tokens, for a map drawn its own way.
fn own_colors(t: &Theme) -> Colors {
    let hex = |token: &str| {
        let [r, g, b] = to_rgb8(col(t, token)).map(u32::from);
        r << 16 | g << 8 | b
    };
    Colors {
        tools: ["sky", "blue", "green", "lime", "amber", "orange", "violet", "magenta", "lavender"].map(hex),
        states: ["accent", "warn", "cyan", "dim2"].map(hex),
        sessions: ["hue0", "hue1", "hue2", "hue3", "hue4", "hue5", "hue6", "hue7", "hue8", "hue9"].map(hex),
        context: ["accent", "amber", "red"].map(hex),
    }
}

pub fn read_theme(t: &Theme) -> MapTheme {
    let key = ["accent", "accent-soft", "txt", "txt2", "hi", "deep-rgb", "map"].iter().map(|k| t.tokens.get(&format!("--{k}")).cloned().unwrap_or_default()).collect::<Vec<_>>().join("|");
    let drawn = match t.tokens.get("--map").map(String::as_str) {
        Some("ascii") => Drawn::Letters,
        Some("dots") => Drawn::Dots,
        _ => Drawn::Light,
    };
    let (accent, deep) = (col(t, "accent"), col(t, "deep"));
    let (base, a) = (get_hsl(Color::hex(DEFAULT_ACCENT)), get_hsl(accent));
    MapTheme {
        key,
        drawn,
        colors: if drawn.in_cells() { own_colors(t) } else { Colors::default() },
        accent,
        soft: col(t, "accent-soft"),
        txt: col(t, "txt"),
        txt2: col(t, "txt2"),
        hi: col(t, "hi"),
        // Darker still than the theme's deepest shade; in cells as the rest of the app has it.
        bg: if drawn.in_cells() { deep } else { deep.scale(0.6) },
        turn: a.0 - base.0,
        sat: if base.1 != 0.0 { a.1 / base.1 } else { 1.0 },
    }
}
