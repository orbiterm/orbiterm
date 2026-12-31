//! The archived chats and the deleted ones, as a sheet over the window: put back what you want, delete the rest for good.

use crate::kit::{self, Look, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_base::{t, tp};
use orbiterm_model::sidebar::SidebarModel;
use orbiterm_model::trash::Roots;
use orbiterm_ui::crt::crt;
use orbiterm_ui::hand::{self, Looks, Pieces};
use orbiterm_ui::hub::{Hub, HubEvent};
use orbiterm_ui::{ask, c, fmt, layer, line, one_line, shape, tip};
use serde_json::Value;
use std::rc::Rc;
use std::time::Instant;

/// The days a deleted chat is kept, as the empty sheet says it.
const KEPT_DAYS: &str = "30";
/// A chat's line, a folder's with nothing to press and with its button (in the page's pixels), and the room under a folder's chats.
const CHAT: f32 = 21.0;
/// The same in the two themes.
const CHAT_OWN: f32 = 26.0;
const FOLDER: f32 = 24.0;
const FOLDER_ACT: f32 = 25.0;
const APART: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Archived,
    Deleted,
}

enum Row {
    Folder { cwd: String, label: String, count: usize },
    Chat { id: String, title: String, tool: String, days: i64 },
}

pub struct ArchiveSheet {
    tab: Tab,
    focus: FocusHandle,
    rows: Rc<Vec<Row>>,
    total: usize,
    list: ListState,
    opened: Instant,
    _sub: Subscription,
}

pub fn open(tab: Tab, window: &mut Window, cx: &mut App) {
    let sheet = cx.new(|cx| ArchiveSheet::new(tab, cx));
    layer::sheet_bare(sheet, window, cx);
}

impl ArchiveSheet {
    fn new(tab: Tab, cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        let sub = cx.subscribe(&hub, |this, _, event: &HubEvent, cx| {
            if matches!(event, HubEvent::Chats) {
                this.rebuild(cx);
            }
        });
        let mut s = ArchiveSheet { tab, focus: cx.focus_handle(), rows: Rc::new(Vec::new()), total: 0, list: ListState::new(0, ListAlignment::Top, px(300.0)), opened: Instant::now(), _sub: sub };
        s.rebuild(cx);
        s
    }

    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let hub = Hub::global(cx);
        let json = match self.tab {
            Tab::Archived => hub.read(cx).chats.archived_list(),
            Tab::Deleted => hub.read(cx).chats.trash_list(),
        };
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let mut rows = Vec::new();
        self.total = 0;
        for f in json.as_array().into_iter().flatten() {
            let chats = f["chats"].as_array().map_or(&[][..], Vec::as_slice);
            self.total += chats.len();
            rows.push(Row::Folder { cwd: text(&f["cwd"]), label: text(&f["label"]), count: chats.len() });
            rows.extend(chats.iter().map(|ch| Row::Chat { id: text(&ch["id"]), title: text(&ch["title"]), tool: text(&ch["tool"]), days: ch["days"].as_i64().unwrap_or(1) }));
        }
        // The list stays where it was scrolled to: chats change by themselves while it is open.
        let at = self.list.logical_scroll_top();
        self.list.reset(rows.len());
        self.list.scroll_to(at);
        self.rows = Rc::new(rows);
        cx.notify();
    }

    /// How high the whole list is, in the page's pixels.
    fn tall(&self) -> f32 {
        let folder = if self.tab == Tab::Deleted { FOLDER } else { FOLDER_ACT };
        self.rows.iter().map(|r| if matches!(r, Row::Folder { .. }) { folder + APART } else { hand::either(CHAT, CHAT_OWN) }).sum()
    }
}

fn edit(cx: &mut App, f: impl FnOnce(&mut SidebarModel)) {
    Hub::global(cx).update(cx, |hub, cx| hub.edit(cx, f));
}

