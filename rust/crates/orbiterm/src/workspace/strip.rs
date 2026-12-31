//! The row of tabs, their names and menus.

use super::{HOME, Pane, Tab, Workspace, WorkspaceEvent};
use super::chips::{Chip, GAP, NARROWEST};
use super::ghost;
use super::moving::{Landing, TabDrag};
use crate::{accounts, desk, head, native};
use crate::ui::scope::{self, cpx};
use crate::ui::{self, c, ca, fmt, menu};
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_engine::view::SessionBrief;
use orbiterm_model::streamer;
use gpui::prelude::*;
use gpui::*;
use std::cell::RefCell;
use std::rc::Rc;

/// A tab's tooltip, and what a screen reader says of it. The Mac's tells only what a chat at work or waiting does, Windows' all of it.
fn said_of(title: &str, status: &str, brief: Option<&SessionBrief>, panes: usize, starred: bool, account: Option<&str>) -> (String, String) {
    let state = |busy: &str, waiting: &str| match status {
        "busy" => Some(t(busy)),
        "waiting" => Some(t(waiting)),
        _ => None,
    };
    let doing = state("tabs.working", "tabs.needsYou");
    let tip = if cfg!(windows) {
        let counts = brief.map(|b| tp("tabs.counts", &[("tools", &b.tools.to_string()), ("web", &b.web.to_string()), ("errors", &b.errors.to_string())]));
        let several = (panes > 1).then(|| tp("tabs.panes", &[("count", &panes.to_string())]));
        [Some(title.to_owned()), doing, counts, several, account.map(str::to_owned)].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
    } else {
        doing.unwrap_or_default()
    };
    let spoken = [Some(title.to_owned()), state("tabs.a11y.working", "tabs.a11y.needsYou"), starred.then(|| t("tabs.a11y.favorite"))].into_iter().flatten().collect::<Vec<_>>().join(", ");
    (tip, spoken)
}

pub(super) fn chat_name(b: &SessionBrief) -> String {
    if b.title.is_empty() { b.name.clone() } else { b.title.clone() }
}

/// A terminal's name, or a made-up one in streamer mode.
fn shown(pane: &Pane, title: String) -> String {
    if !streamer::on() {
        return title;
    }
    streamer::fake(if pane.brief.is_some() || (cfg!(windows) && pane.named.is_some()) { "title" } else { "project" }, &title)
}

/// Whether these terminals' AIs use more than one Claude account: else nothing says which.
pub(super) fn several_accounts<'a>(mut panes: impl Iterator<Item = &'a Pane>, cx: &App) -> bool {
    let mut first = None;
    panes.any(|p| match p.brief.as_ref().and_then(|_| accounts::mark(&p.view.read(cx).name, cx)) {
        Some(a) => *first.get_or_insert_with(|| a.id.clone()) != a.id,
        None => false,
    })
}

/// The Mac's room between the window's head and the row of tabs.
pub(super) const ABOVE: f32 = 4.0;

