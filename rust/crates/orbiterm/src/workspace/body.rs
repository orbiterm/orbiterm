//! A tab's terminals as they are drawn, with their menus and the ways from one to the next.

use super::{STARTING, Tab, Workspace};
use super::moving::Landing;
use super::strip::several_accounts;
use super::tree::{Node, Side};
use crate::{accounts, desk, look, native, worktrees};
use crate::head::{self, Facts};
use crate::ui::scope::cpx;
use crate::ui::{self, c, ca, menu};
use crate::ui::backdrop::BackdropExt;
use orbiterm_base::{t, tp};
use orbiterm_model::shortcuts::{Platform, Shortcuts};
use orbiterm_model::streamer;
use orbiterm_term::TerminalView;
use gpui::prelude::*;
use gpui::*;

impl Workspace {
    /// The chat's star in the list, on or off. A terminal without an AI is no chat: the system's beep says so.
    pub fn star(&mut self, id: EntityId, _: &mut Window, cx: &mut Context<Self>) {
        let mut done = false;
        if let Some((chat, conv)) = self.brief(id).map(|b| (b.id.clone(), b.conv_id.clone())) {
            self.hub.update(cx, |hub, cx| hub.edit(cx, |m| done = m.toggle_star(&chat, conv.as_deref())));
        }
        if !done {
            native::beep();
        }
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
        Some(Facts { id, session: s.name(), title: self.title(pane, cx), cwd: s.current_dir().to_string_lossy().into_owned(), opened: s.cwd().to_string_lossy().into_owned(), brief: pane.brief.clone(), focused, starting, width, env_open: pane.env_shown().is_some(), ended: pane.said_end || pane.deleted.is_some() })
    }

    /// The next terminal of the tab, or the one before. The Mac goes on to the next window when there is only one, and from the dashboard.
    pub(super) fn step_pane(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(target_os = "macos") {
            self.whole(cx);
        }
        let panes = if self.apart() { Vec::new() } else { self.tabs.get(self.active).map(Tab::panes).unwrap_or_default() };
        if panes.len() < 2 {
            // Under a layout that keeps the terminals here, the next one is the next of its list.
            if self.docked {
                window.dispatch_action(if by > 0 { Box::new(orbiterm_ui_layouts::NextAgent) } else { Box::new(orbiterm_ui_layouts::PreviousAgent) }, cx);
            } else if cfg!(target_os = "macos") {
                desk::next_window(by, cx);
            }
            return;
        }
        let now = panes.iter().position(|p| *p == self.tabs[self.active].active).unwrap_or(0) as isize;
        self.focus_pane(panes[(now + by).rem_euclid(panes.len() as isize) as usize], window, cx);
    }

