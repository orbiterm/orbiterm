//! A message's text drawn: words with `inline code`, quoted lines, and code boxes with colours. Its text can be selected with
//! the mouse. Links stay text, as in the original.

use crate::flow::{FlowLayout, flow};
use crate::marked::Marked;
use crate::text::{self, Block, Piece, Tok};
use crate::{sans, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::fade::{Edge, faded};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::{self as ui, c, ca, mono};
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

/// Code boxes longer than this many lines show their start, and a button for the rest.
const FOLD_LINES: usize = 15;

/// A stretch of a message that is one text on the screen.
#[derive(Clone)]
pub struct Part {
    pub text: SharedString,
    layout: Drawn,
}

/// Where a part was drawn: a plain text, or words with `inline code`.
#[derive(Clone)]
enum Drawn {
    Text(TextLayout),
    Flow(FlowLayout),
}

impl Drawn {
    fn bottom(&self) -> Pixels {
        match self {
            Drawn::Text(l) => l.bounds().bottom(),
            Drawn::Flow(l) => l.bounds().bottom(),
        }
    }

    fn index_at(&self, at: Point<Pixels>) -> usize {
        match self {
            Drawn::Text(l) => l.index_for_position(at).unwrap_or_else(|near| near),
            Drawn::Flow(l) => l.index_for_position(at),
        }
    }
}

/// A place in a message's text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Spot {
    pub part: usize,
    pub at: usize,
}

/// The place nearest to a point of the window. The parts must have been drawn.
pub fn spot(parts: &[Part], at: Point<Pixels>) -> Option<Spot> {
    let part = parts.iter().position(|p| at.y < p.layout.bottom()).unwrap_or(parts.len().checked_sub(1)?);
    let p = &parts[part];
    let at = p.layout.index_at(at).min(p.text.len());
    Some(Spot { part, at })
}

/// The word around a place, or its whole line.
pub fn around(parts: &[Part], s: Spot, line: bool) -> (Spot, Spot) {
    let text = parts.get(s.part).map_or("", |p| p.text.as_ref());
    let range = if line {
        let from = text[..s.at].rfind('\n').map_or(0, |i| i + 1);
        from..text[s.at..].find('\n').map_or(text.len(), |i| s.at + i)
    } else {
        text.split_word_bound_indices().find(|(i, w)| s.at < i + w.len()).map_or(s.at..s.at, |(i, w)| i..i + w.len())
    };
    (Spot { at: range.start, ..s }, Spot { at: range.end, ..s })
}

/// What a selection covers in one part.
fn covered((a, b): (Spot, Spot), part: usize, len: usize) -> Range<usize> {
    if !(a.part..=b.part).contains(&part) {
        return 0..0;
    }
    (if a.part == part { a.at.min(len) } else { 0 })..(if b.part == part { b.at.min(len) } else { len })
}

pub fn selected_text(parts: &[Part], sel: (Spot, Spot)) -> String {
    let each = parts.iter().enumerate().skip(sel.0.part).take(sel.1.part + 1 - sel.0.part);
    each.filter_map(|(i, p)| p.text.get(covered(sel, i, p.text.len()))).collect::<Vec<_>>().join("\n")
}

enum Made {
    Words { text: SharedString, chips: Vec<Range<usize>>, quote: bool },
    Code { name: String, code: String, shown: SharedString, start: usize, lines: usize, marks: Vec<(Range<usize>, Tok)> },
}

/// A message's text, read once: how it is cut and coloured.
pub struct Read {
    src: String,
    pub jumbo: bool,
    blocks: Vec<Made>,
    /// Code that can't be coloured at once, and its language if that is known: it is shown plain until `text::prepare` is through.
    waiting: Vec<(String, Option<String>)>,
}

fn words(pieces: &[Piece], quote: bool) -> Made {
    let mut text = String::new();
    let mut chips = Vec::new();
    for p in pieces {
        let at = text.len();
        text.push_str(&p.text);
        if p.code {
            chips.push(at..text.len());
        }
    }
    Made::Words { text: text.into(), chips, quote }
}

