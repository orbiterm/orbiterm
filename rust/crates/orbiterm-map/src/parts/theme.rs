//! The theme's colours on the map (readTheme of theme.js), read from the app's theme.
use super::util::{from_hsl, get_hsl};
use orbiterm_base::themes::Theme;
use orbiterm_gpu::scene::Color;

// The default theme's tokens: the map was drawn in its orange.
const DEFAULT_ACCENT: u32 = 0xf88008;

#[derive(Clone, Debug)]
pub struct MapTheme {
    /// Changes when anything the map draws from changes (compare to see a theme change).
    pub key: String,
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
}

fn col(t: &Theme, token: &str) -> Color {
    let c = t.rgb(token);
    Color::srgb(c.r as f32, c.g as f32, c.b as f32)
}

impl MapTheme {
    /// From the theme's colours (accent, accent-soft, txt, txt2, hi, deepest shade).
    pub fn new(key: String, accent: Color, soft: Color, txt: Color, txt2: Color, hi: Color, deep: Color) -> MapTheme {
        let base = get_hsl(Color::hex(DEFAULT_ACCENT));
        let a = get_hsl(accent);
        MapTheme {
            key,
            accent,
            soft,
            txt,
            txt2,
            hi,
            bg: deep.scale(0.6),
            turn: a.0 - base.0,
            sat: if base.1 != 0.0 { a.1 / base.1 } else { 1.0 },
        }
    }
}

pub fn read_theme(t: &Theme) -> MapTheme {
    let key = ["accent", "accent-soft", "txt", "txt2", "hi", "deep-rgb"]
        .iter()
        .map(|k| t.tokens.get(&format!("--{k}")).cloned().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("|");
    MapTheme::new(key, col(t, "accent"), col(t, "accent-soft"), col(t, "txt"), col(t, "txt2"), col(t, "hi"), col(t, "deep"))
}
