//! Words: status pills, chips, paths, names and text with marked parts.
use super::*;

/// A share's state in words and an icon, never by its colour alone. `help` is the whole error, when it has one.
pub fn status(id: impl Into<ElementId>, kind: PillKind, text: String, help: Option<String>) -> Stateful<Div> {
    let id = id.into();
    if hand::own() {
        let (color, tag, svg) = match kind {
            PillKind::Ok => (c("accent"), true, Some(icons::CHECK)),
            PillKind::Warn => (c("amber"), true, Some(icons::WARN)),
            PillKind::Off => (c("txt3"), false, Some(icons::UNLINKED)),
            PillKind::Bad => (c("red"), true, Some(icons::OFFLINE)),
            PillKind::Syncing => (c("accent"), false, None),
        };
        let word = worded(svg, text, color, tag).when(svg.is_none(), |d| d.child(spinner(0.6875, color)));
        return div().id(id).flex().flex_none().child(word).when_some(help, |d, h| d.tooltip(tip(h)));
    }
    let (color, svg) = match kind {
        PillKind::Ok => (c("accent-soft"), icons::CHECK),
        PillKind::Warn => (c("amber"), icons::WARN),
        PillKind::Off => (c("txt3"), icons::UNLINKED),
        PillKind::Bad => (c("red-soft"), icons::OFFLINE),
        PillKind::Syncing => (c("accent-soft"), icons::SYNC),
    };
    let lead = match kind {
        PillKind::Syncing if cfg!(windows) => ic(svg, 0.75, color).with_timed_transformation(turn(1100)).into_any_element(),
        PillKind::Syncing => spinner(0.6875, color).into_any_element(),
        PillKind::Off => unlinked(0.6875, 0.75, color).into_any_element(),
        PillKind::Ok => ic(svg, os(0.625, 0.75), color).into_any_element(),
        _ => ic(svg, os(0.6875, 0.75), color).into_any_element(),
    };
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

/// A role or a state in the two themes: a word and its sign in `color`; `tag`: one that Marcus7z fills with it.
pub(super) fn worded(svg: Option<&'static str>, text: String, color: Hsla, tag: bool) -> Div {
    let filled = tag && hand::blocks();
    let ink = if filled { c("ink") } else { color };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.3125))
        .text_size(r(0.6875))
        .text_color(ink)
        .whitespace_nowrap()
        .when(filled, |d| d.h(r(1.125)).px(r(0.3125)).bg(color).font_weight(FontWeight::BOLD))
        .children(svg.map(|s| ic(s, 0.75, ink)))
        .child(text)
}

/// A file or a name in a box, with an icon before it.
pub fn chip(text: String, svg: Option<&'static str>, dashed: bool) -> Div {
    if hand::own() {
        // A file is written in the colour of paths, a name in that of variables.
        let color = c(if matches!(svg, Some(icons::DOC | icons::DOC_MAC)) { "sky" } else { "violet" });
        return div().flex().flex_none().items_center().gap(r(0.3125)).h(r(1.5)).text_size(r(0.75)).text_color(color).children(svg.map(|s| ic(s, 0.75, c("txt3")))).child(crate::track::tight(text, 0.0));
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.3125))
        .h(r(1.625))
        .px(inside(0.5))
        .rounded(r(0.4375))
        .border_1()
        .map(|d| if dashed { d.relative().border_color(transparent_black()).child(dashes(1.0, Some(0.4375), c("faint"), [3.0, 2.5])) } else { d.border_color(os(hair2(), c("faint"))) })
        .bg(ca("deep", 0.3))
        .font_family(mono())
        .text_size(r(0.75))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("txt2"))
        .children(svg.map(|s| if s == icons::DOC_MAC { ic(s, 0.625, c("txt3")).w(r(0.525)).h(r(0.653)) } else { ic(s, os(0.625, 0.75), c("txt3")) }))
        .child(crate::track::tight(text, -0.01))
}

/// A file's path, its folder in one colour and its name in another; too long, it loses its middle.
pub fn path(p: &str, dir: Hsla, name: Hsla) -> Div {
    let (folder, file) = p.split_at(p.rfind('/').map_or(0, |i| i + 1));
    let parts = vec![(folder.to_owned(), dir, FontWeight::MEDIUM), (file.to_owned(), name, FontWeight::SEMIBOLD)];
    crate::track::tight_parts(parts, hand::either(-0.01, 0.0)).font_family(mono()).text_size(r(0.8125))
}

/// A folder of this computer in one line: the Mac cuts its middle, Windows its end.
pub fn folder(path: String) -> Div {
    let line = orbiterm_ui::one_line(path).font_family(mono());
    if cfg!(target_os = "macos") { line.text_ellipsis_middle() } else { line }
}

/// A variable's name inside a sentence.
pub fn var(name: &str) -> Div {
    if hand::own() {
        return div().flex_none().text_size(r(0.75)).font_weight(FontWeight::BOLD).text_color(c("violet")).child(crate::track::tight(name.to_owned(), 0.0));
    }
    div()
        .flex_none()
        .px(r(0.375))
        .py(r(0.0625))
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
    /// Smaller than the words around it, in rem.
    pub(super) size: Option<f32>,
}

pub fn strong(text: &str, color: Hsla) -> Span {
    Span { text: text.to_owned(), color, weight: FontWeight::SEMIBOLD, mono: false, ground: None, size: None }
}

