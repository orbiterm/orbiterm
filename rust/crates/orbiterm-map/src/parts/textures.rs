//! The soft white disc every glow uses.
use orbiterm_gpu::canvas::{Canvas, Paint};
use orbiterm_gpu::scene::{Texture, TextureOptions};

/// Soft white disc; materials tint it.
pub fn glow_texture() -> Texture {
    let s = 128.0;
    let mut c = Canvas::new(128, 128);
    let w = [255, 255, 255];
    c.set_fill(Paint::Radial {
        c0: (s / 2.0, s / 2.0),
        r0: 0.0,
        c1: (s / 2.0, s / 2.0),
        r1: s / 2.0,
        stops: vec![(0.0, w, 1.0), (0.16, w, 0.72), (0.42, w, 0.16), (1.0, w, 0.0)],
    });
    c.fill_rect(0.0, 0.0, s, s);
    c.to_texture(TextureOptions { anisotropy: 1, flip_y: true, ..Default::default() })
}
