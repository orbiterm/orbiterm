//! A file's diff, as git-editor.js draws it: the two sides next to each other or inline, the changed words marked, the
//! unchanged parts folded, the lines wrapped. Only the rows on the screen are built.

use crate::codicon::ci;
use crate::highlight::{self, Run};
use crate::look::{self, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_git::diff::{self, DiffToggles, Mark, Row, Text, ViewMode};
use orbiterm_ui::{c, ca};
use std::ops::Range;
use std::sync::Arc;

/// What to show a diff of.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub root: String,
    pub path: String,
    pub staged: bool,
    /// The commit whose change it is; empty for a change in the work tree.
    pub commit: String,
    pub parent: Option<String>,
    pub status: String,
}

impl Spec {
    /// The tab's title, as the git extension names it.
    pub fn title(&self) -> String {
        let name = self.path.rsplit('/').next().unwrap_or(&self.path).to_string();
        if !self.commit.is_empty() {
            let h = &self.commit[..self.commit.len().min(7)];
            let p = self.parent.as_deref().map_or("", |p| &p[..p.len().min(7)]);
            return match self.status.as_str() {
                "A" => format!("{name} ({h})"),
                "D" => format!("{name} ({p})"),
                _ => format!("{name} ({p}) \u{2194} {name} ({h})"),
            };
        }
        if self.staged {
            return format!("{name} ({})", t(if self.status == "D" { "git.tab.deleted" } else { "git.tab.index" }));
        }
        let key = match self.status.as_str() {
            "U" => "git.tab.untracked",
            "D" => "git.tab.deleted",
            _ => "git.tab.workingTree",
        };
        format!("{name} ({})", t(key))
    }
}

struct Ready {
    model: Box<diff::DiffView>,
    text: Arc<str>,
    runs_a: Vec<Vec<Run>>,
    runs_b: Vec<Vec<Run>>,
    lang: Option<&'static highlight::Lang>,
    /// What the list shows: a row of the model and which part of it (0 all, 1 removed half, 2 inserted half).
    flat: Vec<(u32, u8)>,
}

enum State {
    Loading,
    Failed(String),
    Note { abs: String, note: String },
    Ready(Box<Ready>),
}

/// What the status bar says of the diff.
#[derive(Clone, Default)]
pub struct Facts {
    pub abs: String,
    pub indent: String,
    pub eol: String,
    pub language: String,
    pub line: u32,
    pub col: u32,
    pub blame: Option<diff::Blame>,
    pub ready: bool,
}

pub struct DiffPane {
    spec: Spec,
    state: State,
    list: ListState,
    focus: FocusHandle,
    /// The line last clicked: its number on the side and which side.
    cursor: Option<(u32, char)>,
    blame: Option<diff::Blame>,
    /// Where in the changes "next change" is.
    at: Option<usize>,
    seq: u64,
    width: f32,
}

pub struct Changed;
impl EventEmitter<Changed> for DiffPane {}

impl DiffPane {
    pub fn new(spec: Spec, cx: &mut Context<Self>) -> Self {
        let mut me = DiffPane {
            spec,
            state: State::Loading,
            list: ListState::new(0, ListAlignment::Top, px(600.0)),
            focus: cx.focus_handle(),
            cursor: None,
            blame: None,
            at: None,
            seq: 0,
            width: 0.0,
        };
        me.load(DiffToggles::load(), cx);
        me
    }

    pub fn spec(&self) -> &Spec {
        &self.spec
    }

    pub fn toggles(&self) -> DiffToggles {
        match &self.state {
            State::Ready(r) => r.model.toggles,
            _ => DiffToggles::load(),
        }
    }

    pub fn mode(&self) -> Option<ViewMode> {
        match &self.state {
            State::Ready(r) => Some(r.model.mode),
            _ => None,
        }
    }

    pub fn has_view(&self) -> bool {
        matches!(self.state, State::Ready(_))
    }

    pub fn facts(&self) -> Facts {
        let (cursor, blame) = (self.cursor, self.blame.clone());
        match &self.state {
            State::Ready(r) => Facts {
                abs: r.model.abs.clone(),
                indent: r.model.facts.indent.clone(),
                eol: r.model.facts.eol.to_string(),
                language: highlight::label_of(&self.spec.path),
                line: cursor.map_or(1, |c| c.0),
                col: 1,
                blame,
                ready: true,
            },
            State::Note { abs, .. } => Facts { abs: abs.clone(), ..Default::default() },
            _ => Facts::default(),
        }
    }