/// The same in the code font: a file's path.
pub fn code(text: &str, color: Hsla) -> Span {
    Span { mono: true, ..strong(text, color) }
}

/// A file's path in a history line: the code font, medium weight.
pub fn code_medium(text: &str, color: Hsla) -> Span {
    Span { weight: FontWeight::MEDIUM, size: Some(0.75), ..code(text, color) }
}

/// A variable's name in a history line: on the Mac the tag's ground is a little stronger than the invite's.
pub fn name_tag_history(name: &str) -> Span {
    if hand::own() {
        return Span { size: Some(0.75), ..code(name, c("violet")) };
    }
    Span { ground: Some(ca("accent", if cfg!(windows) { 0.12 } else { 0.14 })), size: Some(0.75), ..code(name, c("accent-pale")) }
}

/// A variable's name with thin spaces that don't break, so that its ground stays in one piece; `danger`: one that makes programs run
/// code.
pub fn name_tag(name: &str, danger: bool) -> Span {
    if hand::own() {
        return code(name, c(if danger { "red" } else { "violet" }));
    }
    let (color, ground) = if danger { (c("red-soft"), ca("red", 0.14)) } else { (c("accent-pale"), ca("accent", 0.12)) };
    Span { ground: Some(ground), ..code(&format!("\u{202f}{name}\u{202f}"), color) }
}

/// Given to the catalog in place of a word that `rich` sets by itself.
pub const MARK: [&str; 4] = ["\u{1}", "\u{2}", "\u{3}", "\u{4}"];

/// Text that wraps as one, with parts of it set apart.
#[derive(IntoElement)]
pub struct Rich(pub(super) Vec<(String, Option<Span>)>);

impl Rich {
    /// How wide it is in one line of the system font at `size`.
    pub fn width(&self, size: Pixels, window: &Window) -> Pixels {
        self.0.iter().fold(px(0.0), |sum, (text, span)| {
            let font = Font { weight: span.as_ref().map_or(FontWeight::NORMAL, |s| s.weight), ..font(super::sans()) };
            let run = TextRun { len: text.len(), font, color: black(), background_color: None, underline: None, strikethrough: None };
            sum + window.text_system().shape_line(text.clone().into(), size, &[run], None).width
        })
    }
}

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
        Some(at) => rich(&format!("{}{}{}", &words[..at], MARK[0], &words[at + part.len()..]), vec![strong(part, name_ink())]),
        None => rich(words, Vec::new()),
    }
}

/// One run of text has one size: with a smaller part in it, every word is a box of its own and they wrap like words.
fn words(parts: Vec<(String, Option<Span>)>) -> Div {
    let mut line = div().flex().flex_wrap().items_center();
    for (text, span) in parts {
        let Some(s) = span else {
            line = line.children(text.split_inclusive(' ').map(|w| div().child(w.to_owned())));
            continue;
        };
        let look = |d: Div| d.max_w_full().text_color(s.color).font_weight(s.weight).when(s.mono, |d| d.font_family(mono()));
        line = match (s.size, s.ground) {
            (None, _) => line.children(text.split_inclusive(' ').map(|w| look(div()).child(w.to_owned()))),
            // Its letters stand on the others' line; the tag's sides on the Mac are thin spaces of the code font.
            (Some(size), None) => line.child(look(div()).relative().top(px(0.5)).text_size(r(size)).child(text)),
            (Some(size), Some(ground)) => line.child(look(div()).px(r(os(0.48, 0.375))).when(cfg!(windows), |d| d.rounded(r(0.3125))).text_size(r(size)).bg(ground).child(text)),
        };
    }
    line
}

impl RenderOnce for Rich {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        if self.0.iter().any(|(_, s)| s.as_ref().is_some_and(|s| s.size.is_some())) {
            return words(self.0).into_any_element();
        }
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
        StyledText::new(text).with_runs(runs).into_any_element()
    }
}

/// The faint dot between two facts.
pub fn dot() -> Div {
    div().flex_none().size(px(3.0)).rounded_full().bg(hand::either(c("faint"), hand::tree()))
}

/// A sentence as the Mac breaks it: a short last word doesn't stand alone in the last line.
pub fn sentence(text: String) -> String {
    match text.rsplit_once(' ') {
        Some((before, last)) if cfg!(target_os = "macos") && last.chars().count() <= 6 => format!("{before}\u{a0}{last}"),
        _ => text,
    }
}

/// A quiet line under a part.
pub fn note(svg: &'static str, text: String) -> Div {
    div()
        .flex()
        .gap(r(0.5))
        .text_color(c("txt3"))
        .child(div().pt(r(os(0.02, 0.1))).child(ic(svg, os(0.75, 0.8), c("txt3"))))
        .child(spread(div(), 0.75, 15.0, 0.3, 1.45).flex_1().min_w_0().child(sentence(text)))
}

/// Something that went wrong, said where it did.
pub fn trouble(text: String) -> Div {
    let words = div().id(ElementId::Name(format!("trouble {text}").into())).role(gpui::Role::Alert).aria_label(text.clone()).flex_1().min_w_0().child(text);
    let color = c(hand::either("red-soft", "red"));
    div().flex().gap(r(0.375)).text_size(r(0.75)).text_color(color).child(div().pt(r(0.1)).child(ic(icons::WARN, os(0.75, 0.8), color))).child(words)
}