/// Tabs as the spaces they stand for: a text has no stops for them.
fn untabbed(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut col = 0;
    for ch in code.chars() {
        match ch {
            '\t' => {
                let n = 4 - col % 4;
                out.extend(std::iter::repeat_n(' ', n));
                col += n;
            }
            '\n' => {
                out.push(ch);
                col = 0;
            }
            _ => {
                out.push(ch);
                col += 1;
            }
        }
    }
    out
}

impl Read {
    pub fn new(src: &str) -> Read {
        let blocks = text::parse(src).blocks;
        let mut waiting = Vec::new();
        let blocks = blocks
            .into_iter()
            .map(|b| match b {
                Block::Text(p) => words(&p, false),
                Block::Quote(p) => words(&p, true),
                Block::Code { lang, code } => {
                    // A name highlight.js knows is shown as it was written ("Js"); else the language is guessed.
                    let known = text::known_lang(&lang);
                    let named = known.map(|_| text::lang_name(&lang));
                    let lang = known.map(str::to_owned).or_else(|| text::guess_ready(&code));
                    let ready = lang.as_deref().is_some_and(text::is_warm);
                    if !ready {
                        waiting.push((code.clone(), lang.clone()));
                    }
                    let lang = lang.unwrap_or_default();
                    let shown = untabbed(&code);
                    let start = shown.match_indices('\n').nth(FOLD_LINES).map_or(shown.len(), |(i, _)| i);
                    let name = named.unwrap_or_else(|| text::lang_name(&lang));
                    let name = if name.is_empty() { t("messages.code") } else { name };
                    Made::Code { name, lines: shown.split('\n').count(), marks: if ready { text::highlight(&shown, &lang) } else { Vec::new() }, start, shown: shown.into(), code }
                }
            })
            .collect();
        Read { src: src.to_owned(), jumbo: text::only_emoji(src), blocks, waiting }
    }

    /// Still what `src` reads as: its text is the same and no code that was waited for is ready since.
    pub fn is(&self, src: &str) -> bool {
        self.src == src && !self.waiting.iter().any(|(code, lang)| lang.clone().or_else(|| text::guess_ready(code)).is_some_and(|l| text::is_warm(&l)))
    }

    pub fn waiting(&self) -> Vec<(String, Option<String>)> {
        self.waiting.clone()
    }
}

/// What `Copy code` copies: the code of every box, without the fences.
pub fn code_of(body: &str) -> Option<String> {
    let all: Vec<String> = text::parse(body).blocks.into_iter().filter_map(|b| if let Block::Code { code, .. } = b { Some(code) } else { None }).collect();
    (!all.is_empty()).then(|| all.join("\n\n"))
}

fn tok_color(t: Tok) -> Hsla {
    if hand::own() {
        return c(match t {
            Tok::Keyword => "magenta",
            Tok::Str => "green",
            Tok::Number => "amber",
            Tok::Comment | Tok::Meta => "txt3",
            Tok::Title => "sky",
            Tok::Type => "violet",
            Tok::Attr => "cyan",
            Tok::Del => "red",
        });
    }
    match t {
        Tok::Keyword => c("accent"),
        Tok::Str => c("green"),
        Tok::Number => c("amber"),
        Tok::Comment | Tok::Meta => c("dim"),
        Tok::Title => c("cyan"),
        Tok::Type => c("magenta"),
        Tok::Attr => c("accent-soft"),
        Tok::Del => c("red"),
    }
}

/// A click on a code box: the rest of it, or its code to the clipboard. The box by its key.
pub enum Press {
    Open(String),
    Copy(String, String),
}

pub struct Shown<'a> {
    pub key: &'a str,
    /// With the colours behind it and of its letters.
    pub selected: Option<((Spot, Spot), (Hsla, Option<Hsla>))>,
    /// The code boxes shown whole, and the one just copied.
    pub open: &'a HashSet<String>,
    pub copied: Option<&'a str>,
    pub press: Rc<dyn Fn(Press, &mut Window, &mut App)>,
}

