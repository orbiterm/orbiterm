//! The board: every note as a tile, folders as scope chips, search, drag to move, menus; a tile opens the note as a page.

use crate::panel::{NotePanel, PanelEvent};
use crate::state::{self, NotesEvent};
use crate::{c, ca, em};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_notes::library::NoteRow;
use orbiterm_notes::view::{self, BoardQuery};
use orbiterm_ui::icons;
use orbiterm_ui::menu::{Item, Menu};

pub struct NotesBoard {
    search: Entity<InputState>,
    scope: Option<String>,
    more: bool,
    open: Option<Entity<NotePanel>>,
    focus: FocusHandle,
    menu: Option<(Entity<Menu>, Subscription)>,
    undo_until: Option<std::time::Instant>,
    scroll: UniformListScrollHandle,
    drop_on: Option<String>,
    _subs: Vec<Subscription>,
}

#[derive(Clone)]
struct Dragged(String, String);

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().px(em(0.8)).py(em(0.4)).rounded(em(0.5)).border_1().border_color(c("accent")).bg(c("panel")).text_color(c("hi")).child(self.1.clone())
    }
}

impl Focusable for NotesBoard {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.open {
            Some(p) => p.read(cx).focus_handle(cx),
            None => self.focus.clone(),
        }
    }
}

impl orbiterm_ui::pages::Page for NotesBoard {
    fn title(&self, _: &App) -> SharedString {
        t("notes.board.tag").into()
    }
    fn icon(&self) -> &'static str {
        icons::NOTES
    }
}