/// Asks, then deletes these chats from their tools for good: the files go in the background.
fn erase(ids: Vec<String>, title: String, body: String, window: &mut Window, cx: &mut App) {
    // Windows' takes Cancel on Enter: this can't be undone.
    ask::system(ask::Look::Warning).careful().ask(title, body, vec![(t("common.cancel"), ask::Kind::Plain), (t("dialog.delete.confirm"), ask::Kind::Danger)], window, cx, move |answer, _, cx| {
        if answer != Some(1) {
            return;
        }
        let hub = Hub::global(cx);
        let mut chats = Vec::new();
        edit(cx, |m| chats = m.begin_erase(&ids));
        if chats.is_empty() {
            return;
        }
        // The sidebar's list does not change when a trashed chat goes, so this sheet is told by hand.
        hub.update(cx, |_, cx| cx.emit(HubEvent::Chats));
        cx.spawn(async move |cx| {
            let list = chats.clone();
            let failed = cx.background_executor().spawn(async move { SidebarModel::erase_files(&list, &Roots::for_user()) }).await;
            cx.update(|cx| {
                hub.update(cx, |hub, cx| {
                    hub.erased(&chats, &failed, cx);
                    cx.emit(HubEvent::Chats);
                })
            });
        })
        .detach();
    });
}

/// The text of the question for this system.
fn body_key(of: &str) -> String {
    format!("dialog.trash.{of}.{}", if cfg!(windows) { "winBody" } else { "body" })
}