    /// The terminal that way from the front one, by their middles: the one straight across before one off to the side. The Mac goes on
    /// to the window that way when there is none.
    pub(super) fn go(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(target_os = "macos") {
            self.whole(cx);
        }
        let tab = self.tabs.get(self.active).filter(|_| !self.apart());
        let next = tab.zip(self.area()).and_then(|(tab, area)| {
            let places = tab.root.places(area);
            let here = places.iter().find(|(id, _)| *id == tab.active)?.1.center();
            let others = places.iter().filter(|(id, _)| *id != tab.active);
            others.filter_map(|(id, b)| Some((side.far(here, b.center(), 10.0)?, *id))).min_by(|a, b| a.0.total_cmp(&b.0))
        });
        match next {
            Some((_, id)) => self.focus_pane(id, window, cx),
            None if cfg!(target_os = "macos") => desk::window_beside(side, cx),
            None => {}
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
        if cfg!(windows) && let Some(ai) = self.brief(id).filter(|b| head::copies_reply(b)).map(|b| worktrees::ai_name(b).to_owned()) {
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
                        row = row.child(self.divider(&children[i - 1].0, child, axis));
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
        let bar = if self.docked { None } else { many.then_some(()) }.map(|()| {
            let starred = head::starred(facts.brief.as_ref(), self.hub.read(cx));
            let account = accounts::mark(&session, cx).filter(|_| facts.brief.is_some() && several_accounts(self.panes.iter(), cx));
            let field = self.rename_field(id, false, cx);
            head::bar(&facts, starred, field, account, cx).into_any_element()
        });
        let bar = bar.or_else(|| self.docked.then(|| self.dock_bar(&facts, !many, cx).into_any_element()));
        // Windows says it under the bar of its own terminal, the Mac under the window's head.
        let note = (many && cfg!(windows)).then(|| Self::note(&session, facts.width * ui::TEXT, cx)).flatten();
        let mark = self.landing.filter(|l| l.over() == Some(id)).map(|l| match landing_mark(l) {
            // For a window dragged over this one it comes softly.
            mark if !cx.has_active_drag() => mark
                .with_animation("landing", Animation::new(std::time::Duration::from_millis(150)).with_easing(ui::ease::ease_out), |d, k| d.opacity(k))
                .into_any_element(),
            mark => mark.into_any_element(),
        });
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
        let env = pane.env_shown().filter(|_| cfg!(windows)).map(|e| div().absolute().inset_0().child(e.clone()));
        let reader = self.reader.as_ref().filter(|r| r.0 == id).map(|r| r.1.clone());
        let badge = self.badge.as_ref().filter(|b| cfg!(windows) && b.0 == id).map(|b| b.1.clone());
        let body = div()
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .capture_any_mouse_down(cx.listener(move |this, _, _, cx| this.clicked(id, cx)))
            // Without the keys it dims a little.
            .child(div().size_full().when(id != front, |d| d.opacity(0.7)).child(view))
            .children((!many).then(|| measured(this.clone())))
            .when(streamer::on() && cfg!(windows), |d| d.child(frosted().inset_0()))
            .children(env)
            .children(reader)
            .children(badge.map(badge_drawn))
            .children(under_bar);
        let pane = div()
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
            .children(over_bar);
        if self.docked { orbiterm_ui_layouts::pane::frame(pane) } else { pane }.into_any_element()
    }
}

impl Workspace {
    /// The line under the terminals: with split panes of the one with the keys (`front`) when an AI is in it, else of the one the head
    /// tells of (`told`), on the Mac with the calls of every AI in the window.
    pub(super) fn foot(&self, front: &Facts, told: &Facts, split: bool, cx: &App) -> Div {
        let hub = self.hub.read(cx);
        let above = head::status_color(told.status());
        if cfg!(windows) || (split && front.brief.is_some()) {
            return head::foot(front, above, front.brief.iter().flat_map(|b| hub.calls_of(&b.id)));
        }
        let mut calls: Vec<_> = self.panes.iter().filter_map(|p| p.brief.as_ref()).flat_map(|b| hub.calls_of(&b.id)).collect();
        calls.sort_by(|a, b| a.0.total_cmp(&b.0));
        let last = calls.len().saturating_sub(9);
        head::foot(told, above, calls.into_iter().skip(last))
    }

    /// The terminals of the tab in front, or its page, with what lies over all of them. `above`: how much lies between them and the
    /// window's head.
    pub(super) fn stage(&self, shown: &[EntityId], above: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let body = match self.tabs.get(self.active) {
            Some(tab) if tab.maximized => self.node(&Node::Leaf(tab.active), shown.len() > 1, tab.active, window, cx),
            Some(tab) => self.node(&tab.root, shown.len() > 1, tab.active, window, cx),
            None => div().into_any_element(),
        };
        let stage = div().relative().size_full().child(body);
        let Some(front) = self.front().filter(|_| cfg!(target_os = "macos")) else { return stage };
        // The env files follow the text size setting; the window with the terminals doesn't.
        let env = front.env_shown().cloned().map(|env| ui::scope::at(look::ui_scale(), move |_, _| env));
        stage
            .when(streamer::on(), |d| d.child(frosted().left_0().right_0().bottom_0().top(px(-above))))
            .children(env.map(|env| div().absolute().inset_0().child(env)))
            .children(self.badge.as_ref().map(|b| badge_drawn(b.1.clone())))
    }
}

/// Streamer mode: what terminals and their tabs show can't be swapped for made-up text, so it goes on behind frosted glass. The Mac's is
/// its `hudWindow` material (its blur, saturation and tint), Windows' the page's `backdrop-filter`.
pub(super) fn frosted() -> Div {
    let glass = if cfg!(windows) {
        div().size_full().bg(ca("code-bg", 0.45)).backdrop(16.0, 1.2, px(0.0))
    } else {
        div().size_full().bg(rgba(0x28282866)).backdrop(30.0, 1.6, px(0.0))
    };
    div().absolute().child(glass)
}

/// What is selected, or was copied: on the Mac in the corner of the window's terminals, on Windows in that of its own.
pub(super) fn badge_drawn(text: SharedString) -> Div {
    let badge = div().absolute().right(cpx(10.0)).bottom(cpx(6.0)).font_family(ui::sysmono()).text_size(cpx(10.5)).text_color(c("accent")).bg(black().opacity(0.55));
    if cfg!(windows) {
        let letters = ui::shape::spaced(&text, 0.06);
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
