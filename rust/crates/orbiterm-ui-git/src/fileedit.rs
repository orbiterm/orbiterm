//! The file editor (file-editor.js): one page for each open file, over the tab model `orbiterm_git::editor::Editor` that all
//! of them share. The model does no work of its own; this file runs its jobs on threads, carries out its events, and wakes it
//! when it says it is due.

use crate::codicon::ci;
use crate::highlight::{self, Kind};
use crate::look::{self, u};
use crate::parts::al;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{
    DiagnosticColors, EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputEditorStyle, InputEvent, InputHighlighter, InputState, Input, Position,
};
use gpui_base::input::Editor as EditorView;
use orbiterm_base::{t, tp};
use orbiterm_git::editor::{Act, Banner, CloseAnswer, Editor, Event, Href, Mode, Next, Place};
use orbiterm_ui::ask::{self, Kind as AskKind};
use orbiterm_ui::pages::{self, Handle, Page};
use orbiterm_ui::{c, ca, hair, icons, layer};
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

// ---------- the tabs everything shares ----------

/// The model of all open files, and the work around it.
pub struct Files {
    pub editor: Editor,
    pages: HashMap<u64, WeakEntity<FilePage>>,
    /// Which wake-up is the current one.
    turn: u64,
    shown: bool,
}

struct GlobalFiles(Entity<Files>);
impl Global for GlobalFiles {}

/// The one `Files` of the app.
pub fn files(cx: &mut App) -> Entity<Files> {
    if let Some(g) = cx.try_global::<GlobalFiles>() {
        return g.0.clone();
    }
    let e = cx.new(|_| Files { editor: Editor::new(), pages: HashMap::new(), turn: 0, shown: false });
    cx.set_global(GlobalFiles(e.clone()));
    e
}

fn page_key(id: u64) -> String {
    format!("file:{id}")
}

/// A file the user asked for from Source Control (inside one of the repos), or clicked in a terminal (`terminal`).
pub fn open_file(path: &str, line: Option<u32>, roots: &[String], terminal: bool, cwd: &str, window: &mut Window, cx: &mut App) {
    let files = files(cx);
    let (path, roots, cwd) = (path.to_string(), roots.to_vec(), cwd.to_string());
    let win = window.window_handle();
    files.update(cx, |f, cx| {
        let next = if terminal { f.editor.open(&path, line.map(|line| Place { line, column: 1 }), &cwd) } else { f.editor.ask(&path, line, None, &roots, &cwd) };
        f.run(next, win, cx);
    });
}

/// A new file without a name.
pub fn new_file(window: &mut Window, cx: &mut App) {
    let files = files(cx);
    let win = window.window_handle();
    files.update(cx, |f, cx| {
        let next = f.editor.new_file();
        f.run(next, win, cx);
    });
}

/// Every unsaved file at a quit: saves them. What `unsaved` still holds after the jobs came back would be lost.
pub fn quit(window: &mut Window, cx: &mut App) {
    let files = files(cx);
    let win = window.window_handle();
    files.update(cx, |f, cx| {
        let next = f.editor.quit();
        f.run(next, win, cx);
    });
}

