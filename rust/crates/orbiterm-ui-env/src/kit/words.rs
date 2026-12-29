//! Words: status pills, chips, paths, names and text with marked parts.
use super::*;

/// A share's state in words and an icon, never by its colour alone. `help` is the whole error, when it has one.
pub fn status(id: impl Into<ElementId>, kind: PillKind, text: String, help: Option<String>, cx: &App) -> Stateful<Div> {
    let id = id.into();
    let (color, svg) = match kind {
        PillKind::Ok => (c("accent-soft"), icons::CHECK),
        PillKind::Warn => (c("amber"), icons::WARN),
        PillKind::Off => (c("txt3"), icons::UNLINKED),
        PillKind::Bad => (c("red-soft"), icons::OFFLINE),
        PillKind::Syncing => (c("accent-soft"), icons::SYNC),
    };
    let lead = if kind == PillKind::Syncing { spinner(ElementId::NamedChild(std::sync::Arc::new(id.clone()), "spin".into()), 0.6875, color, cx) } else { ic(svg, 0.75, color).into_any_element() };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.3125))
        .text_size(r(0.6875))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .whitespace_nowrap()
        .child(lead)
        .child(text)
        .when_some(help, |d, h| d.tooltip(tip(h)))
}

/// A file or a name in a box, with an icon before it.
pub fn chip(text: String, svg: Option<&'static str>, dashed: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.3125))
        .h(r(1.625))
        .px(r(0.5))
        .rounded(r(0.4375))
        .border_1()
        .when(dashed, |d| d.border_dashed())
        .border_color(c("faint"))
        .bg(ca("deep", 0.3))
        .font_family(mono())
        .text_size(r(0.75))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("txt2"))
        .children(svg.map(|s| ic(s, 0.75, c("txt3"))))
        .child(crate::track::tight(text, -0.01))
}

/// A file's path: its folder dim, its name strong.
pub fn path(p: &str, size: f32) -> Div {
    let cut = p.rfind('/').map_or(0, |i| i + 1);
    div()
        .flex()
        .min_w_0()
        .font_family(mono())
        .text_size(r(size))
        .child(crate::track::tight(p[..cut].to_owned(), -0.01).text_color(c("txt3")).font_weight(FontWeight::MEDIUM))
        .child(crate::track::tight(p[cut..].to_owned(), -0.01).flex_none().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD))
}

/// A variable's name inside a sentence.
pub fn var(name: &str) -> Div {
    div()
        .flex_none()
        .px(r(0.375))
        .rounded(r(0.3125))
        .bg(ca("accent", 0.12))
        .font_family(mono())
        .text_size(r(0.75))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("accent-pale"))
        .child(crate::track::tight(name.to_owned(), -0.01))
}

/// What stands out in a line of the catalog.
pub struct Span {
    pub(super) text: String,
    pub(super) color: Hsla,
    pub(super) weight: FontWeight,
    pub(super) mono: bool,
    pub(super) ground: Option<Hsla>,
}

pub fn strong(text: &str, color: Hsla) -> Span {
    Span { text: text.to_owned(), color, weight: FontWeight::SEMIBOLD, mono: false, ground: None }
}

/// The same in the code font: a file's path.
pub fn code(text: &str, color: Hsla) -> Span {
    Span { mono: true, ..strong(text, color) }
}

/// A file's path in a history line: the code font, medium weight.
pub fn code_medium(text: &str, color: Hsla) -> Span {
    Span { weight: FontWeight::MEDIUM, ..code(text, color) }
}

/// A variable's name in a history line: the tag's ground is a little stronger than the invite's.
pub fn name_tag_history(name: &str) -> Span {
    Span { ground: Some(ca("accent", 0.14)), ..name_tag(name, false) }
}

/// A variable's name with thin spaces that don't break, so that its ground stays in one piece; `danger`: one that makes programs run
/// code.
pub fn name_tag(name: &str, danger: bool) -> Span {
    let (color, ground) = if danger { (c("red-soft"), ca("red", 0.14)) } else { (c("accent-pale"), ca("accent", 0.12)) };
    Span { ground: Some(ground), ..code(&format!("\u{202f}{name}\u{202f}"), color) }
}

/// Given to the catalog in place of a word that `rich` sets by itself.
pub const MARK: [&str; 4] = ["\u{1}", "\u{2}", "\u{3}", "\u{4}"];

/// Text that wraps as one, with parts of it set apart.
#[derive(IntoElement)]
pub struct Rich(pub(super) Vec<(String, Option<Span>)>);

/// `raw` with the n-th of `spans` where the n-th `MARK` stands (the last one given for a mark that comes again).
pub fn rich(raw: &str, spans: Vec<Span>) -> Rich {
    let mut spans: Vec<Option<Span>> = spans.into_iter().map(Some).collect();
    let mut out: Vec<(String, Option<Span>)> = vec![(String::new(), None)];
    for ch in raw.chars() {
        match (ch as usize).checked_sub(1).and_then(|i| spans.get_mut(i)).and_then(Option::take) {
            Some(span) => out.extend([(span.text.clone(), Some(span)), (String::new(), None)]),
            None if ch < '\u{5}' => {}
            None => out.last_mut().expect("never empty").0.push(ch),
        }
    }
    out.retain(|p| !p.0.is_empty());
    Rich(out)
}

/// `words` with the first `part` in them strong: "**2** files".
pub fn stress(words: &str, part: &str) -> Rich {
    match words.find(part).filter(|_| !part.is_empty()) {
        Some(at) => rich(&format!("{}{}{}", &words[..at], MARK[0], &words[at + part.len()..]), vec![strong(part, c("hi"))]),
        None => rich(words, Vec::new()),
    }
}

impl RenderOnce for Rich {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let base = window.text_style();
        let mut runs = Vec::new();
        let mut text = String::new();
        for (part, span) in self.0 {
            let mut run = base.to_run(part.len());
            if let Some(s) = span {
                run.color = s.color;
                run.font.weight = s.weight;
                run.background_color = s.ground;
                if s.mono {
                    run.font.family = mono();
                }
            }
            runs.push(run);
            text.push_str(&part);
        }
        StyledText::new(text).with_runs(runs)
    }
}

/// The faint dot between two facts.
pub fn dot() -> Div {
    div().flex_none().size(px(3.0)).rounded_full().bg(c("faint"))
}

/// A quiet line under a part.
pub fn note(svg: &'static str, text: String) -> Div {
    div()
        .flex()
        .gap(r(0.5))
        .text_size(r(0.75))
        .text_color(c("txt3"))
        .child(div().pt(r(0.1)).child(ic(svg, 0.8, c("txt3"))))
        .child(div().flex_1().min_w_0().child(text))
}

/// Something that went wrong, said where it did.
pub fn trouble(text: String) -> Div {
    div().flex().gap(r(0.375)).text_size(r(0.75)).text_color(c("red-soft")).child(div().pt(r(0.1)).child(ic(icons::WARN, 0.8, c("red-soft")))).child(div().flex_1().min_w_0().child(text))
}