impl NotesBoard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("notes.board.search")));
        let mut subs = vec![cx.subscribe(&search, |_, _, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                cx.notify();
            }
        })];
        if let Some(n) = state::global(cx) {
            subs.push(cx.subscribe(&n, |this, _, ev: &NotesEvent, cx| {
                if let NotesEvent::Deleted(_) = ev {
                    this.undo_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(6));
                    let weak = cx.weak_entity();
                    cx.spawn(async move |_, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(6100)).await;
                        let _ = weak.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                }
                cx.notify();
            }));
        }
        NotesBoard { search, scope: None, more: false, open: None, focus: cx.focus_handle(), menu: None, undo_until: None, scroll: UniformListScrollHandle::new(), drop_on: None, _subs: subs }
    }

    pub fn open_note(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = id.to_owned();
        let p = cx.new(|cx| NotePanel::new(Some(id), window, cx).with_back());
        let sub = cx.subscribe(&p, |this, _, ev: &PanelEvent, cx| {
            let _ = ev;
            this.open = None;
            cx.notify();
        });
        self._subs.push(sub);
        self.open = Some(p);
        cx.notify();
    }

    fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(lib) = state::library(cx) else { return };
        let project = self.scope.as_ref().and_then(|d| lib.projects().into_iter().find(|p| &p.dir == d)).map(|p| (p.dir, p.name));
        let id = lib.new_note(project.as_ref().map(|(a, b)| (a.as_str(), b.as_str())));
        self.open_note(&id, window, cx);
    }

    fn tile(&mut self, r: &NoteRow, u: f32, cx: &mut Context<Self>) -> AnyElement {
        let id = r.id.clone();
        let name = if !r.title.is_empty() { r.title.clone() } else if !r.name.is_empty() { r.name.clone() } else { t("notes.tile.empty") };
        let meta = if r.chars == 0 { t("notes.tile.empty") } else { tp("notes.edited", &[("when", &state::ago(r.changed))]) };
        let meta = if r.pinned { format!("{} · {meta}", t("notes.tile.pinned")) } else if r.in_window { format!("{} · {meta}", t("notes.ctx.open")) } else { meta };
        let over = self.drop_on.as_deref() == Some(r.id.as_str());
        let this = cx.weak_entity();
        let (oid, mid) = (id.clone(), id.clone());
        let row = r.clone();
        div()
            .id(SharedString::from(format!("tile-{id}")))
            .relative()
            .flex_1()
            .w_0()
            .min_w_0()
            .h(px(150.0 * u))
            .p(em(0.9))
            .rounded(em(0.6))
            .border_1()
            .border_color(if over { c("accent") } else { crate::hair() })
            .bg(black().opacity(0.18))
            .cursor_pointer()
            .overflow_hidden()
            .hover(|s| s.border_color(ca("accent", 0.5)))
            .on_click(cx.listener(move |this, _, window, cx| this.open_note(&oid, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.context_menu(&mid, ev.position, window, cx)),
            )
            .on_drag(Dragged(id.clone(), name.clone()), |d, _, _, cx| cx.new(|_| d.clone()))
            .drag_over::<Dragged>(move |s, _, _, _| s.border_color(c("accent")))
            .on_drop(cx.listener({
                let to = id.clone();
                move |this, d: &Dragged, _, cx| {
                    this.drop_on = None;
                    if let Some(lib) = state::library(cx) {
                        lib.move_note(&d.0, &to, false);
                    }
                    cx.notify();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(0.5))
                    .child(orbiterm_ui::one_line(name).flex_1().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD))
                    .when(row.shared, |d| d.child(orbiterm_ui::icon(icons::PEOPLE, 12.0 * u, c("accent"))))
                    .when(row.ai_hidden, |d| d.child(div().text_color(c("dim")).text_size(em(0.8)).child("◌"))),
            )
            .child(div().text_color(c("dim")).text_size(em(0.82)).child(meta))
            .child(div().mt(em(0.5)).flex_1().overflow_hidden().text_color(c("txt3")).text_size(em(0.88)).child(row.preview.lines().map(|l| l.trim_start_matches(|c: char| c == '#' || c == '>' || c == '-' || c == '*' || c == ' ').trim_start_matches("[ ] ").to_owned()).collect::<Vec<_>>().join(" · ")))
            .when_some(row.project.clone(), |d, (_, p)| d.child(div().text_color(c("accent")).text_size(em(0.8)).child(p)))
            .into_any_element()
            .tap(|_| {
                let _ = &this;
            })
    }

    fn context_menu(&mut self, id: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(lib) = state::library(cx) else { return };
        let Some(r) = lib.rows().into_iter().find(|r| r.id == id) else { return };
        let this = cx.weak_entity();
        let mut items = Vec::new();
        {
            let (w, id) = (this.clone(), id.to_owned());
            items.push(Item::new(t("notes.ctx.open"), move |window, cx| {
                let id = id.clone();
                let _ = w.update(cx, |b, cx| b.open_note(&id, window, cx));
            }));
        }
        {
            let (lib, id) = (lib.clone(), id.to_owned());
            items.push(Item::new(t(if r.pinned { "notes.ctx.pinned" } else { "notes.ctx.pin" }), move |_, _| {
                lib.pin_note(&id);
            }));
        }
        for p in lib.projects().into_iter().take(8) {
            let (lib, id) = (lib.clone(), id.to_owned());
            items.push(Item::new(format!("{} · {}", t("notes.ctx.move"), p.name), move |_, _| lib.set_project(&id, Some((&p.dir, &p.name)))));
        }
        {
            let (lib, id) = (lib.clone(), id.to_owned());
            let hide = !r.ai_hidden;
            items.push(Item::new(t(if hide { "notes.ctx.aiHide" } else { "notes.ctx.aiShow" }), move |_, _| lib.set_ai_hidden(&id, hide)));
        }
        {
            let (lib, id) = (lib.clone(), id.to_owned());
            items.push(Item::danger(t("notes.ctx.delete"), move |_, _| lib.remove_note(&id, false)));
        }
        let menu = Menu::open(items, at, window, cx);
        let sub = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, sub));
    }
}

trait Tap: Sized {
    fn tap(self, f: impl FnOnce(&Self)) -> Self {
        f(&self);
        self
    }
}
impl<T> Tap for T {}

