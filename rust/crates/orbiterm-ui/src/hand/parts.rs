//! The parts of a screen that the two themes put together otherwise: a panel's header, a switch, how something stands, a section's name.

use super::{Looks, on};
use crate::scope::cpx;
use crate::shape::{self, Hand, hand};
use crate::{c, ca, em, glow, line, mono};
use gpui::prelude::*;
use gpui::*;
use std::time::Duration;

/// A round light: what stands before a title in Marcus7z.
pub fn round_light(side: Pixels, color: Hsla) -> impl IntoElement {
    canvas(|_, _, _| {}, move |b, _, window, _| keep_round(|| window.paint_quad(fill(b, color).corner_radii(b.size.width / 2.0)))).flex_none().size(side)
}

/// What stands in a panel's header.
pub struct Header {
    name: SharedString,
    /// The panel's own colour.
    tone: Hsla,
    /// The name as it was written, not in capitals: a note's.
    written: bool,
    /// A light round its letters.
    lit: bool,
    /// The space between the letters of a Marcus7z title; in a low panel there is less.
    wide: f32,
    meta: Option<AnyElement>,
    tools: Vec<AnyElement>,
    /// The title as the screen made it, where it is a button too.
    made: Option<AnyElement>,
}

impl Header {
    /// A header with a title that `Header::title` made, and that the screen gave something to do.
    pub fn of(title: impl IntoElement) -> Header {
        Header { made: Some(title.into_any_element()), ..Header::new("") }
    }

    pub fn new(name: impl Into<SharedString>) -> Header {
        Header { name: name.into(), tone: c(if hand() == Hand::Blocks { "violet" } else { "accent" }), written: false, lit: false, wide: 0.3, meta: None, tools: Vec::new(), made: None }
    }

    pub fn tone(self, tone: Hsla) -> Header {
        Header { tone, ..self }
    }

    pub fn written(self) -> Header {
        Header { written: true, ..self }
    }

    /// Its letters stand in a light of their colour: over the map.
    pub fn lit(self) -> Header {
        Header { lit: true, ..self }
    }

    pub fn close_letters(self) -> Header {
        Header { wide: 0.06, ..self }
    }

    /// What it counts, at the right.
    pub fn meta(self, meta: impl IntoElement) -> Header {
        Header { meta: Some(meta.into_any_element()), ..self }
    }

    /// Its buttons, after that.
    pub fn tools(self, tools: Vec<AnyElement>) -> Header {
        Header { tools, ..self }
    }

    /// The name alone: capitals in its colour, or white ones far apart.
    pub fn title(&self) -> AnyElement {
        let text = if self.written { self.name.to_string() } else { shape::upper(&self.name) };
        let title = div().flex().flex_none().items_center().font_family(mono()).font_weight(FontWeight::BOLD);
        if self.written {
            // Somebody's own words: as long as they are, so they give way, and no light.
            let color = if hand() == Hand::Blocks { c("hi") } else { self.tone };
            return title.flex_shrink(1.0).min_w_0().text_color(color).child(crate::one_line(text)).into_any_element();
        }
        match hand() {
            Hand::Blocks => title.text_color(c("hi")).child(shape::spaced(&text, self.wide)),
            _ if self.lit => title.text_color(self.tone).child(glow::title(text, 9.0, self.tone.opacity(0.45)).spaced(0.06)),
            _ => title.text_color(self.tone).child(shape::spaced(&text, 0.06)),
        }
        .into_any_element()
    }

    /// Puts it into `strip`, the header's row, and gives that its height. LuNiZz: ── TITLE ───── what it counts ──, the panel's top line.
    pub fn into_strip<E: ParentElement + Styled>(self, strip: E) -> E {
        let title = if self.made.is_some() { self.made } else { Some(self.title()) };
        let characters = hand() == Hand::Characters;
        let stroke = move || div().h(cpx(1.0)).bg(line());
        let strip = strip.relative().flex().flex_none().items_center().border_0();
        let meta = self.meta.map(|meta| div().flex().min_w_0().flex_shrink(1.0).text_size(em(0.9)).text_color(c(if characters { "txt2" } else { "dim" })).child(meta));
        if characters {
            // The strokes are at half of the header's 19 px; the frame of the panel goes on from their ends.
            strip
                .h(cpx(19.0))
                .gap(cpx(7.0))
                .pr(cpx(15.0))
                .child(stroke().flex_none().w(cpx(9.0)).ml(px(-1.0)))
                .children(title)
                .child(stroke().flex_1().min_w(cpx(10.0)))
                .children(meta)
                .children(self.tools)
                .child(stroke().absolute().right(px(-1.0)).top(cpx(9.0)).w(cpx(10.0)))
        } else {
            let light = round_light(cpx(7.0), self.tone);
            strip.h(cpx(28.0)).gap(cpx(9.0)).pt(cpx(4.0)).pr(cpx(12.0)).pl(cpx(10.0)).child(light).children(title).child(div().flex_1()).children(meta).children(self.tools)
        }
    }
}

