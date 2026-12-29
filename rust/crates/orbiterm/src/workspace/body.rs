//! A tab's terminals as they are drawn, with their menus and the ways from one to the next.

use super::{STARTING, Workspace};
use super::moving::Landing;
use super::strip::several_accounts;
use super::tree::{Node, Side};
use crate::{accounts, worktrees};
use crate::head::{self, Facts};
use crate::ui::scope::cpx;
use crate::ui::{self, c, ca, menu};
use orbiterm_base::{t, tp};
use orbiterm_model::shortcuts::{Platform, Shortcuts};
use orbiterm_model::streamer;
use orbiterm_term::TerminalView;
use gpui::prelude::*;
use gpui::*;

impl Workspace {
    /// The chat's star in the list, on or off.
    pub fn star(&mut self, id: EntityId, _: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.brief(id).map(|b| b.conv_id.clone().unwrap_or_else(|| b.id.clone())) else { return };
        self.hub.update(cx, |hub, cx| {
            if let Some(item) = hub.chats.items.iter().find(|i| i.id == chat).cloned() {
                hub.edit(cx, |m| m.toggle_favorite(&item));
            }
        });
        cx.notify();
    }

    pub fn pane_menu(&mut self, id: EntityId, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let with = |key: &str, act: fn(&mut Workspace, EntityId, &mut Window, &mut Context<Workspace>)| {
            let this = this.clone();
            menu::Item::new(t(key), move |window, cx| {
                let _ = this.update(cx, |w, cx| act(w, id, window, cx));
            })
        };
        // The Mac's window keeps the terminal it was opened for; Windows' needs one to be left in it.
        let mac = cfg!(target_os = "macos");
        let split = mac || self.tabs.get(self.active).is_some_and(|t| t.panes().len() > 1);
        let away = if mac { self.own != Some(id) } else { split || self.tabs.len() > 1 };
        let items = vec![
            with("chat.pane.rename", |w, id, window, cx| w.start_rename(id, false, window, cx)),
            with("chat.pane.moveTab", |w, id, window, cx| w.pane_to_tab(id, None, window, cx)).only_if(split),
            with("chat.pane.moveWindow", |w, id, window, cx| {
                let at = w.beside_window(window, cx);
                if let Some(cargo) = w.unload_pane(id, window, cx) {
                    w.tear(cargo, at, cx);
                }
            })
            .only_if(away),
            menu::Item::Separator,
            with("chat.pane.close", Workspace::ask_close_pane),
        ];
        self.show_menu(items, at, window, cx);
    }

    pub(super) fn facts(&self, id: EntityId, focused: bool, window: &Window, cx: &App) -> Option<Facts> {
        let pane = self.pane(id)?;
        let s = pane.view.read(cx).session();
        let started = s.launch().command.and_then(|c| c.into_iter().next());
        // Asked for and not seen yet: named until it shows or a while has passed.
        let starting = started.filter(|_| pane.brief.is_none() && pane.opened.elapsed() < STARTING).map(|c| match c.as_str() {
            "codex" => "codex",
            "agy" => "antigravity",
            "cursor-agent" => "cursor",
            _ => "claude",
        });
        let width = self.drawn.iter().find(|(p, _)| *p == id).map_or(72.0, |(_, b)| b.size.width / window.rem_size());
        Some(Facts { id, session: s.name(), title: self.title(pane, cx), cwd: s.current_dir().to_string_lossy().into_owned(), brief: pane.brief.clone(), focused, starting, width, env_open: pane.env.is_some(), ended: pane.said_end || pane.deleted.is_some() })
    }

    pub(super) fn step_pane(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let panes = tab.panes();
        let now = panes.iter().position(|p| *p == tab.active).unwrap_or(0) as isize;
        self.focus_pane(panes[(now + by).rem_euclid(panes.len() as isize) as usize], window, cx);
    }

    /// The terminal beside the front one on that side: the nearest whose edge it shares.
    pub(super) fn go(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let Some(front) = self.tabs.get(self.active).map(|t| t.active) else { return };
        let Some(here) = self.drawn.iter().find(|(id, _)| *id == front).map(|(_, b)| *b) else { return };
        let gap = |b: &Bounds<Pixels>| match side {
            Side::Left => here.left() - b.right(),
            Side::Right => b.left() - here.right(),
            Side::Up => here.top() - b.bottom(),
            Side::Down => b.top() - here.bottom(),
        };
        let shares = |b: &Bounds<Pixels>| match side.axis() {
            Axis::Horizontal => here.bottom().min(b.bottom()) - here.top().max(b.top()),
            Axis::Vertical => here.right().min(b.right()) - here.left().max(b.left()),
        };
        let next = self
            .drawn
            .iter()
            .filter(|(id, b)| *id != front && gap(b) > px(-2.0) && shares(b) > px(0.0))
            .min_by(|(_, a), (_, b)| f32::from(gap(a)).total_cmp(&f32::from(gap(b))).then(f32::from(shares(b)).total_cmp(&f32::from(shares(a)))));
        if let Some(id) = next.map(|(id, _)| *id) {
            self.focus_pane(id, window, cx);
        }
    }

