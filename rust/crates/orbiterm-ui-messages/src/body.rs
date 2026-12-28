//! A message's text drawn: words with links and `inline code`, quoted lines, and code boxes with colours.

use crate::text::{self, Block, Piece, Tok};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::{self as ui, c, ca, em, icons, mono};
use regex::Regex;
use std::collections::HashSet;
use std::ops::Range;
use std::sync::LazyLock;

/// Code boxes longer than this many lines show their start, and a button for the rest.
pub const FOLD_LINES: usize = 15;

static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"https?://[^\s<>"')\]]+[^\s<>"')\].,;:!?]"#).expect("a fixed pattern"));

pub fn tok_color(t: Tok) -> Hsla {
    match t {
        Tok::Keyword => c("accent"),
        Tok::Str | Tok::Add => c("green"),
        Tok::Number => c("amber"),
        Tok::Comment => c("dim"),
        Tok::Title => c("cyan"),
        Tok::Type => c("magenta"),
        Tok::Attr => c("accent-soft"),
        Tok::Meta => c("dim"),
        Tok::Del => c("red"),
    }
}

/// The words of a line of pieces, with `inline code` chips and links marked.
fn words(pieces: &[Piece]) -> (String, Vec<(Range<usize>, bool)>, Vec<Range<usize>>) {
    let mut text = String::new();
    let mut code = Vec::new();
    for p in pieces {
        let at = text.len();
        text.push_str(&p.text);
        if p.code {
            code.push((at..text.len(), true));
        }
    }
    let links: Vec<Range<usize>> = URL.find_iter(&text).map(|m| m.range()).filter(|r| !code.iter().any(|(c, _)| c.start < r.end && r.start < c.end)).collect();
    (text, code, links)
}

fn line_text(pieces: &[Piece], id: ElementId) -> AnyElement {
    let (text, code, links) = words(pieces);
    let mut marks: Vec<(Range<usize>, HighlightStyle, bool)> = Vec::new();
    for (r, _) in &code {
        marks.push((r.clone(), HighlightStyle { background_color: Some(black().opacity(0.35)), color: Some(c("txt")), ..Default::default() }, true));
    }
    for r in &links {
        marks.push((r.clone(), HighlightStyle { color: Some(c("accent")), underline: Some(UnderlineStyle { thickness: px(1.0), color: Some(ca("accent", 0.6)), wavy: false }), ..Default::default() }, false));
    }
    marks.sort_by_key(|(r, _, _)| r.start);
    let family: Vec<(Range<usize>, SharedString)> = marks.iter().filter(|(_, _, m)| *m).map(|(r, _, _)| (r.clone(), mono())).collect();
    let styled = StyledText::new(text.clone()).with_highlights(marks.into_iter().map(|(r, h, _)| (r, h))).with_font_family_overrides(family);
    if links.is_empty() {
        return styled.into_any_element();
    }
    let urls: Vec<String> = links.iter().map(|r| text[r.clone()].to_owned()).collect();
    InteractiveText::new(id, styled)
        .on_click(links, move |i, _, cx| {
            if let Some(u) = urls.get(i)
                && orbiterm_cloud::safeopen::web(u)
            {
                cx.open_url(u);
            }
        })
        .into_any_element()
}

/// What `Copy code` copies for a box: the code, without its fence.
pub fn code_of(body: &str) -> Vec<String> {
    text::parse(body).blocks.into_iter().filter_map(|b| if let Block::Code { code, .. } = b { Some(code) } else { None }).collect()
}

pub struct Handlers<'a> {
    /// A code box's key (for folding) and the lines it has.
    pub expanded: &'a HashSet<String>,
    pub key: String,
    pub toggle: std::rc::Rc<dyn Fn(String, &mut Window, &mut App)>,
}

