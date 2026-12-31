//! The session hexagon, its glow and the subagent drones, drawn into canvas textures.
use super::theme::{Drawn, MapTheme};
use super::util::{Fonts, Rgb8, hex8, paint8, tex_opts};
use crate::sim::base::TAU;
use orbiterm_gpu::canvas::{Align, Baseline, Canvas, Cap, Composite, Join, Paint};
use orbiterm_gpu::scene::Texture;

mod own;

pub const ICON_SIZE: u32 = 256;
pub const ICON_HEX: f32 = 82.0;

/// What the session's picture is drawn from (`s`, `st` and `R`'s helpers of icons.js).
pub struct IconSession {
    /// The name already clipped (`R.clipT(name, 11)`).
    pub name: String,
    /// The state's label and colour; `waiting` puts a `!` in front.
    pub label: String,
    pub color: Rgb8,
    pub waiting: bool,
    /// It waits for you, whatever for.
    pub calls: bool,
    pub ctx: f32,
    pub ctx_max: f32,
    /// `R.ctxColor(pct)` for the context ring's fill.
    pub ctx_color: Rgb8,
    /// The session's colour.
    pub hue: Rgb8,
}

const HALF_PI: f32 = std::f32::consts::FRAC_PI_2;

fn hex_path(x: &mut Canvas, cx: f32, cy: f32, r: f32) {
    x.begin_path();
    for k in 0..6 {
        let a = -HALF_PI + k as f32 * std::f32::consts::PI / 3.0;
        let (px, py) = (cx + a.cos() * r, cy + a.sin() * r);
        if k > 0 {
            x.line_to(px, py);
        } else {
            x.move_to(px, py);
        }
    }
    x.close_path();
}

pub struct SessionIcon {
    pub texture: Texture,
    canvas: Canvas,
    key: String,
}

impl SessionIcon {
    pub fn new() -> SessionIcon {
        let canvas = Canvas::new(ICON_SIZE, ICON_SIZE);
        let texture = canvas.to_texture(tex_opts());
        SessionIcon { texture, canvas, key: String::new() }
    }

    /// Draws again only when what it shows changed.
    pub fn draw(&mut self, fonts: &Fonts, s: &IconSession, theme: &MapTheme) {
        let pct = if s.ctx_max > 0.0 { (s.ctx / s.ctx_max).min(1.0) } else { 0.0 };
        let label = if s.waiting { format!("! {}", s.label) } else { s.label.clone() };
        // 1% rounding on the context ring: the arc's end angle moves by at most ~3.6 degrees, invisible on a 164 px
        // hexagon, and the 256 px texture no longer uploads on every thousand-token tick.
        let key = format!(
            "{}|{}|{:?}|{:.2}|{:?}|{:?}|{:?}|{:?}",
            s.name, label, s.color, pct, s.hue, s.ctx_color, theme.drawn, theme.ground()
        );
        if key == self.key {
            return;
        }
        self.key = key;
        let x = &mut self.canvas;
        x.set_composite(Composite::SourceOver);
        x.clear_rect(0.0, 0.0, ICON_SIZE as f32, ICON_SIZE as f32);
        let (ground, a) = theme.ground();
        match theme.drawn {
            Drawn::Light => hexagon(x, fonts, s, &label, pct),
            Drawn::Letters => own::boxed(x, fonts, s, &label, pct, paint8(ground, a)),
            Drawn::Dots => own::badge(x, fonts, s, &label, pct, paint8(ground, a)),
        }
        self.canvas.update_texture(&self.texture);
    }
}

/// The planet: a hexagon with the name and the state in it, and a ring of how full its context is.
fn hexagon(x: &mut Canvas, fonts: &Fonts, s: &IconSession, label: &str, pct: f32) {
    let (c, r) = (ICON_SIZE as f32 / 2.0, ICON_HEX);
    x.set_line_width(8.0);
    x.set_stroke(Paint::Color([255, 255, 255], 0.08));
    x.begin_path();
    x.arc(c, c, r + 25.0, 0.0, TAU, false);
    x.stroke();
    if pct > 0.0 {
        x.set_stroke(paint8(s.ctx_color, 1.0));
        x.begin_path();
        x.arc(c, c, r + 25.0, -HALF_PI, -HALF_PI + pct * TAU, false);
        x.stroke();
    }
    hex_path(x, c, c, r);
    x.set_fill(Paint::Color([18, 10, 4], 0.96));
    x.fill();
    x.set_line_width(7.0);
    x.set_stroke(paint8(s.color, 1.0));
    x.stroke();
    hex_path(x, c, c, r * 0.74);
    x.set_line_width(3.5);
    x.set_stroke(paint8(s.hue, 0.6));
    x.stroke();
    x.set_text_align(Align::Center);
    x.set_text_baseline(Baseline::Middle);
    let mut fs = 31.0;
    x.set_font(&fonts.bold, fs);
    while fs > 16.0 && x.measure_text(&s.name) > r * 1.62 {
        fs -= 1.0;
        x.set_font(&fonts.bold, fs);
    }
    x.set_fill(paint8(hex8(0xfff8f0), 1.0));
    x.fill_text(&s.name, c, c - r * 0.13);
    let mut ls = 21.0;
    x.set_font(&fonts.regular, ls);
    while ls > 12.0 && x.measure_text(label) > r * 1.62 {
        ls -= 1.0;
        x.set_font(&fonts.regular, ls);
    }
    x.set_fill(paint8(s.color, 1.0));
    x.fill_text(label, c, c + r * 0.31);
}

