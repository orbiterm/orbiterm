//! The Source Control page (git.js): the repositories' changes with their message box and commit button, the history graph
//! below, and beside them the editor card with the diff of what is picked and the files that are open. This file holds what
//! the page knows and does; `side` draws the side bar, `card` the editor card and the status bar.

mod commit;
mod input;
mod sources;
mod tabs;

use crate::data::{self, Listing, Reach};
use crate::diffpane::{DiffPane, Spec};
use crate::fileedit::{self, Files, Shown};
use crate::look::{self, cpx, u};
use crate::parts::Heights;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEvent, TextareaState};
use orbiterm_base::{now_ms, prefs, t};
use orbiterm_git::actions::{self, ChangesView, CommitHow, CommitStart, GroupKind};
use orbiterm_git::history::{self, CommitFile, GraphRow, RowKind};
use orbiterm_git::repos::{self, Repo};
use orbiterm_ui::ask::{self, Kind, Look};
use orbiterm_ui::hub::{Hub, HubEvent};
use orbiterm_ui::menu::{self, Item};
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::{c, layer};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

pub(crate) const MOD: &str = if cfg!(windows) { "Ctrl+" } else { "\u{2318}" };
/// The least the two parts of the page and of the side bar keep.
const MIN_SIDE: f32 = 170.0;
const MIN_CARD: f32 = 360.0;
const MIN_PANE: f32 = 44.0;

/// A row of the changes tree: indexes into `view`.
#[derive(Clone, Copy)]
pub(crate) enum CRow {
    Repo(usize),
    Input(usize),
    Button(usize),
    Group(usize, usize),
    File(usize, usize, usize),
}

/// A row of the graph list.
#[derive(Clone, Copy)]
pub(crate) enum GLine {
    Commit(usize),
    File(usize, usize),
    More,
}

pub(crate) struct GraphData {
    pub root: Option<String>,
    pub rows: Vec<GraphRow>,
    n: usize,
    more: bool,
    sig: String,
    at: f64,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Drag {
    Side,
    Graph,
}

/// A tab of the editor card.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Diff,
    File(u64),
}

/// A git job of a repo that the user started.
type Job = Box<dyn FnOnce(&repos::Sources) -> Result<(), String> + Send>;

pub struct SourceControl {
    pub(crate) key: SharedString,
    pub(crate) focus: FocusHandle,
    /// The lists' own keys: the changes, the graph.
    pub(crate) lists: [FocusHandle; 2],
    pub(crate) repos: Vec<Repo>,
    no_git: bool,
    pub(crate) loaded: bool,
    loading: bool,
    /// Look again once the look under way is back.
    again: bool,
    /// The loop that looks every few seconds is running: only while the page is in front.
    watching: bool,
    last_look: f64,
    /// How long the last look took, in ms.
    took: f64,
    pub(crate) view: ChangesView,
    pub(crate) rows: Vec<CRow>,
    pub(crate) changes: ListState,
    pub(crate) heights: Heights,
    pub(crate) drafts: HashMap<String, (Entity<TextareaState>, Subscription)>,
    /// The repos a commit runs in: another isn't started.
    committing: HashSet<String>,
    pub(crate) sel: Option<String>,
    /// The row of Changes under the mouse.
    pub(crate) over: Option<usize>,
    /// The graph's row under the mouse.
    pub(crate) over_line: Option<usize>,
    pub(crate) shut: HashSet<String>,
    pub(crate) pane_shut: [bool; 2],
    pub(crate) graph_root: Option<String>,
    pub(crate) graph: GraphData,
    pub(crate) graph_all: bool,
    pub(crate) opened: HashMap<String, Option<Vec<CommitFile>>>,
    pub(crate) lines: Vec<GLine>,
    pub(crate) graph_scroll: UniformListScrollHandle,
    graph_seq: u64,
    /// The language changed: the graph's words are made again at the next draw.
    words_stale: bool,
    /// The diff's tab, and what its file's numbers were when it was read.
    pub(crate) diff: Option<(Entity<DiffPane>, Subscription)>,
    diff_sig: String,
    /// The tab picked last.
    front: Tab,
    pub(crate) files: Entity<Files>,
    pub(crate) tabs_scroll: ScrollHandle,
    pub(crate) all_repos: bool,
    pub(crate) side_off: bool,
    pub(crate) side_w: f32,
    /// 0: not set yet, two fifths of the side bar.
    pub(crate) graph_h: f32,
    pub(crate) drag: Option<Drag>,
    /// Where the side bar is drawn.
    pub(crate) side_at: Bounds<Pixels>,
    pub(crate) page_w: f32,
    pub(crate) menu: Option<(Entity<menu::Menu>, Subscription)>,
    _subs: Vec<Subscription>,
}

/// The page that is open, for what comes from elsewhere (a file clicked in a terminal, the icon's click).
struct Open(WeakEntity<SourceControl>);
impl Global for Open {}

pub fn open_page(cx: &App) -> Option<Entity<SourceControl>> {
    cx.try_global::<Open>()?.0.upgrade()
}

impl SourceControl {
    /// A new language: the group names, the graph's rows and the language label are made again.
    pub fn language_changed(&mut self, cx: &mut Context<Self>) {
        self.rebuild(cx);
        self.words_stale = true;
        cx.notify();
    }