impl Files {
    /// Does what the model asks: its jobs on threads, its events in the window.
    pub fn run(&mut self, next: Next, win: AnyWindowHandle, cx: &mut Context<Self>) {
        for job in next.jobs {
            cx.spawn(async move |this, cx| {
                let done = cx.background_executor().spawn(async move { job.run() }).await;
                let _ = this.update(cx, |this, cx| {
                    let n = this.editor.finish(done);
                    this.run(n, win, cx);
                });
            })
            .detach();
        }
        if !next.events.is_empty() {
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        for e in next.events {
                            this.event(e, win, window, cx);
                        }
                    });
                });
            });
        }
        self.wake(win, cx);
    }

    /// Wakes the model when it says it is due; with nothing to do there is no timer.
    fn wake(&mut self, win: AnyWindowHandle, cx: &mut Context<Self>) {
        self.turn += 1;
        let turn = self.turn;
        let Some(at) = self.editor.due() else { return };
        let wait = (at - orbiterm_base::now_ms()).max(30.0);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(wait as u64)).await;
            let _ = this.update(cx, |this, cx| {
                if this.turn == turn {
                    let n = this.editor.tick();
                    this.run(n, win, cx);
                }
            });
        })
        .detach();
    }

    /// Whether a file page is in front of a window in use: the model looks at the disk only then.
    pub fn set_shown(&mut self, shown: bool, win: AnyWindowHandle, cx: &mut Context<Self>) {
        if self.shown != shown {
            self.shown = shown;
            let n = self.editor.set_shown(shown);
            self.run(n, win, cx);
        }
    }

    fn edited(&mut self, id: u64, text: &str, win: AnyWindowHandle, cx: &mut Context<Self>) {
        self.editor.edited(id, text);
        self.wake(win, cx);
    }

    /// The page of a tab, while it is open.
    pub fn page(&self, id: u64) -> Option<Entity<FilePage>> {
        self.pages.get(&id)?.upgrade()
    }

    fn event(&mut self, e: Event, win: AnyWindowHandle, window: &mut Window, cx: &mut Context<Self>) {
        match e {
            Event::Show(id) => {
                let place = self.editor.show(id);
                let key = page_key(id);
                let me = cx.entity();
                let page = match self.page(id) {
                    Some(p) => p,
                    None => {
                        let tab = self.editor.tab(id);
                        let seed = (tab.map(|t| t.text().to_string()).unwrap_or_default(), tab.map(|t| t.name.clone()).unwrap_or_default(), tab.and_then(|t| t.path.clone()).unwrap_or_default());
                        let p = cx.new(|cx| FilePage::new(id, me, seed, window, cx));
                        self.pages.insert(id, p.downgrade());
                        if let Some(frame) = pages::frame(cx) {
                            let handle = Handle::new(key.clone(), p.clone(), cx);
                            frame.open_page(handle, window, cx);
                        }
                        p
                    }
                };
                if let Some(frame) = pages::frame(cx) {
                    frame.show_page(&key, window, cx);
                }
                if let Some(place) = place {
                    page.update(cx, |p, cx| p.go_to(place, window, cx));
                }
                let on = window.is_window_active();
                self.set_shown(on, win, cx);
                page.update(cx, |_, cx| cx.notify());
            }
            Event::Text(id) => {
                if let Some(p) = self.page(id) {
                    let text = self.editor.tab(id).map(|t| t.text().to_string()).unwrap_or_default();
                    p.update(cx, |p, cx| p.set_text(&text, window, cx));
                }
            }
            Event::Say(m) => layer::toast(m, cx),
            Event::Confirm { id, path, from } => {
                let name = leaf(&path);
                let folder = parent(&from);
                let (title, text) = (tp("chat.file.save.title", &[("name", &name)]), tp("chat.file.save.text", &[("from", &leaf(&from)), ("folder", &folder)]));
                let this = cx.weak_entity();
                ask::ask(title, text, vec![(t("common.cancel"), AskKind::Plain), (t("editor.save"), AskKind::Main)], window, cx, move |a, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let n = this.editor.confirmed(id, a == Some(1));
                        this.run(n, win, cx);
                    });
                });
            }
            Event::SaveAs { id, name } => {
                let dir = self.editor.tab(id).map(|t| t.cwd.clone()).filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
                let rx = cx.prompt_for_new_path(&dir, Some(&name));
                cx.spawn(async move |this, cx| {
                    let picked = rx.await.ok().and_then(|r| r.ok()).flatten();
                    let _ = this.update(cx, |this, cx| match picked {
                        Some(p) => {
                            let n = this.editor.save_as(id, &p.to_string_lossy());
                            this.run(n, win, cx);
                        }
                        None => this.editor.not_saved(id),
                    });
                })
                .detach();
            }
            Event::AskClose { id, name } => {
                let this = cx.weak_entity();
                let buttons = vec![(t("common.cancel"), AskKind::Plain), (t("editor.dontSave"), AskKind::Danger), (t("editor.save"), AskKind::Main)];
                ask::ask(tp("editor.saveAsk.title", &[("name", &name)]), t("editor.saveAsk.detail"), buttons, window, cx, move |a, _, cx| {
                    let answer = match a {
                        Some(1) => CloseAnswer::DontSave,
                        Some(2) => CloseAnswer::Save,
                        _ => CloseAnswer::Cancel,
                    };
                    let _ = this.update(cx, |this, cx| {
                        let n = this.editor.close_answer(id, answer);
                        this.run(n, win, cx);
                    });
                });
            }
            Event::Closed(id) => {
                self.pages.remove(&id);
                pages::close(&page_key(id), window, cx);
            }
            Event::Outside(path) => cx.open_with_system(std::path::Path::new(&path)),
        }
    }
}

