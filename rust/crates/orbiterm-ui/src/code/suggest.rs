//! The list of words under the cursor while a word is typed: Monaco's suggest widget, with the words of the text in it.
use super::*;
use super::quick::{chosen_edge, chosen_fg};
use crate::hand::{self, Looks};
use crate::{codicon::ci, pt};

pub const SUGGEST_ROWS: usize = 12;

/// The words of the text, once each, by their letters; without the one the cursor is in (`own`) and without numbers.
pub fn gather(text: &str, near: usize, own: &str) -> Vec<String> {
    const MOST: usize = 10_000;
    // A very long text is looked through around the cursor only.
    let (from, to) = if text.len() > 2_000_000 {
        (text.ceil_char_boundary(near.saturating_sub(500_000)), text.floor_char_boundary((near + 500_000).min(text.len())))
    } else {
        (0, text.len())
    };
    let number = |w: &str| w.starts_with(|c: char| c.is_ascii_digit()) && (w.parse::<f64>().is_ok() || w.strip_prefix("0x").is_some_and(|h| u128::from_str_radix(h, 16).is_ok()));
    let mut seen = std::collections::HashSet::new();
    for word in text[from..to].split(|c: char| !is_word(c)) {
        if !word.is_empty() && word != own && !number(word) && seen.insert(word) && seen.len() == MOST {
            break;
        }
    }
    let mut words: Vec<String> = seen.into_iter().map(str::to_owned).collect();
    words.sort_by_cached_key(|w| (w.to_lowercase(), w.clone()));
    words
}

/// The words that fit what was typed, the best first.
pub fn pick(all: &[String], typed: &str) -> Vec<String> {
    if typed.is_empty() {
        return all.to_vec();
    }
    let forgive = all.len() <= 2000;
    let mut hits: Vec<(i32, &String)> = all.iter().filter_map(|w| Some((fuzzy(typed, w, forgive)?.0, w))).collect();
    hits.sort_by_key(|h| std::cmp::Reverse(h.0));
    hits.into_iter().map(|h| h.1.clone()).collect()
}

/// How many rows the list shows, and the first of them for the one in front.
pub fn suggest_top(top: usize, at: usize) -> usize {
    if at < top { at } else if at >= top + SUGGEST_ROWS { at + 1 - SUGGEST_ROWS } else { top }
}

/// How high the list is with this many words, the editor's lines being `line_h` high.
pub fn suggest_height(words: usize, line_h: f32, scale: f32) -> f32 {
    words.min(SUGGEST_ROWS) as f32 * line_h + 2.0 * scale + 2.0
}

/// What a click on a word of the list does.
pub type Take = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// The list; `at`: the one in front. The letters typed are lit. `text`: the editor's font, its size and the height of its lines.
pub fn suggest_box(words: &[String], at: usize, top: usize, typed: &str, text: (SharedString, f32, f32), take: Take) -> Div {
    let (font, size, line_h) = text;
    let rows = words.iter().enumerate().skip(top).take(SUGGEST_ROWS).map(|(i, w)| {
        let (take, on) = (take.clone(), i == at);
        let places = fuzzy(typed, w, true).map_or(vec![], |f| f.1);
        div()
            .id(("suggest", i))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| take(i, window, cx))
            .flex()
            .items_center()
            .gap(pt(4.0))
            .h(px(line_h))
            .pl(pt(2.0))
            .pr(pt(10.0))
            .whitespace_nowrap()
            .cursor_pointer()
            .map(|d| if on { d.relative().bg(hand::pick(0.2)).text_color(chosen_fg()).children(chosen_edge()) } else { d.hover(|s| s.bg(hand::touch(0.1))) })
            .child(ci("symbol-text", if on { chosen_fg() } else { widget_fg() }))
            .child(div().flex_1().min_w_0().overflow_hidden().child(StyledText::new(w.clone()).with_highlights(lit(w, &places))))
    });
    div()
        .flex()
        .flex_col()
        .w(pt(432.0))
        .pb(pt(2.0))
        .border_1()
        .border_color(hand::rim(0.27))
        .bg(c("code-bg"))
        .as_float()
        .when(!hand::own(), |d| d.shadow(vec![BoxShadow { color: black().opacity(0.36), offset: point(px(0.0), px(2.0)), blur_radius: px(8.0), spread_radius: px(0.0), inset: false }]))
        .font_family(font)
        .text_size(px(size))
        .line_height(px(line_h))
        .text_color(c("code-fg"))
        .occlude()
        .children(rows)
}