    pub fn new(key: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        let files = fileedit::files(cx);
        let (me, win) = (cx.weak_entity(), window.window_handle());
        cx.set_global(Open(me.clone()));
        let subs = vec![
            // What the sessions write is the news that something changed.
            cx.subscribe_in(&hub, window, |this, _, event: &HubEvent, window, cx| {
                if !matches!(event, HubEvent::Chats) && this.shown(window, cx) {
                    this.refresh_soon(window, cx);
                }
            }),
            cx.observe_window_visibility(window, |this, _, window, cx| {
                this.files_shown(window, cx);
                cx.notify();
            }),
            // Another app in front: what was typed is saved. Back again: the files may be others.
            cx.observe_window_activation(window, |this, window, cx| {
                let active = window.is_window_active();
                this.files.update(cx, |f, cx| if active { f.look(window, cx) } else { f.save_all(window, cx) });
            }),
            cx.subscribe_in(&files, window, |this, _, shown: &Shown, window, cx| {
                if !shown.new {
                    this.all_repos = false;
                }
                this.pick(Tab::File(shown.id), window, cx);
            }),
            cx.observe_in(&files, window, |this, _, window, cx| this.follow(window, cx)),
            // Before the app's own keys: Cmd+W closes a tab of the card, not the page.
            cx.intercept_keystrokes(move |ev, window, cx| {
                if window.window_handle() == win
                    && let Some(this) = me.upgrade()
                    && this.update(cx, |this, cx| this.key(&ev.keystroke, window, cx))
                {
                    cx.stop_propagation();
                }
            }),
        ];
        let num = |k: &str, d: f64| prefs::number(k).filter(|v| *v > 0.0).unwrap_or(d) as f32;
        SourceControl {
            key: key.into(),
            focus: cx.focus_handle(),
            lists: [cx.focus_handle(), cx.focus_handle()],
            repos: vec![],
            no_git: false,
            loaded: false,
            loading: false,
            again: false,
            watching: false,
            last_look: 0.0,
            took: 0.0,
            view: actions::changes_view(&[], None, false),
            rows: vec![],
            changes: ListState::new(0, ListAlignment::Top, px(400.0)),
            heights: Heights::default(),
            drafts: HashMap::new(),
            committing: HashSet::new(),
            sel: None,
            over: None,
            over_line: None,
            shut: HashSet::new(),
            pane_shut: [prefs::bool("git.shut.changes", false), prefs::bool("git.shut.graph", false)],
            graph_root: None,
            graph: GraphData { root: None, rows: vec![], n: 50, more: false, sig: String::new(), at: 0.0 },
            graph_all: false,
            opened: HashMap::new(),
            lines: vec![],
            graph_scroll: UniformListScrollHandle::new(),
            graph_seq: 0,
            words_stale: false,
            diff: None,
            diff_sig: String::new(),
            front: Tab::Diff,
            files,
            tabs_scroll: ScrollHandle::new(),
            all_repos: false,
            side_off: false,
            side_w: num("git.sideWidth", 300.0),
            graph_h: num("git.graphHeight", 0.0),
            drag: None,
            side_at: Bounds::default(),
            page_w: 0.0,
            menu: None,
            _subs: subs,
        }
    }

    // ---------- the graph ----------

    // ---------- doing things ----------

    // ---------- the tabs of the card ----------

    // ---------- the keys ----------

    // ---------- menus and sashes ----------
}

/// A question's first paragraph is the alert's message (bold), the rest its smaller text.
fn split_message(text: &str) -> (String, String) {
    match text.split_once("\n\n") {
        Some((message, rest)) => (message.to_owned(), rest.to_owned()),
        None => (text.to_owned(), String::new()),
    }
}

fn group_key(root: &str, kind: GroupKind) -> String {
    format!("g:{root}|{}", if kind == GroupKind::Index { "index" } else { "work" })
}

impl Focusable for SourceControl {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Page for SourceControl {
    fn title(&self, _: &App) -> SharedString {
        t("git.title").into()
    }

    /// The files stay open behind it, saved; a new one's text is kept.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.files.update(cx, |f, cx| f.save_all(window, cx));
        true
    }
}

impl Render for SourceControl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.words_stale) {
            self.load_graph(false, window, cx);
        }
        self.watch(window, cx);
        let side = (!self.side_off).then(|| self.side(window, cx));
        let sash = (!self.side_off).then(|| {
            div()
                .id("sash-v")
                .absolute()
                .left(u(self.side_w))
                .ml(cpx(4.0))
                .top_0()
                .bottom_0()
                .w(cpx(4.0))
                .cursor_col_resize()
                .when(self.drag == Some(Drag::Side), |d| d.bg(c("accent")))
                .transition(orbiterm_ui::motion::ms(100).after(Duration::from_millis(300)).coming())
                .hover(|s| s.bg(c("accent")))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.drag = Some(Drag::Side);
                    cx.notify();
                }))
        });
        let card = self.card(window, cx);
        let status = self.status_bar(cx);
        let this = cx.weak_entity();
        div()
            .id("scm")
            .track_focus(&self.focus)
            .key_context("SourceControl")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(cpx(8.0))
            .text_color(c("txt"))
            .font_family(orbiterm_ui::shape::family_of("system"))
            .text_size(u(13.0))
            .line_height(look::line_height())
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if this.drag.is_some() && ev.pressed_button != Some(MouseButton::Left) {
                    this.drop_sash(cx);
                }
                this.dragged(ev.position, window, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.drop_sash(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.drop_sash(cx)))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(cpx(8.0))
                    // How wide the page is, for the sash.
                    .child(canvas(move |b, _, cx| drop(this.update(cx, |this, _| this.page_w = f32::from(b.size.width))), |_, _, _, _| ()).absolute().size_full())
                    .children(side)
                    .child(card)
                    .children(sash),
            )
            .child(status)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}