fn leaf(p: &str) -> String {
    p.rsplit(['/', '\\']).next().unwrap_or(p).to_string()
}

fn parent(p: &str) -> String {
    p.rsplit_once(['/', '\\']).map(|x| x.0.to_string()).unwrap_or_default()
}

// ---------- the colours ----------

struct NoStyles;
impl HighlightStyleResolver for NoStyles {
    fn style(&self, _: &str) -> Option<HighlightStyle> {
        None
    }
}

/// The editor's colours: the terminals', as the code in the diff has them.
pub fn editor_style() -> InputEditorStyle {
    InputEditorStyle {
        foreground: look::code_fg(),
        muted_foreground: look::ln(),
        background: look::code_bg(),
        border: hair(),
        selection: ca("selection", 0.45),
        caret: c("code-cursor"),
        diagnostics: DiagnosticColors { error: c("red"), warning: c("amber"), info: c("sky"), hint: c("dim") },
        highlight_styles: Arc::new(NoStyles),
        editor_invisible: Some(ca("txt", 0.2)),
        editor_active_line: Some(ca("txt", 0.05)),
        editor_gutter_background: Some(look::code_bg()),
        fold_icon_renderer: None,
    }
}

// ---------- the colours of the words ----------

/// The syntax of one buffer, as the editor asks for it.
struct Lexer {
    lang: &'static highlight::Lang,
    runs: Vec<(Range<usize>, Kind)>,
}

impl InputHighlighter for Lexer {
    fn language(&self) -> SharedString {
        self.lang.id.into()
    }

    fn update(&mut self, _: Option<InputEdit>, text: &gpui_base::input::Rope, _: bool, _: &mut Window, _: &mut Context<EditorState>) {
        let s = text.to_string();
        self.runs = highlight::lex_flat(&s, self.lang);
    }

    fn styles(&self, range: &Range<usize>, _: &dyn HighlightStyleResolver) -> Vec<(Range<usize>, HighlightStyle)> {
        let first = self.runs.partition_point(|(r, _)| r.end <= range.start);
        let mut out = vec![];
        let mut at = range.start;
        for (r, k) in &self.runs[first..] {
            if r.start >= range.end {
                break;
            }
            let (s, e) = (r.start.max(range.start), r.end.min(range.end));
            if s > at {
                out.push((at..s, HighlightStyle::default()));
            }
            if e > s {
                out.push((s..e, highlight::style(*k)));
                at = e;
            }
        }
        if at < range.end {
            out.push((at..range.end, HighlightStyle::default()));
        }
        out
    }

    fn fold_ranges(&self, text: &gpui_base::input::Rope) -> Vec<FoldRange> {
        // Where the indentation deepens and comes back: a block.
        let all = text.to_string();
        let lines: Vec<&str> = all.split('\n').collect();
        let n = lines.len();
        let mut out = vec![];
        let mut stack: Vec<(usize, usize)> = vec![];
        for (i, line) in lines.iter().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let d = line.chars().take_while(|c| *c == ' ' || *c == '\t').count();
            while let Some(&(sl, sd)) = stack.last() {
                if d <= sd {
                    stack.pop();
                    if i > sl + 2 {
                        out.push(FoldRange::new(sl, i - 1));
                    }
                } else {
                    break;
                }
            }
            stack.push((i, d));
        }
        for (sl, _) in stack {
            if n > sl + 2 {
                out.push(FoldRange::new(sl, n - 1));
            }
        }
        out
    }
}