pub fn body(src: &str, jumbo_allowed: bool, h: &Handlers, cx: &mut App) -> Div {
    let _ = cx;
    let parsed = text::parse(src);
    if jumbo_allowed && parsed.blocks.len() == 1 && text::only_emoji(src) {
        return div().text_size(em(2.3)).line_height(em(2.8)).font_family(crate::emoji_font()).child(src.trim().to_owned());
    }
    let mut col = div().flex().flex_col().gap(em(0.3)).min_w_0();
    for (bi, b) in parsed.blocks.iter().enumerate() {
        col = match b {
            Block::Text(p) => col.child(div().child(line_text(p, ElementId::Name(format!("{}-t{bi}", h.key).into())))),
            Block::Quote(p) => col.child(div().pl(em(0.7)).border_l_2().border_color(ca("accent", 0.5)).text_color(c("txt2")).child(line_text(p, ElementId::Name(format!("{}-q{bi}", h.key).into())))),
            Block::Code { lang, code } => col.child(code_box(lang, code, bi, h)),
        };
    }
    col
}

fn code_box(lang: &str, code: &str, bi: usize, h: &Handlers) -> Div {
    let lang_shown = if lang.is_empty() { text::guess_lang(code) } else { lang.to_owned() };
    let name = text::lang_name(&lang_shown);
    let lines: Vec<&str> = code.split('\n').collect();
    let id = format!("{}-c{bi}", h.key);
    let long = lines.len() > FOLD_LINES;
    let open = h.expanded.contains(&id);
    let shown_text: String = if long && !open { lines[..FOLD_LINES].join("\n") } else { code.to_owned() };
    let marks = text::highlight(&shown_text, &lang_shown);
    let styled = StyledText::new(shown_text.clone()).with_highlights(marks.into_iter().map(|(r, t)| (r, HighlightStyle { color: Some(tok_color(t)), font_style: (t == Tok::Comment).then_some(FontStyle::Italic), ..Default::default() })));
    let copy = code.to_owned();
    let copy_id = SharedString::from(format!("{id}-copy"));
    let toggle_id = id.clone();
    let toggle = h.toggle.clone();
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .max_w(em(60.0))
        .rounded(em(0.4))
        .border_1()
        .border_color(ui::hair())
        .bg(black().opacity(0.3))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .h(em(1.9))
                .px(em(0.6))
                .border_b_1()
                .border_color(ui::hair())
                .bg(white().opacity(0.03))
                .child(div().flex_1().text_size(em(0.82)).text_color(c("dim")).child(if name.is_empty() { t("messages.code") } else { name }))
                .child(
                    div()
                        .id(copy_id)
                        .flex()
                        .items_center()
                        .gap(em(0.3))
                        .px(em(0.4))
                        .rounded(em(0.25))
                        .text_size(em(0.82))
                        .text_color(c("txt3"))
                        .cursor_pointer()
                        .hover(|s| s.text_color(c("hi")).bg(ca("accent", 0.15)))
                        .aria_label(t("messages.copyCode"))
                        .child(ui::icon(icons::COPY, 0.9, c("txt3")))
                        .child(t("common.copy"))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                            ui::layer::toast(t("messages.codeCopied"), cx);
                        }),
                ),
        )
        .child(div().px(em(0.7)).py(em(0.5)).font_family(mono()).text_size(em(0.95)).text_color(c("txt")).child(styled))
        .when(long && !open, |d| {
            let label = tp("messages.showAll", &[("lines", &lines.len().to_string())]);
            let toggle = toggle.clone();
            let key = toggle_id.clone();
            d.child(
                div()
                    .id(SharedString::from(format!("{toggle_id}-more")))
                    .px(em(0.7))
                    .h(em(1.9))
                    .flex()
                    .items_center()
                    .text_size(em(0.88))
                    .text_color(c("accent-soft"))
                    .cursor_pointer()
                    .hover(|s| s.text_color(c("hi")))
                    .aria_label(label.clone())
                    .child(label)
                    .on_click(move |_, window, cx| toggle(key.clone(), window, cx)),
            )
        })
}