/// Soft white hexagon outline; tinted and drawn additively behind an icon as its glow.
pub fn hex_glow_texture() -> Texture {
    hex_glow_canvas().to_texture(tex_opts())
}

/// The hexagon glow's picture.
pub fn hex_glow_canvas() -> Canvas {
    let mut x = Canvas::new(ICON_SIZE, ICON_SIZE);
    let m = ICON_SIZE as f32 / 2.0;
    x.set_stroke(Paint::Color([255, 255, 255], 1.0));
    x.set_line_width(10.0);
    for blur in [34.0, 18.0, 8.0] {
        x.set_shadow(blur, ([255, 255, 255], 1.0), (0.0, 0.0));
        hex_path(&mut x, m, m, ICON_HEX);
        x.stroke();
    }
    x
}

pub struct DroneTextures {
    pub running: Texture,
    pub done: Texture,
    pub parked: Texture,
}

/// Subagent hexagons: running, finished and parked variants.
pub fn drone_canvases(fonts: &Fonts) -> [Canvas; 3] {
    let violet = [157, 107, 255];
    let parked = {
        let mut x = Canvas::new(128, 128);
        let (m, r) = (64.0, 40.0);
        hex_path(&mut x, m, m, r);
        x.set_fill(Paint::Color([12, 8, 22], 0.55));
        x.fill();
        x.set_line_width(5.0);
        x.set_stroke(Paint::Color(violet, 0.7));
        x.stroke();
        x.set_fill(Paint::Color(violet, 0.8));
        x.fill_rect(m - 12.0, m - 13.0, 8.0, 26.0);
        x.fill_rect(m + 4.0, m - 13.0, 8.0, 26.0);
        x
    };
    let make = |running: bool| {
        let mut x = Canvas::new(128, 128);
        let (m, r) = (64.0, 40.0);
        hex_path(&mut x, m, m, r);
        x.set_fill(if running { Paint::Color([12, 7, 26], 0.95) } else { Paint::Color([12, 8, 6], 0.9) });
        x.fill();
        x.set_line_width(6.0);
        x.set_stroke(paint8(if running { hex8(0x9d6bff) } else { hex8(0x5c4d40) }, 1.0));
        x.stroke();
        if !running && fonts.bold.has_glyph('\u{2713}') {
            x.set_fill(paint8(hex8(0x3dffa8), 1.0));
            x.set_font(&fonts.bold, 40.0);
            x.set_text_align(Align::Center);
            x.set_text_baseline(Baseline::Middle);
            x.fill_text("\u{2713}", m, m + 2.0);
        } else if !running {
            // The font has no check mark (Consolas): a stroke in its place.
            x.set_stroke(paint8(hex8(0x3dffa8), 1.0));
            x.set_line_width(4.5);
            x.set_line_cap(Cap::Round);
            x.set_line_join(Join::Round);
            x.begin_path();
            x.move_to(m - 8.0, m + 1.0);
            x.line_to(m - 2.0, m + 8.0);
            x.line_to(m + 9.0, m - 8.0);
            x.stroke();
        } else {
            hex_path(&mut x, m, m, r * 0.55);
            x.set_fill(Paint::Color(violet, 0.55));
            x.fill();
        }
        x
    };
    [make(true), make(false), parked]
}

/// Subagent hexagons as textures.
pub fn drone_textures(fonts: &Fonts, theme: &MapTheme) -> DroneTextures {
    let (ground, a) = theme.ground();
    let made = match theme.drawn {
        Drawn::Light => drone_canvases(fonts),
        Drawn::Letters => own::MARKS.map(|(mark, color)| own::small_box(fonts, mark, hex8(color), paint8(ground, a))),
        Drawn::Dots => own::MARKS.map(|(mark, color)| own::small_badge(fonts, mark, hex8(color))),
    };
    let [running, done, parked] = made.map(|c| c.to_texture(tex_opts()));
    DroneTextures { running, done, parked }
}
