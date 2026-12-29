//! The row of tabs, their names and menus.

use super::{HOME, Pane, Tab, Workspace, WorkspaceEvent};
use super::ghost;
use super::moving::{Landing, TabDrag};
use crate::{accounts, head};
use crate::ui::{self, c, ca, em, fmt, icon, icons, menu, one_line};
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_engine::view::SessionBrief;
use orbiterm_model::streamer;
use gpui::prelude::*;
use gpui::*;

/// A tab's tooltip, and what a screen reader says of it. Windows' tooltip counts what its chat did too.
fn said_of(title: &str, status: &str, brief: Option<&SessionBrief>, panes: usize, starred: bool) -> (String, String) {
    let state = |busy: &str, waiting: &str| match status {
        "busy" => Some(t(busy)),
        "waiting" => Some(t(waiting)),
        _ => None,
    };
    let counts = brief.filter(|_| cfg!(windows)).map(|b| {
        tp("tabs.counts", &[("tools", &b.tools.to_string()), ("web", &b.web.to_string()), ("errors", &b.errors.to_string())])
    });
    let several = (cfg!(windows) && panes > 1).then(|| tp("tabs.panes", &[("count", &panes.to_string())]));
    let tip = [Some(title.to_owned()), state("tabs.working", "tabs.needsYou"), counts, several].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
    let spoken = [Some(title.to_owned()), state("tabs.a11y.working", "tabs.a11y.needsYou"), starred.then(|| t("tabs.a11y.favorite"))].into_iter().flatten().collect::<Vec<_>>().join(", ");
    (tip, spoken)
}

pub(super) fn chat_name(b: &SessionBrief) -> String {
    if b.title.is_empty() { b.name.clone() } else { b.title.clone() }
}

/// The narrowest a tab gets, in ems.
const NARROWEST: f32 = 9.5;