    pub fn show_menu(&mut self, items: Vec<menu::Item>, at: impl Into<menu::Place>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = menu::Menu::system(items, at, window, cx);
        let gone = cx.subscribe_in(&menu, window, |this, menu, _: &DismissEvent, window, cx| {
            this.menu = None;
            this.focus_back(&menu.focus_handle(cx), window, cx);
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }

    pub(super) fn terminal_menu(&mut self, view: Entity<TerminalView>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (id, this) = (view.entity_id(), cx.weak_entity());
        let on = |key: &str, act: fn(&mut TerminalView, &mut Window, &mut Context<TerminalView>)| {
            let view = view.clone();
            menu::Item::new(t(key), move |window, cx| view.update(cx, |v, cx| act(v, window, cx)))
        };
        let with = |key: &str, act: fn(&mut Workspace, EntityId, &mut Window, &mut Context<Workspace>)| {
            let this = this.clone();
            menu::Item::new(t(key), move |window, cx| {
                let _ = this.update(cx, |w, cx| act(w, id, window, cx));
            })
        };
        // Windows' shows the keys that do the same.
        let keys = Shortcuts::new(Platform::current());
        let keyed = |item: menu::Item, action: &str| if cfg!(windows) { item.keys(keys.label(&keys.combo(action))) } else { item };
        let fixed = |item: menu::Item, combo: &str| if cfg!(windows) { item.keys(combo.to_owned()) } else { item };
        let mut items = Vec::new();
        // The Mac lists Copy only with a selection. Windows always lists it: with nothing selected it is dimmed, unless an AI is in
        // front, whose own selection is then asked to copy itself.
        let (selected, ai) = (view.read(cx).selection().is_some(), view.read(cx).ai_front());
        if selected || (cfg!(windows) && ai) {
            let copy = on("chat.menu.copy", |v, _, cx| {
                if !v.copy(cx) {
                    v.copy_ai_selection();
                }
            });
            items.push(fixed(copy, "Ctrl+C"));
        } else if cfg!(windows) {
            items.push(fixed(menu::Item::off(t("chat.menu.copy").into()), "Ctrl+C"));
        }
        items.push(fixed(on("chat.menu.paste", |v, _, cx| v.paste(cx)), "Ctrl+V"));
        items.push(on("chat.menu.selectAll", |v, _, cx| v.select_all(cx)));
        items.push(menu::Item::Separator);
        items.push(keyed(on("chat.menu.find", |v, window, cx| v.open_search(window, cx)), "find"));
        // On Windows too, named for the AI that runs here (Codex's, Antigravity's).
        if cfg!(windows) && let Some(ai) = self.brief(id).map(|b| worktrees::ai_name(b).to_owned()) {
            let this = this.clone();
            let copy = menu::Item::new(tp("chat.menu.copyReply", &[("tool", &ai)]), move |window, cx| {
                let _ = this.update(cx, |w, cx| w.copy_reply(id, window, cx));
            });
            items.push(keyed(copy, "copyReply"));
        }
        items.push(keyed(on("chat.menu.clearBuffer", |v, _, cx| v.clear_buffer(cx)), "clearBuffer"));
        // Only in the Mac's menu; on Windows the splits are in the menu bar.
        if cfg!(target_os = "macos") {
            items.push(menu::Item::Separator);
            items.push(with("chat.menu.splitV", |w, id, window, cx| {
                w.focus_pane(id, window, cx);
                w.split(Axis::Horizontal, window, cx);
            }));
            items.push(with("chat.menu.splitH", |w, id, window, cx| {
                w.focus_pane(id, window, cx);
                w.split(Axis::Vertical, window, cx);
            }));
        }
        self.show_menu(items, at, window, cx);
    }

    pub(super) fn node(&self, node: &Node, many: bool, front: EntityId, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match node {
            Node::Leaf(id) => self.leaf(*id, many, front, window, cx),
            Node::Split { axis, children } => {
                let axis = *axis;
                let mut row = div().size_full().flex();
                if axis == Axis::Vertical {
                    row = row.flex_col();
                }
                for (i, (child, share)) in children.iter().enumerate() {
                    if i > 0 {
                        row = row.child(self.divider(&children[i - 1].0, child, axis, cx));
                    }
                    let mut cell = div().min_w_0().min_h_0().flex_basis(relative(0.0)).child(self.node(child, many, front, window, cx));
                    cell.style().flex_grow = Some(*share);
                    cell.style().flex_shrink = Some(1.0);
                    row = row.child(cell);
                }
                row.into_any_element()
            }
        }
    }

    /// The note under a head: about the terminal's account, else about its folder. `width`: of the window, in points.
    pub(super) fn note(session: &str, width: f32, cx: &mut App) -> Option<AnyElement> {
        accounts::note(session, width, cx).or_else(|| worktrees::note(session, width, cx))
    }

    /// A terminal, in a split with its bar over it, or a page.
    fn leaf(&self, id: EntityId, many: bool, front: EntityId, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(page) = self.tabs.iter().filter_map(|t| t.page.as_ref()).find(|p| p.view.entity_id() == id) {
            return page.view.clone().into_any_element();
        }
        let Some(pane) = self.pane(id) else { return div().into_any_element() };
        let (view, session) = (pane.view.clone(), pane.view.read(cx).name.clone());
        let this = cx.weak_entity();
        let Some(facts) = self.facts(id, id == front, window, cx) else { return div().into_any_element() };
        let bar = many.then(|| {
            let starred = head::starred(facts.brief.as_ref(), self.hub.read(cx));
            let account = accounts::mark(&session, cx).filter(|_| facts.brief.is_some() && several_accounts(self.panes.iter(), cx));
            let field = self.rename_field(id, false, cx);
            head::bar(&facts, starred, field, account, cx)
        });
        // Windows says it under the bar of its own terminal, the Mac under the window's head.
        let note = (many && cfg!(windows)).then(|| Self::note(&session, facts.width * ui::TEXT, cx)).flatten();
        let mark = self.landing.filter(|l| l.over() == Some(id)).map(landing_mark);
        // Over a terminal's own bar too, but for one of the window's own tabs on the Mac.
        let (over_bar, under_bar) = if many && !(cfg!(target_os = "macos") && self.carried.is_some_and(|(_, tab)| tab)) { (mark, None) } else { (None, mark) };
        // Where it is: with its own bar, without the window's header.
        let measured = move |this: WeakEntity<Workspace>| {
            let set = move |bounds, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |w, _| match w.drawn.iter_mut().find(|(d, _)| *d == id) {
                    Some(d) => d.1 = bounds,
                    None => w.drawn.push((id, bounds)),
                });
            };
            // With its place given: without one it would come after what is before it.
            canvas(set, |_, _, _, _| {}).absolute().inset_0()
        };
        let env = pane.env.as_ref().map(|e| div().absolute().inset_0().child(e.0.clone()));
        let reader = self.reader.as_ref().filter(|r| r.0 == id).map(|r| r.1.clone());
        let badge = self.badge.as_ref().filter(|b| b.0 == id).map(|b| b.1.clone());
        let body = div()
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .capture_any_mouse_down(cx.listener(move |this, _, _, cx| this.clicked(id, cx)))
            // Without the keys it dims a little.
            .child(div().size_full().when(id != front && cfg!(windows), |d| d.opacity(0.7)).child(view))
            .when(id != front && !cfg!(windows), |d| d.child(div().absolute().inset_0().bg(ca("code-bg", 0.3))))
            .children((!many).then(|| measured(this.clone())))
            // What a terminal shows can't be swapped for made-up text: it goes on under this.
            .when(streamer::on(), |d| d.child(div().absolute().inset_0().bg(c("surface"))))
            .children(env)
            .children(reader)
            .children(badge.map(badge_drawn))
            .children(under_bar);
        div()
            // The buttons of its bar have the same names in every pane.
            .id(("pane", id))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .children(many.then(|| measured(this)))
            .children(bar)
            .children(note)
            .child(body)
            .children(over_bar)
            .into_any_element()
    }
}