impl Shown<'_> {
    fn marked(&self, part: usize, len: usize) -> Option<Marked> {
        let (sel, (back, letters)) = self.selected?;
        let m = Marked { range: covered(sel, part, len), on: (sel.0.part..sel.1.part).contains(&part), back, letters };
        (!m.range.is_empty() || m.on).then_some(m)
    }
}

pub fn draw(read: &Read, jumbo: bool, s: &Shown) -> (Div, Vec<Part>) {
    let mut parts: Vec<Part> = Vec::new();
    let mut col = div().flex().flex_col().min_w_0().font_family(sans());
    col = if jumbo { col.text_size(u(28.0)).line_height(u(32.0)) } else { col.text_size(u(hand::either(14.0, 12.0))).line_height(u(18.0)) };
    for (i, made) in read.blocks.iter().enumerate() {
        // The text itself, over what is selected of it.
        let mut part = |text: SharedString, marks: Vec<(Range<usize>, HighlightStyle)>| {
            let marked = s.marked(parts.len(), text.len());
            let over = marked.as_ref().filter(|m| !m.range.is_empty()).and_then(|m| Some((m.range.clone(), HighlightStyle { color: Some(m.letters?), ..Default::default() })));
            let marks: Vec<_> = combine_highlights(marks, over).collect();
            let styled = StyledText::new(text.clone()).with_highlights(marks);
            let layout = styled.layout().clone();
            parts.push(Part { text: text.clone(), layout: Drawn::Text(layout.clone()) });
            div().relative().children(marked.map(|m| m.under(text, layout))).child(styled)
        };
        col = match made {
            Made::Words { text, chips, quote } => {
                let line = div().min_w_0();
                let line = if chips.is_empty() {
                    line.child(part(text.clone(), Vec::new()))
                } else {
                    let words = flow(text.clone(), chips.clone(), s.marked(parts.len(), text.len()));
                    parts.push(Part { text: text.clone(), layout: Drawn::Flow(words.layout().clone()) });
                    line.child(words)
                };
                col.child(if *quote && hand::own() { line.relative().px(u(8.0)).children(hand::beside(orbiterm_ui::line())).text_color(c("txt3")) } else if *quote { line.my(u(2.0)).py(u(1.0)).px(u(8.0)).border_l_2().border_color(c("dim2")).text_color(c("dim")) } else { line })
            }
            Made::Code { name, code, shown, start, lines, marks } => {
                let id = format!("{}-c{i}", s.key);
                let folded = *lines > FOLD_LINES && !s.open.contains(&id);
                let text: SharedString = if folded { shown[..*start].to_owned().into() } else { shown.clone() };
                let end = text.len();
                let colours = marks.iter().take_while(|(r, _)| r.end <= end).map(|(r, t)| (r.clone(), HighlightStyle { color: Some(tok_color(*t)), font_style: (*t == Tok::Comment && !hand::own()).then_some(FontStyle::Italic), ..Default::default() })).collect();
                col.child(code_box(id, name, code, part(text, colours), folded.then_some(*lines), s))
            }
        };
    }
    (col, parts)
}