impl Workspace {
    /// Types a name for a terminal, on its tab or on its bar. Empty goes back to the automatic one.
    pub fn start_rename(&mut self, id: EntityId, on_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.pane(id) else { return };
        // As it is shown there: in streamer mode the made-up one.
        let tab = self.tabs.iter().find(|t| on_tab && t.panes().contains(&id));
        let title = tab.and_then(|t| self.tab_title(t, cx)).map_or_else(|| shown(pane, self.title(pane, cx)), String::from);
        let field = cx.new(|cx| InputState::new(window, cx));
        field.update(cx, |f, cx| {
            // Set as typing sets it: a default value isn't in the field before it is drawn.
            f.set_value(title.clone(), window, cx);
            f.focus(window, cx);
            f.select_all(window, cx);
        });
        // What it held before the key: the Enter itself can empty a field that is all selected.
        let last = Rc::new(RefCell::new(title.clone()));
        let watch = cx.subscribe_in(&field, window, move |this, field, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                *last.borrow_mut() = field.read(cx).value().to_string();
            } else if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) && this.rename.take().is_some() {
                let mut typed = last.borrow().trim().to_owned();
                if cfg!(windows) {
                    typed = typed.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect();
                }
                // A click elsewhere keeps it on the Mac and drops it on Windows.
                let keep = !cfg!(windows) || matches!(event, InputEvent::PressEnter { .. });
                if keep
                    && typed != title
                    && let Some(p) = this.pane_mut(id)
                {
                    p.named = (!typed.is_empty()).then_some(typed);
                    cx.emit(WorkspaceEvent::Changed);
                }
                this.focus_back(&field.focus_handle(cx), window, cx);
                cx.notify();
            }
        });
        self.rename = Some((id, on_tab, field, watch));
        cx.notify();
    }

    pub(super) fn rename_field(&self, id: EntityId, on_tab: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, _, field, _) = self.rename.as_ref().filter(|r| r.0 == id && r.1 == on_tab)?;
        let field = field.clone();
        Some(
            div()
                .id("rename")
                .w_full()
                .min_w_0()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.rename = None;
                        this.focus_front(window, cx);
                        cx.notify();
                    }
                }))
                .aria_label(SharedString::from(t("tabs.tabName")))
                .child(Input::new(&field))
                .into_any_element(),
        )
    }

    /// A chat got a new name in the list: a name typed by hand for its terminal gives way to it.
    pub fn chat_renamed(&mut self, chat: &str, cx: &mut Context<Self>) {
        for p in self.panes.iter_mut().chain(&mut self.parked) {
            if p.brief.as_ref().is_some_and(|b| b.id == chat || b.conv_id.as_deref() == Some(chat)) {
                p.named = None;
            }
        }
        cx.emit(WorkspaceEvent::Changed);
        cx.notify();
    }

    /// The terminal the window's head tells of: on Windows the one with the keys; on the Mac the one the window was opened for, whatever
    /// is in front, or one with an AI while that one has none.
    pub(super) fn headed(&self) -> Option<&Pane> {
        if cfg!(windows) {
            return self.front();
        }
        let own = self.own.and_then(|own| self.pane(own)).or_else(|| self.front())?;
        let other = || self.tabs.iter().flat_map(Tab::panes).filter_map(|id| self.pane(id)).find(|p| p.brief.is_some());
        if own.brief.is_some() || own.said_end { Some(own) } else { other().or(Some(own)) }
    }

    /// What that one does.
    pub fn head_status(&self) -> &'static str {
        let Some(p) = self.headed() else { return "ended" };
        if p.said_end || p.deleted.is_some() {
            return "ended";
        }
        match p.brief.as_ref().map(|b| b.status.as_str()) {
            Some("busy" | "waiting") => "busy",
            Some("idle") => "idle",
            Some(_) => "ended",
            None => "terminal",
        }
    }

    /// What the window is called: as its head says. A name typed for a tab is not the Mac's window's.
    pub fn window_title(&self, cx: &App) -> String {
        let Some(pane) = self.headed() else { return "Orbiterm".into() };
        let title = match &pane.brief {
            _ if cfg!(windows) => self.title(pane, cx),
            Some(b) => chat_name(b),
            None => self.given_title(pane, cx),
        };
        self.named_window(pane, title, cx)
    }

    /// The Mac names a window by its conversation, Windows puts the project before it.
    pub(super) fn window_name(&self, pane: &Pane, cx: &App) -> String {
        self.named_window(pane, self.title(pane, cx), cx)
    }

    fn named_window(&self, pane: &Pane, title: String, cx: &App) -> String {
        let on = streamer::on();
        let title = if on { streamer::fake("title", &title) } else { title };
        if !cfg!(windows) {
            return title;
        }
        let dir = pane.view.read(cx).session().launch().cwd;
        let project = if on { streamer::project(&dir.to_string_lossy()) } else { dir.file_name().unwrap_or_default().to_string_lossy().into_owned() };
        if project.is_empty() || project == title { title } else { format!("{project} · {title}") }
    }

    /// The next tab, or the one before. The Mac goes on to the next window from a window with one tab and from the dashboard.
    pub(super) fn step_tab(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(target_os = "macos") && (self.dashboard || self.tabs.len() < 2) {
            desk::next_window(by, cx);
        } else if !self.tabs.is_empty() {
            let n = self.tabs.len() as isize;
            self.select((self.active as isize + by).rem_euclid(n) as usize, window, cx);
        }
    }

    /// The keys that move the tab in front one place. At the end of the row Windows beeps.
    pub(super) fn move_front_tab(&mut self, by: isize, cx: &mut Context<Self>) {
        match self.active.checked_add_signed(by).filter(|to| *to < self.tabs.len()) {
            Some(to) => self.move_tab(self.active, to, cx),
            None if cfg!(windows) => native::beep(),
            None => {}
        }
    }

    pub(super) fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let home = |i: usize| self.tabs.get(i).is_some_and(|t| t.page.as_ref().is_some_and(|p| p.key == HOME));
        if from == to || from >= self.tabs.len() || to >= self.tabs.len() || home(from) || home(to) {
            return;
        }
        let front = self.tabs[self.active].active;
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = self.tabs.iter().position(|t| t.active == front).unwrap_or(0);
        cx.emit(WorkspaceEvent::Changed);
        cx.notify();
    }

    fn tab_menu(&mut self, i: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        // Tabs may come and go while the menu is open: this one is known by a terminal in it.
        let Some(inside) = self.tabs.get(i).map(|t| t.active) else { return };
        let with = |key: &str, act: fn(&mut Workspace, usize, &mut Window, &mut Context<Workspace>)| {
            let this = this.clone();
            menu::Item::new(t(key), move |window, cx| {
                let _ = this.update(cx, |w, cx| {
                    if let Some(i) = w.tabs.iter().position(|t| t.panes().contains(&inside)) {
                        act(w, i, window, cx);
                    }
                });
            })
        };
        let mut items = Vec::new();
        if self.tabs.get(i).is_some_and(|t| t.page.is_none()) {
            items.push(with("chat.tab.rename", |w, i, window, cx| {
                if let Some(id) = w.tabs.get(i).and_then(Tab::named_by) {
                    w.start_rename(id, true, window, cx);
                }
            }));
        }
        items.push(with("chat.tab.newRight", |w, i, window, cx| {
            w.select(i, window, cx);
            w.new_tab(true, window, cx);
        }));
        items.push(with("chat.tab.moveWindow", |w, i, window, cx| w.tab_to_window(i, window, cx)).only_if(self.can_leave(i, cx)));
        items.push(menu::Item::Separator);
        items.push(with("chat.tab.close", |w, i, window, cx| w.close_tab_by(i, true, window, cx)));
        let others = with("chat.tab.closeOthers", |w, i, window, cx| {
            // The tab that stays is the one shown afterwards.
            w.select(i, window, cx);
            let others = (0..w.tabs.len()).filter(|o| *o != i && w.tabs[*o].page.as_ref().is_none_or(|p| p.key != HOME)).collect();
            w.ask_close_tabs(others, "chat.closeOthers.title", "chat.runsStopsMany", "chat.closeTabs.ok", window, cx);
        });
        items.push(others.only_if(self.tabs.len() > 1));
        self.show_menu(items, at, window, cx);
    }

    /// A terminal's name on its tab: the one typed by hand, the chat's, else its folder.
    pub(super) fn title(&self, pane: &Pane, cx: &App) -> String {
        pane.named.clone().unwrap_or_else(|| self.given_title(pane, cx))
    }

    /// The same without the one typed by hand.
    fn given_title(&self, pane: &Pane, cx: &App) -> String {
        // A chat without a title has its own name in the terminal the Mac's window was opened for, and Claude's on Windows; else the
        // folder names it.
        let own = cfg!(target_os = "macos") && self.own == Some(pane.view.entity_id());
        let chat = pane.brief.as_ref().map(|b| if own || (cfg!(windows) && !b.id.starts_with("ai:")) { chat_name(b) } else { b.title.clone() });
        if let Some(name) = chat.filter(|n| !n.is_empty()) {
            return name;
        }
        if let Some(called) = &pane.called {
            return called.clone();
        }
        // The folder it was opened in; on the Mac, a terminal beside the window's own is named by the one it is in now.
        let session = pane.view.read(cx).session();
        let dir = if cfg!(target_os = "macos") && self.own != Some(pane.view.entity_id()) { session.current_dir() } else { session.cwd() };
        dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into_owned())
    }

    /// Every tab by its name: the » at the end of a row they don't fit in.
    fn all_tabs(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let items = (0..self.tabs.len()).filter_map(|i| {
            let (this, inside) = (this.clone(), self.tabs[i].active);
            let title = self.tab_title(&self.tabs[i], cx)?;
            // Windows' numbers are those of its keys, Ctrl+1 to 9.
            let label = if cfg!(windows) { format!("{}{}", if i < 9 { format!("{}  ", i + 1) } else { String::new() }, fmt::clip(&title, 60)) } else { format!("{}  {title}", i + 1) };
            Some(menu::Item::choice(label, "", i == self.active, move |window, cx| {
                let _ = this.update(cx, |w, cx| {
                    if let Some(i) = w.tabs.iter().position(|t| t.active == inside) {
                        w.select(i, window, cx);
                    }
                });
            }))
        });
        let items = items.collect();
        self.show_menu(items, at, window, cx);
    }

    fn tab_title(&self, tab: &Tab, cx: &App) -> Option<SharedString> {
        if let Some(page) = &tab.page {
            return Some(page.title(cx));
        }
        let by = self.pane(tab.named_by()?)?;
        // In a split the pane's own bar says who gave it its work.
        let name = |pane: &Pane, name: String| Some(if tab.panes().len() > 1 { name } else { Self::with_giver(pane, name) }.into());
        if cfg!(windows) {
            return name(by, shown(by, self.title(by, cx)));
        }
        if let Some(named) = &by.named {
            return name(by, named.clone());
        }
        // The Mac's window's own terminal names its tab as the window is named, then the tab's chat does, then the first one's folder.
        if self.own.is_some_and(|own| tab.panes().contains(&own)) {
            return Some(self.window_title(cx).into());
        }
        let pane = self.told(tab).filter(|p| p.brief.is_some()).unwrap_or(by);
        name(pane, shown(pane, self.given_title(pane, cx)))
    }

    /// The terminal a tab tells of: the one in front in it; on the Mac one with an AI while that one has none.
    fn told(&self, tab: &Tab) -> Option<&Pane> {
        let front = self.pane(tab.active)?;
        let other = || tab.panes().iter().filter_map(|id| self.pane(*id)).find(|p| p.brief.is_some());
        if cfg!(windows) || front.brief.is_some() { Some(front) } else { other().or(Some(front)) }
    }

    /// Where the line in the bar goes that shows where a dragged tab, terminal or window would come.
    fn mark_at(&self) -> Option<Pixels> {
        let Some(Landing::Tabs(slot)) = self.landing else { return None };
        let (bar, seen) = (self.strip_at.get(), self.strip.bounds());
        // In the middle of the gap between two.
        let middle = match slot.filter(|i| *i < self.tabs.len()) {
            Some(i) => self.strip.bounds_for_item(i)?.left() - cpx(GAP / 2.0),
            None => self.strip.bounds_for_item(self.tabs.len().checked_sub(1)?)?.right() + cpx(GAP / 2.0),
        };
        let (from, to) = (seen.left() + cpx(1.5), seen.right() - cpx(1.5));
        Some((middle + self.strip.offset().x).min(to).max(from) - cpx(1.5) - bar.left())
    }

    /// How high the row of tabs is on the Mac: higher once a tab has an AI's figures to show.
    pub(super) fn strip_high(&self) -> f32 {
        if self.tabs.iter().filter_map(|t| self.told(t)).any(|p| p.brief.is_some()) { 36.0 } else { 24.0 }
    }

    /// The row of tabs, as wide as the window lets it be. They share it evenly until each is as narrow as it gets; then it scrolls, and a
    /// » at its end lists them all.
    pub(super) fn tab_strip(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let windows = cfg!(windows);
        let (n, wide) = (self.tabs.len() as f32, f32::from(window.viewport_size().width) / scope::zoom() - if windows { 12.0 } else { 24.0 });
        let crowded = n * NARROWEST + (n - 1.0) * GAP > wide;
        let each = if crowded { NARROWEST } else { (wide - GAP * (n - 1.0)) / n };
        let high = if windows { 24.0 } else { self.strip_high() };
        let several = several_accounts(self.tabs.iter().filter_map(|t| self.told(t)), cx);
        let tabs: Vec<_> = self.tabs.iter().enumerate().filter_map(|(i, tab)| self.tab(i, tab, (each, high), several, cx)).collect();
        let (strip, strip_at, front) = (self.strip.clone(), self.strip_at.clone(), self.active);
        // Before the tabs, whose place it may still change: when the window gets another width the one in front stays in sight.
        let place = canvas(
            move |bounds, _, _| {
                if strip_at.replace(bounds).size.width != bounds.size.width {
                    strip.scroll_to_item(front);
                }
            },
            |_, _, _, _| {},
        );
        let mut row = div().id("tabs").flex().flex_1().min_w_0().h_full().gap(cpx(GAP)).overflow_x_scroll().scroll_bar(orbiterm_ui::scroll::NONE).track_scroll(&self.strip).children(tabs);
        // Up and down move it as well (Panes.swift's scrollWheel, tabs.js).
        row.style().restrict_scroll_to_axis = Some(false);
        div()
            .flex()
            .flex_none()
            .items_center()
            .font_family(ui::sysmono())
            .map(|d| if windows { d.h(cpx(30.0)).px(cpx(6.0)).py(cpx(3.0)).bg(ui::down(ca("accent", 0.08), ca("accent", 0.0))) } else { d.h(cpx(high)).mt(cpx(ABOVE)).ml(cpx(14.0)).mr(cpx(10.0)) })
            .child(
                div()
                    .relative()
                    .flex()
                    .size_full()
                    .items_center()
                    .child(place.absolute().size_full())
                    .child(row)
                    // The place what is dragged here would take.
                    .children(self.mark_at().map(|x| div().absolute().top_0().left(x).w(cpx(3.0)).h_full().bg(ca("accent", 0.9)).when(windows, |d| d.rounded(cpx(1.5)))))
                    .when(crowded, |d| d.child(Self::all_button(cx))),
            )
    }

    fn all_button(cx: &mut Context<Self>) -> Stateful<Div> {
        let place = menu::ButtonPlace::default();
        div()
            .id("all-tabs")
            .relative()
            .child(place.mark())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .map(|d| if cfg!(windows) { d.ml(cpx(GAP)).size(cpx(22.0)).cursor_pointer().hover(|s| s.text_color(c("hi"))) } else { d.ml(cpx(2.0)).mr(cpx(2.0)).size(cpx(20.0)) })
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(cpx(14.0))
            .text_color(c("accent-soft"))
            .aria_label(SharedString::from(t("tabs.allTabs")))
            .tooltip(ui::tip(t("tabs.allTabs")))
            // Over the button on the Mac, under it on Windows.
            .on_click(cx.listener(move |this, _, window, cx| this.all_tabs(if cfg!(windows) { place.below(px(2.0)) } else { place.bounds().origin }, window, cx)))
            .child("\u{bb}")
    }

    /// One tab, so wide and high; none for one whose terminal is gone. `several`: the tabs use more than one Claude account.
    fn tab(&self, i: usize, tab: &Tab, (wide, high): (f32, f32), several: bool, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let title = self.tab_title(tab, cx)?;
        let pane = self.told(tab);
        let brief = pane.and_then(|p| p.brief.as_ref());
        let account = pane.filter(|_| several && brief.is_some()).and_then(|p| accounts::mark(&p.view.read(cx).name, cx));
        let starred = head::starred(brief, self.hub.read(cx));
        let ended = self.pane(tab.active).is_some_and(|p| p.said_end || p.deleted.is_some());
        let label = account.as_ref().map(|a| tp("tabs.claudeAccount", &[("label", &a.label)]));
        let (tip, spoken) = said_of(&title, brief.map_or("", |b| &b.status), brief, tab.panes().len(), starred, label.as_deref());
        let (inside, named_by) = (tab.active, tab.named_by());
        let told = pane.map(|p| p.view.entity_id());
        let field = named_by.and_then(|id| self.rename_field(id, true, cx));
        let star = cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            if let Some(id) = told {
                this.star(id, window, cx);
            }
        });
        let close = cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            this.close_tab_by(i, false, window, cx);
        });
        let chip = Chip { place: i, title: title.clone(), front: i == self.active, ended, brief, starred, account, wide, high }.draw(field, Box::new(star), Box::new(close));
        Some(
            div()
                .id(("tab", i))
                .group("tab")
                .flex_none()
                .w(cpx(wide))
                .h(cpx(high))
                .when(!tip.is_empty(), |d| d.tooltip(ui::tip(tip)))
                .aria_label(SharedString::from(spoken))
                .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                    this.select(i, window, cx);
                    if ev.click_count() == 2
                        && let Some(id) = named_by
                    {
                        this.start_rename(id, true, window, cx);
                    }
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.tab_menu(i, ev.position, window, cx)))
                .on_drag(TabDrag(inside, title), |_, _, _, cx| ghost::dragged(cx))
                .drag_slop(ghost::SLOP)
                .child(chip),
        )
    }
}