/// A switch: `[x]` and `[ ]`, or a track with a square that is at the end where it is on. None in the other themes.
pub fn switch(is_on: bool) -> Option<Div> {
    switch_in(is_on, c("accent"))
}

/// The same with its own colour when on.
pub fn switch_in(is_on: bool, lit: Hsla) -> Option<Div> {
    match hand() {
        Hand::Usual => None,
        Hand::Characters => Some(
            div()
                .flex_none()
                .whitespace_nowrap()
                .font_family(mono())
                .font_weight(FontWeight::BOLD)
                .text_color(if is_on { lit } else { c("txt3") })
                .child(if is_on { "[x]" } else { "[ ]" }),
        ),
        Hand::Blocks => {
            let color = if is_on { lit } else { c("txt3") };
            let knob = div().absolute().top(cpx(2.0)).size(cpx(10.0)).bg(color);
            let track = div().relative().flex_none().w(cpx(30.0)).h(cpx(16.0)).border_1().border_color(color);
            Some(track.when(is_on, |d| d.bg(lit.opacity(0.2))).child(if is_on { knob.right(cpx(2.0)) } else { knob.left(cpx(2.0)) }))
        }
    }
}

/// What stands before the words in a field: `>`, or a caret, and a magnifier in one that searches. None in the other themes.
pub fn prompt(searches: bool) -> Option<Div> {
    let sign = |sign: &'static str, color| div().flex_none().font_family(mono()).font_weight(FontWeight::BOLD).text_color(color).child(sign);
    match hand() {
        Hand::Usual => None,
        Hand::Characters => Some(sign(">", c("warn")).mr(cpx(6.0))),
        Hand::Blocks if searches => Some(div().flex_none().mr(cpx(6.0)).child(crate::picture(crate::icons::FIND).size(cpx(16.0)).text_color(on()))),
        Hand::Blocks => Some(sign("▏", on()).mr(cpx(2.0))),
    }
}

/// What an empty place says, behind a prompt; `caret`: one waits after it. None in the other themes.
pub fn waits(text: &str, caret: bool) -> Option<StyledText> {
    let (sign, color) = match hand() {
        Hand::Usual => return None,
        Hand::Characters => ("> ", c("orange")),
        Hand::Blocks => ("\u{25aa} ", c("violet")),
    };
    let lit = |color: Hsla| HighlightStyle { color: Some(color), font_weight: Some(FontWeight::BOLD), ..HighlightStyle::default() };
    let mut whole = format!("{sign}{text}");
    let mut styles = vec![(0..sign.len(), lit(color))];
    if caret {
        whole.push(' ');
        styles.push((whole.len()..whole.len() + '\u{2588}'.len_utf8(), lit(c("orange"))));
        whole.push('\u{2588}');
    }
    Some(StyledText::new(whole).with_highlights(styles))
}

/// A box to tick. None in the other themes.
pub fn check(ticked: bool) -> Option<Div> {
    match hand() {
        Hand::Usual => None,
        Hand::Characters => switch(ticked),
        Hand::Blocks => Some(div().flex_none().text_color(if ticked { c("accent") } else { c("txt3") }).child(if ticked { "\u{25a0}" } else { "\u{25a1}" })),
    }
}

/// One of several of which only one can be on: `(*)` and `( )`.
pub fn one_of(is_on: bool) -> Div {
    div().flex_none().whitespace_nowrap().font_family(mono()).when(!is_on, |d| d.text_color(c("txt3"))).child(if is_on { "(*)" } else { "( )" })
}

/// The sign of a fold: `[-]` and `[+]`, or a small arrow.
pub fn fold_sign(open: bool) -> Div {
    let sign = match (hand(), open) {
        (Hand::Blocks, true) => "\u{25be}",
        (Hand::Blocks, false) => "\u{25b8}",
        (_, true) => "[-]",
        (_, false) => "[+]",
    };
    div().flex_none().font_family(mono()).font_weight(FontWeight::BOLD).line_height(relative(1.2)).child(sign)
}

/// Something is under way: | / - \\ in turn.
pub fn turning(id: impl Into<ElementId>, color: Hsla, cx: &App) -> Div {
    let sign = div().flex_none().w(cpx(8.0)).text_color(color).font_weight(FontWeight::BOLD);
    if cx.reduce_motion() {
        return sign.child("|");
    }
    let turn = Animation::new(Duration::from_millis(480)).repeat();
    div().flex_none().child(sign.with_animation(id, turn, |d, t| d.child(["|", "/", "-", "\\"][(t * 4.0) as usize % 4])))
}