impl Render for NotesBoard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(p) = &self.open {
            return div().size_full().child(p.clone()).into_any_element();
        }
        let Some(lib) = state::library(cx) else {
            return orbiterm_ui::controls::empty(icons::NOTES, t("notes.board.tag"), String::new()).into_any_element();
        };
        let u = f32::from(window.rem_size()) / 12.5;
        let q = BoardQuery { project: self.scope.clone(), search: self.search.read(cx).value().to_string() };
        let b = view::board(&lib, &q);
        let width = f32::from(window.viewport_size().width) - 120.0 * u;
        let cols = ((width / (262.0 * u)) as usize).clamp(1, 8);
        let rows_n = (b.tiles.len() + 1).div_ceil(cols);
        let mut tiles: Vec<Option<NoteRow>> = b.tiles.iter().cloned().map(Some).collect();
        tiles.push(None);
        let tiles = std::rc::Rc::new(tiles);
        let list = uniform_list(
            "notes-grid",
            rows_n,
            cx.processor({
                let tiles = tiles.clone();
                move |this, range: std::ops::Range<usize>, window, cx| {
                    let u = f32::from(window.rem_size()) / 12.5;
                    range
                        .map(|ri| {
                            let mut row = div().flex().gap(em(0.9)).pb(em(0.9)).px(em(0.1));
                            for ci in 0..cols {
                                row = match tiles.get(ri * cols + ci) {
                                    Some(Some(r)) => row.child(this.tile(r, u, cx)),
                                    Some(None) => row.child(
                                        div()
                                            .id("new-tile")
                                            .flex_1()
                                            .w_0()
                                            .h(px(150.0 * u))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(em(0.6))
                                            .border_1()
                                            .border_dashed()
                                            .border_color(crate::line())
                                            .text_color(c("dim"))
                                            .cursor_pointer()
                                            .hover(|s| s.border_color(c("accent")).text_color(c("accent")))
                                            .on_click(cx.listener(|this, _, window, cx| this.new_note(window, cx)))
                                            .child(t("notes.board.new")),
                                    ),
                                    None => row.child(div().flex_1().w_0()),
                                };
                            }
                            row.into_any_element()
                        })
                        .collect()
                }
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        let projects = b.projects.clone();
        let shown = if self.more { projects.len() } else { projects.len().min(4) };
        let chips = div()
            .flex()
            .flex_wrap()
            .gap(em(0.5))
            .child(self.chip("scope-all", t("notes.scope.all"), self.scope.is_none(), None, cx))
            .children(projects.iter().take(shown).map(|p| self.chip(SharedString::from(format!("scope-{}", p.dir)), format!("{} {}", p.label, p.count), self.scope.as_deref() == Some(p.dir.as_str()), Some(p.dir.clone()), cx)))
            .when(projects.len() > 4, |d| {
                d.child(
                    div()
                        .id("scope-more")
                        .px(em(0.7))
                        .py(em(0.2))
                        .text_color(c("dim"))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.more = !this.more;
                            cx.notify();
                        }))
                        .child(t("notes.scope.more")),
                )
            });
        let undo = self.undo_until.filter(|t| *t > std::time::Instant::now()).is_some() && lib.can_restore();
        let tools = div()
            .flex()
            .items_center()
            .gap(em(0.8))
            .child(div().flex_1().child(orbiterm_ui::field(Input::new(&self.search))))
            .when(undo, |d| {
                d.child(
                    div()
                        .id("restore")
                        .px(em(0.8))
                        .py(em(0.3))
                        .rounded(em(0.4))
                        .border_1()
                        .border_color(ca("accent", 0.5))
                        .text_color(c("accent"))
                        .cursor_pointer()
                        .on_click({
                            let lib = lib.clone();
                            move |_, _, _| {
                                lib.restore_note();
                            }
                        })
                        .child(format!("{} · {}", t("notes.board.deleted"), t("notes.board.undo"))),
                )
            })
            .child(
                orbiterm_ui::controls::button("board-ai", t(match orbiterm_notes::ai::mode() { orbiterm_notes::ai::Mode::Off => "notes.ai.chip.off", orbiterm_notes::ai::Mode::Read => "notes.ai.chip.read", _ => "notes.ai.chip.write" }), orbiterm_ui::controls::Look::Plain).on_click(|_, window, cx| crate::ai::open("", window, cx)),
            )
            .child(orbiterm_ui::controls::button("board-new", t("notes.board.new"), orbiterm_ui::controls::Look::Main).on_click(cx.listener(|this, _, window, cx| this.new_note(window, cx))));
        let body = orbiterm_ui::panel(t("notes.board.tag"), b.total.to_string()).flex_1().min_h_0().flex().flex_col().gap(em(0.9)).p(em(1.0)).child(tools).child(chips).child(list);
        div().size_full().p(em(1.0)).flex().flex_col().text_color(c("txt")).track_focus(&self.focus).child(body).into_any_element()
    }
}

impl NotesBoard {
    fn chip(&self, id: impl Into<ElementId>, label: String, on: bool, dir: Option<String>, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(id)
            .px(em(0.8))
            .py(em(0.2))
            .rounded_full()
            .border_1()
            .border_color(if on { c("accent") } else { crate::hair() })
            .text_color(if on { c("accent") } else { c("txt2") })
            .cursor_pointer()
            .hover(|s| s.border_color(ca("accent", 0.6)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.scope = dir.clone();
                cx.notify();
            }))
            .child(label)
    }
}