impl Workspace {
    /// Types a name for a terminal, on its tab or on its bar. Empty goes back to the automatic one.
    pub fn start_rename(&mut self, id: EntityId, on_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.pane(id) else { return };
        let title = self.title(pane, cx);
        let field = cx.new(|cx| InputState::new(window, cx).default_value(title.clone()));
        field.update(cx, |f, cx| {
            f.focus(window, cx);
            f.select_all(window, cx);
        });
        let watch = cx.subscribe_in(&field, window, move |this, field, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) && this.rename.take().is_some() {
                let typed = field.read(cx).value().trim().to_owned();
                if typed != title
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

    /// What the window in front is called.
    pub fn front_title(&self, cx: &App) -> String {
        self.front().map_or_else(|| "Orbiterm".into(), |p| self.window_name(p, cx))
    }

    /// The Mac names a window by its conversation, Windows puts the project before it.
    pub(super) fn window_name(&self, pane: &Pane, cx: &App) -> String {
        let (on, title) = (streamer::on(), self.title(pane, cx));
        let title = if on { streamer::fake("title", &title) } else { title };
        if !cfg!(windows) {
            return title;
        }
        let dir = pane.view.read(cx).session().launch().cwd;
        let project = if on { streamer::project(&dir.to_string_lossy()) } else { dir.file_name().unwrap_or_default().to_string_lossy().into_owned() };
        if project.is_empty() || project == title { title } else { format!("{project} · {title}") }
    }

    pub(super) fn step_tab(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            let n = self.tabs.len() as isize;
            self.select((self.active as isize + by).rem_euclid(n) as usize, window, cx);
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
                if let Some(id) = w.tabs.get(i).and_then(|t| t.panes().first().copied()) {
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
        let view = pane.view.read(cx);
        if let Some(named) = &pane.named {
            return named.clone();
        }
        if let Some(b) = &pane.brief {
            return chat_name(b);
        }
        if let Some(called) = &pane.called {
            return called.clone();
        }
        // The folder it was opened in; on the Mac, a terminal beside the window's own is named by the one it is in now.
        let session = view.session();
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
        // A name typed for the tab stays with its first terminal, whichever is in front.
        if let Some(named) = tab.panes().first().and_then(|id| self.pane(*id)?.named.clone()) {
            return Some(named.into());
        }
        let pane = self.pane(tab.active)?;
        let title = self.title(pane, cx);
        Some(if !streamer::on() { title.into() } else { streamer::fake(if pane.brief.is_some() { "title" } else { "project" }, &title).into() })
    }

    /// Where the line in the bar goes that shows where a dragged tab, terminal or window would come.
    fn mark_at(&self) -> Option<Pixels> {
        let Some(Landing::Tabs(slot)) = self.landing else { return None };
        let bar = self.strip_at.get();
        let edge = match slot.filter(|i| *i < self.tabs.len()) {
            Some(i) => self.strip.bounds_for_item(i)?.left(),
            None => self.strip.bounds_for_item(self.tabs.len().checked_sub(1)?)?.right(),
        };
        Some((edge + self.strip.offset().x - bar.left() - px(1.5)).clamp(px(0.0), (bar.size.width - px(3.0)).max(px(0.0))))
    }

    pub(super) fn tab_strip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        const WIDEST: f32 = 22.0;
        const HOME_TAB: f32 = 11.0;
        let many = self.tabs.iter().filter(|t| t.page.as_ref().is_none_or(|p| p.key != HOME)).count();
        let room = self.strip_width - 2.6 - if many < self.tabs.len() { HOME_TAB } else { 0.0 };
        let crowded = many as f32 * NARROWEST > room;
        let each = ((room - if crowded { 2.0 } else { 0.0 }) / many.max(1) as f32).clamp(NARROWEST, WIDEST);
        let tabs: Vec<_> = self.tabs.iter().enumerate().filter_map(|(i, tab)| self.tab(i, tab, each, cx)).collect();
        let this = cx.weak_entity();
        let (seen, rem, strip_at) = (self.strip_width, ui::TEXT * crate::look::ui_scale(), self.strip_at.clone());
        div()
            .relative()
            .flex()
            .flex_none()
            .h(em(2.9))
            .border_b_1()
            .border_color(ui::hair())
            .bg(c("surface"))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        strip_at.set(bounds);
                        let wide = f32::from(bounds.size.width) / rem;
                        if (wide - seen).abs() > 0.1 {
                            let this = this.clone();
                            window.defer(cx, move |_, cx| {
                                let _ = this.update(cx, |w, cx| {
                                    w.strip_width = wide;
                                    cx.notify();
                                });
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child({
                let mut strip = div().id("tabs").flex().min_w_0().overflow_x_scroll().scroll_bar(orbiterm_ui::scroll::NONE).track_scroll(&self.strip).children(tabs);
                // Up and down move it as well (Panes.swift's scrollWheel, tabs.js).
                strip.style().restrict_scroll_to_axis = Some(false);
                strip
            })
            // The place what is dragged here would take.
            .children(self.mark_at().map(|x| div().absolute().top_0().left(x).w(px(3.0)).h_full().bg(c("accent"))))
            .child(
                div().flex().items_center().px(em(0.4)).child(
                    ui::icon_button("new-tab", icons::PLUS, t("menu.newTab"))
                        .on_click(cx.listener(|this, _, window, cx| this.new_tab(false, window, cx))),
                ),
            )
            .when(crowded, |d| {
                let place = menu::ButtonPlace::default();
                d.child(
                    div().flex().flex_none().items_center().child(
                        div()
                            .id("all-tabs")
                            .relative()
                            .child(place.mark())
                            .px(em(0.4))
                            .cursor_pointer()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(em(1.2))
                            .text_color(c("accent-soft"))
                            .hover(|s| s.text_color(c("hi")))
                            .aria_label(SharedString::from(t("tabs.allTabs")))
                            .tooltip(ui::tip(t("tabs.allTabs")))
                            // Over the button on the Mac, under it on Windows.
                            .on_click(cx.listener(move |this, _, window, cx| this.all_tabs(if cfg!(windows) { place.below(px(2.0)) } else { place.bounds().origin }, window, cx)))
                            .child("»"),
                    ),
                )
            })
    }

    /// One tab; none for one whose terminal is gone.
    fn tab(&self, i: usize, tab: &Tab, each: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let front = i == self.active;
        let title = self.tab_title(tab, cx)?;
        let pane = self.pane(tab.active);
        let brief = pane.and_then(|p| p.brief.as_ref());
        let account = pane.and_then(|p| accounts::on_tab(&p.view.read(cx).session().name(), cx)).filter(|_| each > NARROWEST);
        let starred = head::starred(brief, self.hub.read(cx));
        let (meter, counted) = (brief.filter(|_| each >= 13.0), brief.filter(|_| each >= 18.0));
        let home = tab.page.as_ref().is_some_and(|p| p.key == HOME);
        // The most urgent of its terminals: one that needs you shows whichever is in front.
        let statuses: Vec<&str> = tab.panes().iter().filter_map(|id| Some(self.pane(*id)?.brief.as_ref()?.status.as_str())).collect();
        let status = ["waiting", "busy", "idle"].into_iter().find(|s| statuses.contains(s)).unwrap_or("");
        let mark = match status {
            _ if tab.page.is_some() => icon(tab.page.as_ref().map_or("", |p| p.icon), 1.0, if front { c("accent-soft") } else { c("txt3") }),
            "waiting" => icon(icons::HEX, 0.85, c("warn")),
            "busy" => icon(icons::HEX, 0.85, c("accent")),
            "idle" => icon(icons::HEX, 0.85, c("cyan")),
            _ => icon(icons::TERMINAL, 0.95, if front { c("accent-soft") } else { c("txt3") }),
        };
        let count = tab.panes().len();
        let label = title.clone();
        let (tip, spoken) = said_of(&title, status, brief, count, starred);
        let front_pane = tab.active;
        let named_by = tab.page.is_none().then(|| tab.panes().first().copied()).flatten();
        Some(
            div()
                .id(("tab", i))
                .group("tab")
                .flex()
                .flex_none()
                .items_center()
                .gap(em(0.55))
                .h_full()
                .map(|d| if home { d.max_w(em(20.0)) } else { d.w(em(each)) })
                .pl(em(0.9))
                .pr(em(if home { 0.9 } else { 0.4 }))
                .border_r_1()
                .border_color(ui::hair())
                .cursor_pointer()
                .text_color(if front { c("hi") } else { c("txt3") })
                .when(front, |d| d.bg(c("code-bg")).border_t_2().border_color(c("accent")))
                .when(!front, |d| d.hover(|s| s.bg(ca("accent", 0.07)).text_color(c("txt"))))
                .tooltip(ui::tip(tip))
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
                .when(!home, |d| d.on_drag(TabDrag(front_pane, label), |_, _, _, cx| ghost::dragged(cx)))
                .child(mark)
                .children(account)
                .map(|d| match named_by.and_then(|id| self.rename_field(id, true, cx)) {
                    Some(field) => d.child(div().flex_1().min_w(em(6.0)).child(field)),
                    None => d.child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div().flex().items_center().gap(em(0.5)).child(one_line(title).flex_1()).when_some(meter, |d, b| {
                                    d.child(head::context(b, 40.0)).child(div().flex_none().text_size(em(0.8)).text_color(c("txt")).child(fmt::tokens(b.ctx as f64)))
                                }),
                            )
                            .when_some(counted, |d, b| d.child(div().overflow_hidden().text_size(em(0.75)).child(head::counts(b)))),
                    ),
                })
                .when(tab.page.as_ref().is_some_and(|p| p.dirty(cx)), |d| d.child(div().flex_none().size(em(0.5)).rounded_full().bg(c("amber"))))
                .when(count > 1, |d| d.child(div().flex_none().text_color(c("dim")).text_size(em(0.85)).child(count.to_string())))
                .when(brief.is_some(), |d| d.child(star(starred, front, cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.star(front_pane, window, cx);
                }))))
                .when(!home, |d| d.child(
                    ui::icon_button(("tab-close", i), icons::CLOSE, tp("tabs.endTabN", &[("n", &(i + 1).to_string())]))
                        .size(em(1.5))
                        .invisible()
                        .group_hover("tab", |s| s.visible())
                        .when(front, |d| d.visible())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_tab_by(i, false, window, cx);
                        })),
                )),
        )
    }
}

/// The star of a tab's chat: always there on the front tab and on a favourite, else under the pointer.
fn star(starred: bool, front: bool, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let help = t(if starred { "tabs.favorite.remove" } else { "tabs.favorite.add" });
    div()
        .id("star")
        .flex_none()
        .p(em(0.2))
        .rounded(em(0.3))
        .invisible()
        .group_hover("tab", |s| s.visible())
        .when(front || starred, |d| d.visible())
        .hover(|s| s.bg(ca("amber", 0.2)))
        .aria_label(SharedString::from(help.clone()))
        .tooltip(ui::tip(help))
        .on_click(click)
        .child(icon(if starred { icons::STAR_FILL } else { icons::STAR }, 0.85, c(if starred { "amber" } else { "accent-soft" })))
}
