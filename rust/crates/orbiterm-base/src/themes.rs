//! The colour themes: themes.json holds each one's terminal palette and accent, and every other colour of the app is made
//! from them, under the same token names the pages' CSS uses (`--accent`, `--txt2`…).

use crate::color::Rgb;
use parking_lot::RwLock;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, OnceLock};

#[derive(Clone, Debug, Deserialize)]
pub struct ThemeSpec {
    pub id: String,
    pub name: String,
    pub bg: String,
    pub fg: String,
    pub cursor: String,
    pub selection: String,
    pub accent: String,
    pub ansi: Vec<String>,
    #[serde(default)]
    pub ui: BTreeMap<String, String>,
    /// Neon text, as SynthWave '84's "glow" does in VS Code.
    #[serde(default)]
    pub glow: bool,
}

pub struct Theme {
    pub spec: ThemeSpec,
    pub tokens: BTreeMap<String, String>,
    colors: HashMap<String, Rgb>,
}

impl Theme {
    fn new(spec: ThemeSpec) -> Theme {
        let mut tokens = derive(&spec);
        tokens.extend(spec.ui.iter().map(|(k, v)| (k.clone(), v.clone())));
        // By name without the dashes; a "-rgb" twin only where the colour itself isn't given.
        let mut colors = HashMap::new();
        for (k, v) in &tokens {
            let Some(c) = Rgb::parse(v) else { continue };
            let name = k.trim_start_matches("--");
            match name.strip_suffix("-rgb") {
                Some(bare) => {
                    colors.entry(bare.to_owned()).or_insert(c);
                }
                None => {
                    colors.insert(name.to_owned(), c);
                }
            }
        }
        Theme { spec, tokens, colors }
    }

    /// A token's colour, without its dashes ("accent"). One that is missing shows as magenta, so it is seen.
    pub fn rgb(&self, token: &str) -> Rgb {
        self.colors.get(token).copied().unwrap_or(Rgb { r: 1.0, g: 0.0, b: 1.0 })
    }

    /// The 16 ANSI colours (normal 0-7, bright 8-15).
    pub fn ansi(&self, i: usize) -> Rgb {
        self.rgb(&format!("a{i}"))
    }
}

static ALL: LazyLock<Vec<Arc<Theme>>> = LazyLock::new(|| {
    let specs: Vec<ThemeSpec> = serde_json::from_str(crate::THEMES_JSON).expect("themes.json");
    specs.into_iter().map(|spec| Arc::new(Theme::new(spec))).collect()
});

static CURRENT: LazyLock<RwLock<Arc<Theme>>> = LazyLock::new(|| RwLock::new(chosen()));
static WATCH: OnceLock<fn(&Theme)> = OnceLock::new();

/// Calls `f` with the theme the app shows, now and each time that is another one.
pub fn watch(f: fn(&Theme)) {
    let _ = WATCH.set(f);
    f(&current());
}

pub fn all() -> &'static [Arc<Theme>] {
    &ALL
}

fn find(id: &str) -> Option<Arc<Theme>> {
    ALL.iter().find(|t| t.spec.id == id).cloned()
}

/// The theme the user keeps (the default one until they pick).
pub fn chosen() -> Arc<Theme> {
    crate::prefs::string("theme").and_then(|id| find(&id)).unwrap_or_else(|| ALL[0].clone())
}

/// What the app shows: the chosen theme, or the one being previewed.
pub fn current() -> Arc<Theme> {
    CURRENT.read().clone()
}

/// Shows a theme without keeping it.
pub fn preview(id: &str) -> bool {
    let Some(theme) = find(id) else { return false };
    show(theme);
    true
}

/// Shows `theme`, one `current` or `dressed` gave.
pub fn show(theme: Arc<Theme>) {
    if let Some(watch) = WATCH.get() {
        watch(&theme);
    }
    *CURRENT.write() = theme;
}

/// The shown theme in the colours of another: its own font and shapes stay, and with `grounds` its own grounds too.
pub fn dressed(colors: &str, grounds: bool) -> Arc<Theme> {
    static LAST: RwLock<Option<(String, Arc<Theme>)>> = RwLock::new(None);
    let (shown, theirs) = (current(), find(colors).unwrap_or_else(|| ALL[0].clone()));
    if let Some((of, theme)) = &*LAST.read()
        && *of == theirs.spec.id
        && theme.spec.id == shown.spec.id
    {
        return theme.clone();
    }
    let mut colors = theirs.colors.clone();
    if grounds {
        for name in ["bg", "surface", "panel", "deep"] {
            colors.insert(name.to_owned(), shown.rgb(name));
        }
        // Its lines are drawn from this one, about half of it: theirs are their accent, see-through.
        colors.insert("rule".to_owned(), shown.rgb("panel").mix(theirs.rgb("accent"), 0.55));
    }
    let theme = Arc::new(Theme { spec: shown.spec.clone(), tokens: theirs.tokens.clone(), colors });
    *LAST.write() = Some((theirs.spec.id.clone(), theme.clone()));
    theme
}

pub fn choose(id: &str) -> bool {
    if !preview(id) {
        return false;
    }
    crate::prefs::set("theme", id);
    true
}