/// A small button of a row; `bad`: it turns red under the pointer.
fn small(id: impl Into<ElementId>, label: String, bad: bool, press: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div> {
    let lit = move |s: StyleRefinement| s.border_color(c(if bad { "red" } else { "accent" })).text_color(c(if bad { "red" } else { "hi" }));
    div()
        .id(id)
        .flex_none()
        .px(u(8.0))
        .py(px(1.0))
        .rounded(u(4.0))
        .border_1()
        .border_color(line())
        .text_color(c("dim"))
        .text_size(u(11.0))
        .line_height(u(13.0))
        .whitespace_nowrap()
        .when(hand::own(), |d| d.border_0().py(u(3.0)).text_color(c("txt2")).as_key())
        .cursor(shape::pointer())
        .tab_index(0)
        .role(Role::Button)
        .aria_label(label.clone())
        .hover(move |s| if !hand::own() { lit(s) } else if bad { s.text_color(c("red")) } else { s.as_key_over() })
        .focus_visible(lit)
        .on_click(move |_, window, cx| press(window, cx))
        .child(label)
}

/// The branch a chat hangs from its folder with, down to the next one or not.
fn branch(last: bool) -> Div {
    let line = || div().absolute().bg(hand::tree());
    div().absolute().top_0().left(u(5.0)).w(u(13.0)).h(u(CHAT_OWN)).child(line().top_0().left_0().w(px(1.0)).h(if last { relative(0.5) } else { relative(1.0) })).child(line().left_0().top(relative(0.5)).h(px(1.0)).w_full())
}

/// `last`: the last of its folder, with the room to the next under it.
fn row(i: usize, row: &Row, deleted: bool, last: bool) -> AnyElement {
    // The list measures its rows without their margins: the room below is inside.
    let base = |tall: f32| div().h(u(if last { tall + APART } else { tall })).when(last, |d| d.pb(u(APART))).w_full().flex().items_center().gap(u(8.0));
    match row {
        Row::Folder { cwd, label, count } => {
            let cwd = cwd.clone();
            base(if deleted { FOLDER } else { FOLDER_ACT }).child(
                div()
                    .id(("folder-name", i))
                    .tooltip(tip(cwd.clone()))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap(u(6.0))
                    .text_color(c(hand::either("accent-soft", "sky")))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(one_line(label.clone()))
                    .child(div().flex_none().text_color(c(hand::either("dim2", "txt3"))).font_weight(FontWeight::NORMAL).child(count.to_string())),
            )
            .when(!deleted, |d| {
                d.child(small(("folder", i), t("cloud.archive.folder"), false, move |_, cx| {
                    let cwd = cwd.clone();
                    edit(cx, move |m| m.set_folder(&cwd, false));
                }))
            })
            .into_any_element()
        }
        Row::Chat { id, title, tool, days } => {
            let tool = match tool.as_str() {
                "codex" => Some("codex"),
                "antigravity" => Some("agy"),
                "cursor" => Some("cursor"),
                _ => None,
            };
            let name = if title.is_empty() { t("cloud.chat.untitled") } else { title.clone() };
            let (back, gone, title) = (id.clone(), id.clone(), title.clone());
            let name = div().id(("name", i)).min_w_0().when(!title.is_empty(), |d| d.tooltip(tip(title.clone()))).child(one_line(name));
            base(hand::either(CHAT, CHAT_OWN)).pl(u(hand::either(14.0, 24.0)))
                .when(hand::own(), |d| d.relative().child(branch(last)))
                .child(div().flex_1().min_w_0().flex().items_center().gap(u(8.0)).child(name).when(deleted, |d| {
                    d.children(tool.map(|tool| div().flex_none().px(u(4.0)).rounded(px(2.0)).bg(hand::wash(0.12)).text_color(c("accent")).text_size(u(9.6)).when(hand::own(), |d| d.text_size(u(12.0))).as_word(c("violet")).child(tool)))
                }))
                .when(deleted, |d| {
                    let left = if *days <= 1 { t("cloud.trash.lastDay") } else { tp("cloud.trash.left", &[("count", &days.to_string())]) };
                    d.child(div().flex_none().text_color(c("dim")).text_size(u(11.04)).child(left))
                })
                .child(small(("back", i), t(if deleted { "cloud.trash.back" } else { "cloud.archive.one" }), false, move |_, cx| {
                    let id = back.clone();
                    edit(cx, move |m| if deleted { m.put_back(&id) } else { m.restore(&id) });
                }))
                .when(deleted, |d| {
                    d.child(small(("erase", i), t("cloud.trash.erase"), true, move |window, cx| {
                        let name = if title.is_empty() { t("dialog.untitled") } else { fmt::clip(&title, 60) };
                        erase(vec![gone.clone()], tp("dialog.trash.deleteNow.title", &[("title", &name)]), t(&body_key("deleteNow")), window, cx);
                    }))
                })
                .into_any_element()
        }
    }
}

impl Focusable for ArchiveSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ArchiveSheet {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let deleted = self.tab == Tab::Deleted;
        let total = self.total.to_string();
        let title = t(if deleted { "cloud.trash.title" } else { "cloud.archive.title" });
        let inside = if self.total == 0 {
            let none = if deleted { tp("cloud.trash.none", &[("count", KEPT_DAYS)]) } else { t("cloud.archive.none") };
            div().mb(u(6.0)).text_color(c("dim")).text_size(u(11.04)).child(none)
        } else {
            let head = div().flex().items_center().gap(u(6.0)).mb(u(6.0)).child(div().flex_1().min_w_0().child(tp(if deleted { "cloud.trash.count" } else { "cloud.archive.count" }, &[("count", &total)])));
            let head = if deleted {
                let ids: Vec<String> = self.rows.iter().filter_map(|r| if let Row::Chat { id, .. } = r { Some(id.clone()) } else { None }).collect();
                head.child(small("back-all", t("cloud.trash.backAll"), false, |_, cx| edit(cx, |m| m.put_back_all()))).child(small("erase-all", t("cloud.trash.eraseAll"), true, move |window, cx| {
                    let count = [("count", total.as_str())];
                    erase(ids.clone(), tp("dialog.trash.deleteAll.title", &count), tp(&body_key("deleteAll"), &count), window, cx);
                }))
            } else {
                head.child(small("all", t("cloud.archive.all"), false, |_, cx| edit(cx, |m| m.restore_all())))
            };
            let rows = self.rows.clone();
            let height = u(self.tall()).to_pixels(window.rem_size()).min(window.viewport_size().height * 0.5);
            let list = list(self.list.clone(), move |i, _, _| {
                let last = !matches!(rows.get(i + 1), Some(Row::Chat { .. }));
                rows.get(i).map_or_else(|| Empty.into_any_element(), |r| row(i, r, deleted, last))
            })
            .h(height);
            div().child(head).child(list)
        };
        let panel = kit::sheet(u(560.0))
            .max_w(relative(0.92))
            .aria_label(title.clone())
            .child(kit::sheet_title(title, false))
            .child(div().pt(u(16.0)).px(u(18.0)).pb(u(14.0)).child(inside))
            .child(kit::sheet_foot(t("cloud.settings.escClose")).child(kit::foot_button("close", t("common.close"), Look::Plain, true, |_, window, cx| layer::close_sheet(window, cx))))
            .child(kit::sheet_edge());
        // `#arcmodal`: rgba(0,0,0,.62) and a 10 px blur. It comes on as a screen and is gone at once.
        kit::over_dimmed(true, &self.focus, 0.62).child(crt(panel, self.opened, None)).backdrop(10.0, 1.0, px(0.0))
    }
}