/// How something stands, on its label: a plain bold word in its colour, or a filled tag with dark letters.
pub trait State: Styled + Sized {
    fn as_state(self, color: Hsla) -> Self {
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.p_0().border_0().bg(transparent_black()).text_color(color).font_weight(FontWeight::BOLD),
            Hand::Blocks => self.border_0().px(cpx(5.0)).py(cpx(1.0)).bg(color).text_color(c("ink")).font_weight(FontWeight::BOLD),
        }
    }
}

impl<E: Styled> State for E {}

/// A section's name with its mark before it: `── NAME` in amber, or white letters far apart after a round light. None in the other
/// themes.
pub fn section(name: &str) -> Option<Div> {
    section_in(name, None)
}

/// The same with the light's (or the name's) own colour.
pub fn section_in(name: &str, color: Option<Hsla>) -> Option<Div> {
    let row = div().flex().flex_none().items_center().font_family(mono()).font_weight(FontWeight::BOLD);
    match hand() {
        Hand::Usual => None,
        Hand::Characters => Some(
            row.gap(em(0.5))
                .text_color(color.unwrap_or_else(|| c("amber")))
                .child(div().flex_none().text_color(crate::hair()).font_weight(FontWeight::NORMAL).child("\u{2500}\u{2500}"))
                .child(shape::spaced(name, 0.04)),
        ),
        Hand::Blocks => Some(row.gap(cpx(8.0)).text_color(c("hi")).child(round_light(cpx(7.0), color.unwrap_or_else(|| c("violet")))).child(shape::spaced(name, 0.16))),
    }
}

/// One of a window's or a card's lights as a sign: a red x, an amber -.
pub fn sign(sign: &'static str, color: Hsla) -> Div {
    div().flex().flex_none().justify_center().w(cpx(9.0)).h(cpx(12.0)).font_family(mono()).font_weight(FontWeight::BOLD).text_size(cpx(11.0)).line_height(cpx(12.0)).text_color(color).child(sign)
}

/// A window's close where that is a button in the title: Marcus7z's square with an ×.
pub fn close_box() -> Option<Div> {
    (hand() == Hand::Blocks).then(|| {
        div().flex().flex_none().items_center().justify_center().size(cpx(16.0)).font_family(mono()).font_weight(FontWeight::BOLD).text_size(cpx(12.0)).line_height(cpx(15.0)).text_color(c("red")).as_key().hover(|s| s.bg(on()).text_color(c("ink"))).child("\u{d7}")
    })
}

/// Marcus7z's own digits, for the large numbers: as high as `css` px, whatever the text around them is.
pub fn digits(css: f32) -> Option<impl Fn(Div) -> Div> {
    (hand() == Hand::Blocks).then_some(move |d: Div| d.font_family(shape::NUMBERS).font_weight(FontWeight::NORMAL).text_size(cpx(css)).line_height(relative(1.15)))
}

/// The light in a corner of LuNiZz's page.
pub fn page_light() -> Option<AnyElement> {
    let color = |hex: u32| Hsla::from(rgb(hex));
    let stops = vec![(0.0, color(0x3d5072)), (0.38, color(0x303c5b)), (0.78, color(0x303c5b).opacity(0.0))];
    (hand() == Hand::Characters).then(|| crate::gradient::radial((1.0, 0.0), crate::gradient::Far::Parts(1.2, 0.85), stops, 0.0).into_any_element())
}

/// The light in the corner of LuNiZz's window of terminals, which is see-through as its ground is.
pub fn window_light() -> Option<AnyElement> {
    let color = |hex: u32, k: f32| Hsla::from(rgb(hex)).opacity(k);
    let stops = vec![(0.0, color(0x3d5072, 0.9)), (0.38, color(0x303c5b, 0.6)), (0.78, color(0x232945, 0.0))];
    (hand() == Hand::Characters).then(|| crate::gradient::radial((1.0, 0.0), crate::gradient::Far::Parts(1.2, 0.85), stops, 0.0).into_any_element())
}

/// The kind of a line in brackets: `[READ]` in Marcus7z, as it is in the others.
pub fn bracketed(kind: &str) -> SharedString {
    if hand() == Hand::Blocks { format!("[{}]", shape::upper(kind)).into() } else { SharedString::from(kind.to_owned()) }
}

/// A tile's ground under the pointer.
pub fn tile_over() -> Hsla {
    match hand() {
        Hand::Blocks => ca("rule", 0.18),
        _ => super::touch(0.07),
    }
}