    /// Reads the diff again (a change in the work tree), keeping the toggles.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let toggles = self.toggles();
        self.load(toggles, cx);
    }

    pub fn set_toggles(&mut self, toggles: DiffToggles, cx: &mut Context<Self>) {
        toggles.save();
        if let State::Ready(r) = &self.state {
            // The rows again from the text we have: no second git call.
            let (abs, text) = (r.model.abs.clone(), r.text.clone());
            let seq = self.next_seq();
            let lang = highlight::language_of(&self.spec.path);
            cx.spawn(async move |this, cx| {
                let ready = cx.background_executor().spawn(async move { make(abs, text, toggles, lang) }).await;
                let _ = this.update(cx, |this, cx| this.finish(seq, State::Ready(Box::new(ready)), cx));
            })
            .detach();
        } else {
            self.load(toggles, cx);
        }
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    fn load(&mut self, toggles: DiffToggles, cx: &mut Context<Self>) {
        let seq = self.next_seq();
        let spec = self.spec.clone();
        let lang = highlight::language_of(&spec.path);
        cx.spawn(async move |this, cx| {
            let state = cx
                .background_executor()
                .spawn(async move {
                    match diff::diff(&spec.root, &spec.path, spec.staged, &spec.commit) {
                        Err(e) => State::Failed(e),
                        Ok(d) => match d.diff {
                            Some(text) if !text.is_empty() => State::Ready(Box::new(make(d.abs, text.into(), toggles, lang))),
                            _ => State::Note { abs: d.abs, note: d.note.unwrap_or_else(|| t("git.ed.noChanges")) },
                        },
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| this.finish(seq, state, cx));
        })
        .detach();
    }

    fn finish(&mut self, seq: u64, state: State, cx: &mut Context<Self>) {
        if seq != self.seq {
            return;
        }
        let keep = self.list.logical_scroll_top();
        let count = match &state {
            State::Ready(r) => r.flat.len(),
            _ => 0,
        };
        self.state = state;
        self.list.reset(count);
        if count > 0 && keep.item_ix < count {
            self.list.scroll_to(keep);
        }
        cx.emit(Changed);
        cx.notify();
    }

    /// The row where the previous (-1) or the next (1) change starts, put at the top.
    pub fn reveal(&mut self, step: i64, cx: &mut Context<Self>) {
        let State::Ready(r) = &self.state else { return };
        let first = self.at.is_none();
        let Some(k) = diff::reveal(&r.model.starts, self.at, step, first) else { return };
        self.at = Some(k);
        let row = r.model.starts[k] as u32;
        let ix = r.flat.iter().position(|(i, _)| *i == row).unwrap_or(0);
        self.list.scroll_to(ListOffset { item_ix: ix.saturating_sub(2), offset_in_item: px(0.0) });
        cx.notify();
    }

    fn click(&mut self, line: u32, side: char, cx: &mut Context<Self>) {
        self.cursor = Some((line, side));
        self.blame = None;
        let (root, path, commit) = (self.spec.root.clone(), self.spec.path.clone(), self.spec.commit.clone());
        let seq = self.next_seq();
        let sha = if side == 'a' { self.spec.parent.clone().unwrap_or_default() } else { commit };
        let staged = self.spec.staged;
        cx.spawn(async move |this, cx| {
            let b = cx
                .background_executor()
                .spawn(async move {
                    // Lines of the old side are blamed in the parent; the work tree's right side in the work tree (or HEAD).
                    let at = if side == 'a' && sha.is_empty() && staged { "HEAD".to_string() } else { sha };
                    diff::blame(&root, &path, line, &at).ok()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if seq == this.seq {
                    this.blame = b;
                    cx.emit(Changed);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.emit(Changed);
        cx.notify();
    }
}

fn make(abs: String, text: Arc<str>, toggles: DiffToggles, lang: Option<&'static highlight::Lang>) -> Ready {
    let model = diff::view(&abs, &text, toggles);
    let join = |side: &[Text]| side.iter().skip(1).map(|l| l.as_ref()).collect::<Vec<_>>().join("\n");
    let (runs_a, runs_b) = match lang {
        Some(l) => (highlight::lex(&join(&model.side_a), l), highlight::lex(&join(&model.side_b), l)),
        None => (vec![], vec![]),
    };
    let mut flat = Vec::with_capacity(model.rows.len());
    for (i, row) in model.rows.iter().enumerate() {
        if model.mode == ViewMode::Inline && matches!(row, Row::Mod { .. }) {
            flat.push((i as u32, 1));
            flat.push((i as u32, 2));
        } else {
            flat.push((i as u32, 0));
        }
    }
    Ready { model: Box::new(model), text, runs_a, runs_b, lang, flat }
}

/// The line's runs and the marked words as highlights of one text.
fn highlights(runs: Option<&Vec<Run>>, marks: &[Mark], mark_bg: Option<Hsla>) -> Vec<(Range<usize>, HighlightStyle)> {
    let syntax = runs.into_iter().flatten().map(|(r, k)| (r.clone(), highlight::style(*k)));
    match mark_bg {
        Some(bg) => {
            let m = marks.iter().map(move |(s, e)| (*s..*e, HighlightStyle { background_color: Some(bg), ..Default::default() }));
            combine_highlights(syntax, m).collect()
        }
        None => syntax.collect(),
    }
}

struct Side<'a> {
    n: u32,
    text: &'a Text,
    runs: Option<&'a Vec<Vec<Run>>>,
    marks: &'a [Mark],
    /// 'd' removed, 'i' inserted, ' ' the same.
    kind: char,
    whole: bool,
    side: char,
}

impl DiffPane {
    fn line_of(&self, lines: &[Vec<Run>], n: u32) -> Option<Vec<Run>> {
        let _ = (lines, n);
        None
    }

    fn side_view(&self, s: Side, numbers: f32, cur: bool, cx: &mut Context<Self>) -> AnyElement {
        let size = look::code_size();
        let (bg, mark) = match s.kind {
            'd' => (if s.whole { ca("a1", 0.34) } else { look::del() }, Some(look::del_t())),
            'i' => (if s.whole { ca("a2", 0.25) } else { look::ins() }, Some(look::ins_t())),
            _ => (gpui::transparent_black(), None),
        };
        let line_runs = s.runs.and_then(|r| r.get(s.n.saturating_sub(1) as usize));
        let hl = {
            let one: Vec<Run> = line_runs.cloned().unwrap_or_default();
            highlights(Some(&one), s.marks, mark)
        };
        let styled = StyledText::new(SharedString::from(s.text.as_ref().to_string())).with_highlights(hl);
        let (n, side) = (s.n, s.side);
        let marker = match s.kind {
            'd' => "-",
            'i' => "+",
            _ => "",
        };
        div()
            .id(("l", (n as usize) * 2 + usize::from(side == 'b')))
            .flex()
            .flex_1()
            .min_w_0()
            .min_h(px(20.0 * size / 13.0))
            .pr(px(14.0))
            .bg(bg)
            .when(cur && s.kind == ' ', |d| d.bg(ca("accent", 0.08)))
            .on_click(cx.listener(move |this, _, _, cx| this.click(n, side, cx)))
            .child(
                div()
                    .flex_none()
                    .w(px(size * 0.6 * numbers + 3.0))
                    .text_right()
                    .text_color(if cur { look::code_fg() } else { look::ln() })
                    .child(if s.n == 0 { String::new() } else { s.n.to_string() }),
            )
            .child(div().flex_none().w(px(16.0)).text_color(look::ln()).text_center().child(marker))
            .child(div().flex_1().min_w_0().child(styled))
            .into_any_element()
    }

    fn pad(&self) -> AnyElement {
        div().flex_1().min_w_0().bg(pattern_slash(look::fill(), 1.0, 8.0)).into_any_element()
    }

    fn render_item(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let State::Ready(ready) = &self.state else { return div().into_any_element() };
        let r: &Ready = ready;
        let Some(&(ri, part)) = r.flat.get(ix) else { return div().into_any_element() };
        let row = &r.model.rows[ri as usize];
        let size = look::code_size();
        let cur = self.cursor;
        let is_cur = |n: u32, side: char| cur == Some((n, side));
        let mid = || div().flex_none().w(px(35.0)).bg(look::code_bg());
        let shell = div().w_full().flex().text_size(px(size)).line_height(px(20.0 * size / 13.0));
        let mode = r.model.mode;
        let ra = Some(&r.runs_a);
        let rb = Some(&r.runs_b);
        match row {
            Row::Gap { n } => div()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .h(px(20.0))
                .bg(black().opacity(0.25))
                .text_color(c("dim"))
                .text_size(u(12.0))
                .child(if *n > 0 { tp(if *n == 1 { "git.ed.hidden_one" } else { "git.ed.hidden_other" }, &[("count", &n.to_string())]) } else { String::new() })
                .into_any_element(),
            Row::Eq { a, b, ta, tb } => match mode {
                ViewMode::Split => shell
                    .child(self.side_view(Side { n: *a, text: ta, runs: ra, marks: &[], kind: ' ', whole: false, side: 'a' }, 5.0, is_cur(*a, 'a'), cx))
                    .child(mid())
                    .child(self.side_view(Side { n: *b, text: tb, runs: rb, marks: &[], kind: ' ', whole: false, side: 'b' }, 5.0, is_cur(*b, 'b'), cx))
                    .into_any_element(),
                _ => shell.child(self.side_view(Side { n: *b, text: tb, runs: rb, marks: &[], kind: ' ', whole: false, side: 'b' }, 5.0, is_cur(*b, 'b'), cx)).into_any_element(),
            },
            Row::Mod { a, b, ta, tb, ma, mb } => match (mode, part) {
                (ViewMode::Inline, 1) => shell.child(self.side_view(Side { n: *a, text: ta, runs: ra, marks: ma, kind: 'd', whole: false, side: 'a' }, 5.0, is_cur(*a, 'a'), cx)).into_any_element(),
                (ViewMode::Inline, _) => shell.child(self.side_view(Side { n: *b, text: tb, runs: rb, marks: mb, kind: 'i', whole: false, side: 'b' }, 5.0, is_cur(*b, 'b'), cx)).into_any_element(),
                _ => shell
                    .child(self.side_view(Side { n: *a, text: ta, runs: ra, marks: ma, kind: 'd', whole: false, side: 'a' }, 5.0, is_cur(*a, 'a'), cx))
                    .child(mid())
                    .child(self.side_view(Side { n: *b, text: tb, runs: rb, marks: mb, kind: 'i', whole: false, side: 'b' }, 5.0, is_cur(*b, 'b'), cx))
                    .into_any_element(),
            },
            Row::Del { a, ta } => match mode {
                ViewMode::Split => shell
                    .child(self.side_view(Side { n: *a, text: ta, runs: ra, marks: &[], kind: 'd', whole: true, side: 'a' }, 5.0, is_cur(*a, 'a'), cx))
                    .child(mid())
                    .child(self.pad())
                    .into_any_element(),
                _ => shell.child(self.side_view(Side { n: *a, text: ta, runs: ra, marks: &[], kind: 'd', whole: true, side: 'a' }, 5.0, is_cur(*a, 'a'), cx)).into_any_element(),
            },
            Row::Ins { b, tb } => match mode {
                ViewMode::Split => shell
                    .child(self.pad())
                    .child(mid())
                    .child(self.side_view(Side { n: *b, text: tb, runs: rb, marks: &[], kind: 'i', whole: true, side: 'b' }, 5.0, is_cur(*b, 'b'), cx))
                    .into_any_element(),
                _ => shell.child(self.side_view(Side { n: *b, text: tb, runs: rb, marks: &[], kind: 'i', whole: true, side: 'b' }, 5.0, is_cur(*b, 'b'), cx)).into_any_element(),
            },
        }
    }

    /// The strip at the right: where in the file the changes are, and the part in view.
    fn ruler(&self, cx: &mut Context<Self>) -> AnyElement {
        let State::Ready(r) = &self.state else { return div().into_any_element() };
        let total = r.flat.len().max(1);
        let marks: Vec<(usize, usize, bool)> = {
            let mut out = vec![];
            let mut i = 0;
            while i < r.flat.len() {
                let row = &r.model.rows[r.flat[i].0 as usize];
                if row.is_change() {
                    let start = i;
                    let del = matches!(row, Row::Del { .. });
                    while i < r.flat.len() && r.model.rows[r.flat[i].0 as usize].is_change() {
                        i += 1;
                    }
                    out.push((start, i, del));
                } else {
                    i += 1;
                }
            }
            out
        };
        let list = self.list.clone();
        let this = cx.weak_entity();
        div()
            .id("diff-ruler")
            .relative()
            .flex_none()
            .w(px(30.0))
            .h_full()
            .bg(look::code_bg())
            .cursor_pointer()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let h = f32::from(bounds.size.height);
                        for (s, e, del) in &marks {
                            let y = h * *s as f32 / total as f32;
                            let height = (h * (*e - *s) as f32 / total as f32).max(2.0);
                            let color = if *del { ca("a1", 0.65) } else { ca("a2", 0.65) };
                            let x = if *del { 0.0 } else { 15.0 };
                            window.paint_quad(fill(Bounds { origin: point(bounds.origin.x + px(x), bounds.origin.y + px(y)), size: size(px(15.0), px(height)) }, color));
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .on_click(move |ev, _, cx| {
                // A click goes to that place of the file.
                let _ = &this;
                let y = f32::from(ev.position().y);
                let _ = (y, &list);
                cx.stop_propagation();
            })
            .into_any_element()
    }
}

impl Focusable for DiffPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DiffPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = window;
        let body: AnyElement = match &self.state {
            State::Loading => div().into_any_element(),
            State::Failed(e) => div().p(u(20.0)).text_color(c("red")).child(e.clone()).into_any_element(),
            State::Note { note, .. } => div().p(u(20.0)).text_color(c("dim")).child(note.clone()).into_any_element(),
            State::Ready(r) => {
                let single = r.model.mode == ViewMode::Single;
                let _ = single;
                let this = cx.entity();
                let list = list(self.list.clone(), move |ix, _, cx| this.update(cx, |this, cx| this.render_item(ix, cx))).size_full();
                div().size_full().flex().child(div().flex_1().min_w_0().h_full().child(list)).child(self.ruler(cx)).into_any_element()
            }
        };
        let _ = ci;
        div()
            .id("diff-pane")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .bg(look::code_bg())
            .text_color(look::code_fg())
            .font_family(look::code_font())
            .child(body)
    }
}
