//! Links inside a sentence (`.st-ln`): lit and underlined under the pointer and with the keys on them.

use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::c;
use std::ops::Range;
use std::rc::Rc;

/// A plain sentence with links in it: each `{mark}` of `text` that `links` has becomes that link's words, and `open` is told the mark.
pub fn sentence(id: &'static str, text: &str, links: &[(&'static str, String)], open: impl Fn(&'static str, &mut Window, &mut App) + 'static) -> Linked {
    let mut out = String::new();
    let mut spans: Vec<(Range<usize>, &'static str)> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let hit = links.iter().find(|(mark, _)| rest[1..].strip_prefix(mark).is_some_and(|r| r.starts_with('}')));
        let Some((mark, words)) = hit else {
            out.push('{');
            rest = &rest[1..];
            continue;
        };
        let from = out.len();
        out.push_str(words);
        spans.push((from..out.len(), mark));
        rest = &rest[mark.len() + 2..];
    }
    out.push_str(rest);
    linked(id, out, spans.iter().map(|(r, _)| r.clone()).collect(), move |i, window, cx| open(spans[i].1, window, cx))
}

/// A text with some of its ranges as links; `open` gets the place of the one clicked.
pub fn linked(id: impl Into<ElementId>, text: String, ranges: Vec<Range<usize>>, open: impl Fn(usize, &mut Window, &mut App) + 'static) -> Linked {
    Linked { id: id.into(), text: text.into(), ranges, open: Rc::new(open) }
}

#[derive(IntoElement)]
pub struct Linked {
    id: ElementId,
    text: SharedString,
    ranges: Vec<Range<usize>>,
    open: Rc<dyn Fn(usize, &mut Window, &mut App)>,
}

#[derive(Default)]
struct State {
    over: Option<usize>,
    /// Tab's stop at each link.
    keys: Vec<FocusHandle>,
}

impl RenderOnce for Linked {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Linked { id, text, ranges, open } = self;
        let state = window.use_keyed_state((id.clone(), "links"), cx, |_, _| State::default());
        state.update(cx, |s, cx| s.keys.resize_with(ranges.len(), || cx.focus_handle()));
        let (over, keys) = (state.read(cx).over, state.read(cx).keys.clone());
        let by_key = window.last_input_was_keyboard();
        let marks: Vec<_> = ranges
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let lit = over == Some(i) || by_key && keys[i].is_focused(window);
                let underline = lit.then(|| UnderlineStyle { thickness: px(1.0), color: None, wavy: false });
                (r.clone(), HighlightStyle { color: Some(c(if lit { "hi" } else { "accent-soft" })), underline, ..Default::default() })
            })
            .collect();
        let set = move |state: &Entity<State>, now: Option<usize>, cx: &mut App| {
            if state.read(cx).over != now {
                state.update(cx, |s, cx| {
                    s.over = now;
                    cx.notify();
                });
            }
        };
        let stops = keys.into_iter().zip(&ranges).enumerate().map(|(i, (key, range))| {
            let open = open.clone();
            div().id(("link", i)).absolute().size_0().track_focus(&key).tab_index(0).role(Role::Link).aria_label(text[range.clone()].to_owned()).on_click(move |_, window, cx| open(i, window, cx))
        });
        let (stops, leave) = (stops.collect::<Vec<_>>(), state.clone());
        let places = ranges.clone();
        div()
            .id((id.clone(), "box"))
            .relative()
            // The text itself isn't told when the pointer leaves it.
            .on_hover(move |on, _, cx| if !on { set(&leave, None, cx) })
            .child(
                InteractiveText::new(id, StyledText::new(text).with_highlights(marks))
                    .on_hover(move |at, _, _, cx| set(&state, at.and_then(|at| places.iter().position(|r| r.contains(&at))), cx))
                    .on_click(ranges, move |i, window, cx| open(i, window, cx)),
            )
            .children(stops)
    }
}