/// What is selected, or was copied, in the corner of its terminal.
fn badge_drawn(text: SharedString) -> Div {
    let badge = div().absolute().right(cpx(10.0)).bottom(cpx(6.0)).font_family(ui::sysmono()).text_size(cpx(10.5)).text_color(c("accent")).bg(black().opacity(0.55));
    if cfg!(windows) {
        let letters = ui::shape::spaced(&text, 0.06, cpx(10.5));
        badge.px(cpx(7.0)).py(cpx(2.0)).rounded(cpx(3.0)).border(cpx(1.0)).border_color(ca("accent", 0.45)).font_weight(FontWeight::BOLD).child(letters)
    } else {
        badge.px(cpx(2.0)).font_weight(FontWeight::SEMIBOLD).child(text)
    }
}

/// The frame over the place what is dragged would take.
pub(super) fn landing_frame() -> Div {
    div().absolute().rounded(cpx(6.0)).border(cpx(2.0)).border_color(ca("accent", 0.9)).bg(ca("accent", 0.2))
}

/// Where what is dragged over a terminal would land in it.
fn landing_mark(landing: Landing) -> Div {
    let half = relative(0.5);
    let z = landing_frame();
    match landing {
        Landing::Beside(_, Side::Left) => z.left_0().top_0().h_full().w(half),
        Landing::Beside(_, Side::Right) => z.right_0().top_0().h_full().w(half),
        Landing::Beside(_, Side::Up) => z.top_0().left_0().w_full().h(half),
        Landing::Beside(_, Side::Down) => z.bottom_0().left_0().w_full().h(half),
        _ => z.inset_0(),
    }
}