// ---------- the page ----------

pub struct FilePage {
    id: u64,
    files: Entity<Files>,
    state: Entity<EditorState>,
    goto: Entity<InputState>,
    goto_open: bool,
    focus: FocusHandle,
    /// The tab's text this buffer has now (a change from outside goes in as one step).
    _subs: Vec<Subscription>,
}

impl FilePage {
    fn new(id: u64, files: Entity<Files>, seed: (String, String, String), window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (text, name, path) = seed;
        let lang = highlight::language_of(if path.is_empty() { &name } else { &path });
        let state = cx.new(|cx| {
            let mut s = EditorState::new(window, cx).line_number(true).folding(true).soft_wrap(false);
            if let Some(l) = lang {
                s = s.language(l.id);
            }
            s
        });
        state.update(cx, |s, cx| {
            s.set_editor_style(editor_style());
            if let Some(l) = lang {
                s.set_highlighter_factory(Rc::new(move |_| Some(Box::new(Lexer { lang: l, runs: vec![] }) as Box<dyn InputHighlighter>)), cx);
            }
            s.set_value(text.as_str(), window, cx);
        });
        let goto = cx.new(|cx| InputState::new(window, cx).placeholder(t("editor.goto.placeholder")));
        let me = cx.entity();
        let win = window.window_handle();
        let f2 = files.clone();
        let subs = vec![
            cx.subscribe_in(&state, window, move |_, st, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = st.read(cx).value().to_string();
                    f2.update(cx, |f, cx| f.edited(id, &text, win, cx));
                    me.update(cx, |_, cx| cx.notify());
                }
            }),
            cx.subscribe_in(&goto, window, |this, input, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let n: usize = input.read(cx).value().trim().parse().unwrap_or(0);
                    if n > 0 {
                        this.state.update(cx, |s, cx| s.set_cursor_position(Position::new(n as u32 - 1, 0), window, cx));
                    }
                    this.goto_open = false;
                    cx.notify();
                }
            }),
            // The model looks at the disk only while this page is in front of a window in use.
            cx.observe_window_activation(window, |this, window, cx| this.shown(window, cx)),
        ];
        FilePage { id, files, state, goto, goto_open: false, focus: cx.focus_handle(), _subs: subs }
    }

    fn shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let front = match pages::frame(cx) {
            Some(f) => f.front_page(cx).is_none_or(|k| k == page_key(self.id)),
            None => true,
        };
        let on = front && window.is_window_active();
        let win = window.window_handle();
        self.files.update(cx, |f, cx| f.set_shown(on, win, cx));
    }

    fn go_to(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let pos = Position::new(place.line.saturating_sub(1), place.column.saturating_sub(1));
        self.state.update(cx, |s, cx| s.set_cursor_position(pos, window, cx));
    }

    /// The model's text was read again: it goes in as the buffer's.
    fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| s.set_value(text, window, cx));
        cx.notify();
    }

    fn act(&mut self, a: Act, window: &mut Window, cx: &mut Context<Self>) {
        let (id, win) = (self.id, window.window_handle());
        let path = self.files.read(cx).editor.tab(id).and_then(|t| t.path.clone());
        self.files.update(cx, |f, cx| match a {
            Act::Mode => {
                f.editor.toggle_mode(id);
                cx.notify();
            }
            Act::SaveAs => {
                let n = f.editor.save_key(id);
                f.run(n, win, cx);
            }
            Act::External => {
                let n = f.editor.save(id);
                f.run(n, win, cx);
                if let Some(p) = &path {
                    cx.open_with_system(std::path::Path::new(p));
                }
            }
            Act::Reveal => {
                if let Some(p) = &path {
                    cx.reveal_path(std::path::Path::new(p));
                }
            }
        });
        cx.notify();
    }

    fn banner_button(&self, id: &'static str, label: String, cx: &mut Context<Self>, f: impl Fn(&mut Editor, u64) -> Next + 'static) -> Stateful<Div> {
        let tab = self.id;
        div()
            .id(id)
            .px(u(8.0))
            .py(u(2.0))
            .rounded(u(4.0))
            .border_1()
            .border_color(hair())
            .cursor_pointer()
            .hover(|s| s.bg(look::hover()))
            .aria_label(label.clone())
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| {
                let win = window.window_handle();
                this.files.update(cx, |fl, cx| {
                    let n = f(&mut fl.editor, tab);
                    fl.run(n, win, cx);
                });
            }))
    }
}