/// Every token from the palette: the surfaces are the terminal's background darkened, the text's shades lie between its
/// text and background, the meaning colours are its ANSI colours, and the lines, highlights and buttons are the accent.
fn derive(s: &ThemeSpec) -> BTreeMap<String, String> {
    let (black, white) = (Rgb::BLACK, Rgb::WHITE);
    let bg = Rgb::parse(&s.bg).unwrap_or(black);
    let fg = Rgb::parse(&s.fg).unwrap_or(white);
    let accent = Rgb::parse(&s.accent).unwrap_or(white);
    let n: Vec<Rgb> = (0..16).map(|i| s.ansi.get(i).and_then(|c| Rgb::parse(c)).unwrap_or(fg)).collect();
    // A bright colour that is only a grey, or the same as the normal one, is the normal one lightened.
    let bright = |i: usize| {
        let (normal, b) = (n[i], n[i + 8]);
        if b.lab().chroma() < normal.lab().chroma() * 0.5 || normal.same(b) { normal.mix(white, 0.18) } else { b }
    };
    let mut t: BTreeMap<&str, Rgb> = BTreeMap::new();
    t.insert("bg", bg.mix(black, 0.45));
    t.insert("deep", bg.mix(black, 0.8));
    t.insert("surface", bg.mix(black, 0.32));
    t.insert("panel", bg.mix(black, 0.18));
    t.insert("glass-top", bg.mix(accent, 0.12));
    t.insert("bloom", bg.mix(black, 0.12));
    t.insert("accent", accent);
    t.insert("accent-soft", accent.mix(white, 0.35));
    t.insert("accent-pale", accent.mix(white, 0.65));
    t.insert("txt", fg);
    t.insert("hi", fg.mix(white, 0.5));
    t.insert("title", fg.mix(white, 0.25));
    t.insert("txt2", fg.mix(bg, 0.15));
    t.insert("txt3", fg.mix(bg, 0.3));
    t.insert("dim", fg.mix(bg, 0.45));
    t.insert("faint", fg.mix(bg, 0.58));
    t.insert("dim2", fg.mix(bg, 0.72));
    let (dark, light) = (bg.mix(black, 0.6), fg.mix(white, 0.6));
    t.insert("ink", if accent.contrast(dark) >= accent.contrast(light) { dark } else { light });
    t.insert("red", n[1]);
    t.insert("red-soft", n[1].mix(white, 0.35));
    t.insert("warn", if n[1].same(bright(1)) { n[1].mix(n[5], 0.3) } else { bright(1) });
    t.insert("green", n[2]);
    t.insert("amber", n[3]);
    t.insert("blue", n[4]);
    t.insert("violet", n[5]);
    // "Your turn" must not look like "working" (the accent): with an accent of the cyan's hue it goes green.
    t.insert("cyan", if accent.lab().hue_distance(n[6].lab()) < 30.0 { n[2] } else { n[6] });
    t.insert("lime", if n[2].same(bright(2)) { n[2].mix(n[3], 0.4) } else { bright(2) });
    t.insert("sky", if n[4].same(bright(4)) { n[4].mix(n[6], 0.5) } else { bright(4) });
    t.insert("magenta", if n[5].same(bright(5)) { n[5].mix(n[1], 0.3) } else { bright(5) });
    t.insert("orange", n[1].mix(n[3], 0.5));
    t.insert("lavender", n[5].mix(fg, 0.5));
    t.insert("idle-deep", t["bg"].mix(t["cyan"], 0.08));
    t.insert("ended", fg.mix(bg, 0.62));
    t.insert("ended-deep", t["dim2"].mix(t["bg"], 0.6));
    const HUES: [(&str, &str); 10] = [
        ("hue0", "accent-soft"), ("hue1", "cyan"), ("hue2", "violet"), ("hue3", "green"), ("hue4", "orange"),
        ("hue5", "blue"), ("hue6", "amber"), ("hue7", "lime"), ("hue8", "magenta"), ("hue9", "txt"),
    ];
    for (hue, from) in HUES {
        t.insert(hue, t[from]);
    }
    t.insert("code-bg", bg);
    t.insert("code-fg", fg);
    t.insert("code-cursor", Rgb::parse(&s.cursor).unwrap_or(fg));
    let selection = Rgb::parse(&s.selection).unwrap_or(accent);
    t.insert("selection", selection);
    t.insert("selection-text", if selection.luminance() > 0.4 { bg } else { fg });
    t.insert("caret-text", bg);

    const ONLY_RGB: [&str; 4] = ["deep", "surface", "panel", "glass-top"];
    const ALSO_RGB: [&str; 11] = ["bg", "accent", "accent-soft", "violet", "cyan", "warn", "amber", "red", "green", "dim2", "ink"];
    let mut out = BTreeMap::new();
    for (k, c) in t {
        let only = ONLY_RGB.contains(&k);
        if !only {
            out.insert(format!("--{k}"), c.hex());
        }
        if only || ALSO_RGB.contains(&k) {
            out.insert(format!("--{k}-rgb"), c.triplet());
        }
    }
    for (i, c) in n.iter().enumerate() {
        out.insert(format!("--a{i}"), c.hex());
    }
    out
}