fn code_box(id: String, name: &str, code: &str, styled: Div, folded: Option<usize>, s: &Shown) -> Div {
    let copied = s.copied == Some(&id);
    let (press, open) = (s.press.clone(), s.press.clone());
    let (code, key, open_key) = (code.to_owned(), id.clone(), id.clone());
    let own = hand::own();
    let inside = div().id(SharedString::from(format!("{id}-pre"))).when(folded.is_some(), |d| d.max_h(u(270.0))).overflow_x_scroll().scroll_bar(orbiterm_ui::scroll::thin());
    let mut inside = if own { inside.px(u(12.0)).pt(u(4.0)).pb(u(10.0)).line_height(u(18.0)) } else { inside.px(u(10.0)).py(u(7.0)) }.child(div().flex_none().whitespace_nowrap().child(styled));
    // The wheel goes on scrolling the conversation over it.
    inside.style().restrict_scroll_to_axis = Some(true);
    let copy = div()
        .id(SharedString::from(format!("{id}-copy")))
        .flex()
        .items_center()
        .h(u(24.0))
        .px(u(9.0))
        .rounded(u(3.0))
        .border_1()
        .map(|d| d.cursor(ui::shape::pointer()))
        .map(|d| match copied {
            true if own => d.text_color(c("green")).as_key(),
            false if own => d.text_color(c("txt2")).as_key().hover(|s| s.as_key_over()),
            true => d.bg(ca("accent", 0.1)).border_color(c("green")).text_color(c("green")),
            false => d.bg(ca("accent", 0.1)).border_color(ca("accent", 0.35)).text_color(c("txt")).hover(|s| s.border_color(c("accent")).text_color(c("hi"))),
        })
        .aria_label(t("messages.copyCode"))
        .tooltip(ui::tip(t("messages.copyCode")))
        // A button's letters are not spaced: `letter-spacing` starts anew in it.
        .child(if copied { format!("{} ✓", t("common.copied")) } else { t("common.copy") })
        .on_click(move |_, window, cx| press(Press::Copy(key.clone(), code.clone()), window, cx));
    let more = folded.map(|lines| {
        let label = tp("messages.showAll", &[("lines", &lines.to_string())]);
        div()
            .id(SharedString::from(format!("{id}-more")))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .h(u(26.0))
            .map(|d| {
                if own {
                    return d.text_size(u(12.0)).text_color(c("sky")).children(hand::parting()).hover(|s| s.bg(hand::touch(0.0)).text_color(hand::on()));
                }
                d.border_t_1().border_color(ca("accent", 0.16)).bg(ca("accent", 0.08)).text_size(u(11.0)).text_color(c("accent"))
            })
            .cursor(ui::shape::pointer())
            .aria_label(label.clone())
            .child(label)
            .on_click(move |_, window, cx| open(Press::Open(open_key.clone()), window, cx))
    });
    if own {
        let framed = div().relative().max_w_full().my(u(4.0)).font_family(mono()).text_size(u(12.0)).children(code_frame());
        return framed.child(code_head(name, copy)).child(div().relative().text_color(c("txt")).child(inside)).children(more);
    }
    div()
        .relative()
        .max_w_full()
        .my(u(4.0))
        .overflow_hidden()
        .rounded(u(4.0))
        .border_1()
        .border_color(orbiterm_ui::hand::rim(0.24))
        .bg(ca("deep", 0.7))
        .font_family(mono())
        .text_size(u(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(u(8.0))
                .py(u(3.0))
                .pl(u(9.0))
                .pr(u(4.0))
                .border_b_1()
                .border_color(orbiterm_ui::hand::rim(0.16))
                .text_size(u(11.0))
                .line_height(relative(1.4))
                .text_color(c("dim"))
                .child(orbiterm_ui::shape::spaced(name, 0.04))
                .child(copy),
        )
        .child({
            let text = div().relative().text_color(c("hi")).child(inside);
            if folded.is_some() { faded(text).edge(Edge::Bottom, |long| long * 0.3).into_any_element() } else { text.into_any_element() }
        })
        .children(more)
}

/// The two themes' frame round code: LuNiZz's begins under its name, which stands in the frame's top line.
fn code_frame() -> Option<Div> {
    let frame = div().absolute().left_0().right_0().bottom_0().border_color(orbiterm_ui::hair());
    hand::own().then(|| if hand::characters() { frame.top(u(12.0)).border_l_1().border_r_1().border_b_1() } else { frame.top_0().border_1() })
}

/// ─ TypeScript ───── [ Copy ] ─
fn code_head(name: &str, copy: Stateful<Div>) -> Div {
    let row = div().flex().items_center().gap(u(6.0)).h(u(24.0)).line_height(relative(1.0)).text_color(c("amber")).child(div().font_weight(FontWeight::BOLD).child(name.to_owned()));
    if !hand::characters() {
        return row.pl(u(10.0)).pr(u(4.0)).child(div().flex_1()).child(copy);
    }
    let line = || div().flex_none().h(px(1.0)).bg(orbiterm_ui::hair());
    div().flex().items_center().gap(u(6.0)).child(line().w(u(8.0))).child(row.flex_1().min_w_0().child(line().flex_1()).child(copy)).child(line().w(u(7.0)))
}