impl Focusable for FilePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Page for FilePage {
    fn title(&self, cx: &App) -> SharedString {
        self.files.read(cx).editor.tab(self.id).map(|t| t.name.clone()).unwrap_or_default().into()
    }

    fn icon(&self) -> &'static str {
        icons::NOTES
    }

    fn dirty(&self, cx: &App) -> bool {
        self.files.read(cx).editor.tab(self.id).is_some_and(|t| t.dirty())
    }

    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // The model saves first, or asks; the tab goes when it says it is closed.
        let (id, win) = (self.id, window.window_handle());
        self.files.update(cx, |f, cx| {
            let n = f.editor.close(id);
            f.run(n, win, cx);
        });
        false
    }
}

/// A Markdown file as text with its headings, lists and code set apart.
fn preview(text: &str) -> Div {
    let mut col = div().flex().flex_col().gap(u(6.0)).p(u(24.0)).max_w(u(820.0)).text_color(c("txt")).text_size(u(14.0));
    let mut in_code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        let el = if in_code {
            div().font_family(look::code_font()).text_size(u(12.5)).bg(look::code_bg()).px(u(8.0)).child(line.to_string())
        } else if let Some(h) = line.strip_prefix("### ") {
            div().text_size(u(16.0)).font_weight(FontWeight::BOLD).child(h.to_string())
        } else if let Some(h) = line.strip_prefix("## ") {
            div().text_size(u(20.0)).font_weight(FontWeight::BOLD).child(h.to_string())
        } else if let Some(h) = line.strip_prefix("# ") {
            div().text_size(u(26.0)).font_weight(FontWeight::BOLD).child(h.to_string())
        } else if let Some(i) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            div().flex().gap(u(8.0)).pl(u(12.0)).child("\u{2022}").child(i.to_string())
        } else if line.trim().is_empty() {
            div().h(u(6.0))
        } else {
            div().child(line.to_string())
        };
        col = col.child(el);
    }
    col
}

impl Render for FilePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = window;
        let id = self.id;
        let (crumbs, actions, banner, enc, tab_info) = {
            let f = self.files.read(cx);
            let e = &f.editor;
            let info = e.tab(id).map(|t| (t.mode, t.untitled(), t.path.clone().unwrap_or_else(|| t.name.clone())));
            (e.crumbs(id), e.actions(id), e.banner(id), e.encoding(id), info)
        };
        let Some((mode, _untitled, path)) = tab_info else { return div().into_any_element() };
        let pos = self.state.read(cx).cursor_position();
        let sep = ci("chevron-right", look::icon_color());
        let mut bar = div().flex().flex_none().items_center().h(u(22.0)).px(u(12.0)).gap(u(2.0)).text_size(u(12.0)).text_color(c("txt2")).overflow_hidden();
        let n = crumbs.len();
        for (i, part) in crumbs.into_iter().enumerate() {
            bar = bar.child(div().whitespace_nowrap().when(i + 1 == n, |d| d.text_color(c("txt"))).child(part));
            if i + 1 < n {
                bar = bar.child(div().opacity(0.6).child(ci("chevron-right", look::icon_color())));
            }
        }
        let _ = sep;
        let buttons = actions.into_iter().enumerate().map(|(i, a)| {
            let (icon, act) = (
                match a.act {
                    Act::Mode => if mode == Mode::Preview { "edit" } else { "open-preview" },
                    Act::SaveAs => "save",
                    Act::External => "go-to-file",
                    Act::Reveal => "folder-opened",
                },
                a.act,
            );
            al(("fact", i), icon, a.title).on_click(cx.listener(move |this, _, window, cx| this.act(act, window, cx)))
        });
        let top = div().flex().flex_none().items_center().justify_between().border_b_1().border_color(hair()).child(bar).child(div().flex().items_center().gap(u(2.0)).pr(u(8.0)).children(buttons));
        let banner_el = banner.map(|b| {
            let (text, buttons): (String, Vec<AnyElement>) = match b {
                Banner::Conflict(m) => (
                    m,
                    vec![
                        self.banner_button("use-disk", t("editor.useDisk"), cx, |e, id| e.use_disk(id)).into_any_element(),
                        self.banner_button("keep-mine", t("editor.keepMine"), cx, |e, id| e.keep_mine(id)).into_any_element(),
                    ],
                ),
                Banner::Failed(m) => (m, vec![self.banner_button("retry", t("common.retry"), cx, |e, id| e.retry(id)).into_any_element()]),
            };
            div().flex().flex_none().items_center().gap(u(10.0)).px(u(12.0)).py(u(6.0)).bg(ca("amber", 0.15)).text_size(u(12.0)).child(div().flex_1().min_w_0().child(text)).children(buttons)
        });
        let body: AnyElement = if mode == Mode::Preview {
            let text = self.files.read(cx).editor.tab(id).map(|t| t.text().to_string()).unwrap_or_default();
            div().id("md").size_full().overflow_y_scroll().child(preview(&text)).into_any_element()
        } else {
            div().size_full().font_family(look::code_font()).text_size(px(look::code_size())).child(EditorView::new(&self.state)).into_any_element()
        };
        let (indent, _) = (t("editor.indent.spaces"), ());
        let lang = highlight::label_of(&path);
        let status = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .h(u(22.0))
            .px(u(10.0))
            .gap(u(14.0))
            .bg(c("accent"))
            .text_color(c("ink"))
            .text_size(u(12.0))
            .child(tp("git.sb.lnCol", &[("line", &(pos.line + 1).to_string()), ("col", &(pos.character + 1).to_string())]))
            .child(tp("editor.indent.spaces", &[("n", "4")]))
            .children(enc.map(|(e, _)| e.to_string()))
            .children(enc.map(|(_, l)| l.to_string()))
            .child(lang);
        let _ = indent;
        let goto = self.goto_open.then(|| div().absolute().top(u(40.0)).right(u(24.0)).w(u(220.0)).p(u(6.0)).rounded(u(6.0)).bg(c("panel")).border_1().border_color(hair()).child(Input::new(&self.goto)));
        div()
            .id("file-page")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(look::code_bg())
            .text_color(c("txt"))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if k.modifiers.secondary(cx) && k.key == "s" {
                    let (id, win) = (this.id, window.window_handle());
                    this.files.update(cx, |f, cx| {
                        let n = f.editor.save_key(id);
                        f.run(n, win, cx);
                    });
                    cx.stop_propagation();
                } else if k.modifiers.control && k.key == "g" {
                    this.goto_open = !this.goto_open;
                    if this.goto_open {
                        let g = this.goto.clone();
                        g.update(cx, |s, cx| s.focus(window, cx));
                    }
                    cx.notify();
                } else if k.key == "escape" && this.goto_open {
                    this.goto_open = false;
                    cx.notify();
                }
            }))
            .child(top)
            .children(banner_el)
            .child(div().flex_1().min_h_0().child(body))
            .child(status)
            .children(goto)
            .into_any_element()
    }
}

/// What a link in a preview does.
pub fn href(files: &Files, id: u64, link: &str) -> Href {
    files.editor.href(id, link)
}

impl Files {
    /// The ids of the pages open now.
    pub fn open_ids(&self) -> Vec<u64> {
        self.pages.iter().filter(|(_, p)| p.upgrade().is_some()).map(|(i, _)| *i).collect()
    }
}
