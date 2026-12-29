//! The archived chats and the deleted ones, as a sheet over the window: put back what you want, delete the rest for good.

use crate::kit::{self, Look, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_base::{t, tp};
use orbiterm_model::sidebar::SidebarModel;
use orbiterm_model::trash::Roots;
use orbiterm_ui::hub::{Hub, HubEvent};
use orbiterm_ui::{ask, c, ca, fmt, layer, line, one_line, shape};
use serde_json::Value;
use std::rc::Rc;

/// The days a deleted chat is kept, as the empty sheet says it.
const KEPT_DAYS: &str = "30";
const ROW: f32 = 26.0;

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
    scroll: UniformListScrollHandle,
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
        let mut s = ArchiveSheet { tab, focus: cx.focus_handle(), rows: Rc::new(Vec::new()), total: 0, scroll: UniformListScrollHandle::new(), _sub: sub };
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
        self.rows = Rc::new(rows);
        cx.notify();
    }
}

fn edit(cx: &mut App, f: impl FnOnce(&mut SidebarModel)) {
    Hub::global(cx).update(cx, |hub, cx| hub.edit(cx, f));
}

/// Asks, then deletes these chats from their tools for good: the files go in the background.
fn erase(ids: Vec<String>, title: String, body: String, window: &mut Window, cx: &mut App) {
    // Return takes Cancel: this can't be undone.
    ask::ask(title, body, vec![(t("common.cancel"), ask::Kind::Plain), (t("common.delete"), ask::Kind::Plain)], window, cx, move |answer, _, cx| {
        if answer != Some(1) {
            return;
        }
        let hub = Hub::global(cx);
        let mut chats = Vec::new();
        edit(cx, |m| chats = m.begin_erase(&ids));
        if chats.is_empty() {
            return;
        }
        cx.spawn(async move |cx| {
            let list = chats.clone();
            let failed = cx.background_executor().spawn(async move { SidebarModel::erase_files(&list, &Roots::for_user()) }).await;
            cx.update(|cx| {
                hub.update(cx, |hub, cx| {
                    hub.edit(cx, |m| {
                        m.finish_erase(&chats, &failed);
                    })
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
        .whitespace_nowrap()
        .cursor(shape::pointer())
        .tab_index(0)
        .role(Role::Button)
        .aria_label(label.clone())
        .hover(lit)
        .focus_visible(lit)
        .on_click(move |_, window, cx| press(window, cx))
        .child(label)
}

fn row(i: usize, row: &Row, deleted: bool) -> AnyElement {
    let base = div().h(u(ROW)).w_full().flex().items_center().gap(u(8.0));
    match row {
        Row::Folder { cwd, label, count } => {
            let cwd = cwd.clone();
            base.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap(u(6.0))
                    .text_color(c("accent-soft"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(one_line(label.clone()))
                    .child(div().flex_none().text_color(c("dim2")).font_weight(FontWeight::NORMAL).child(count.to_string())),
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
            base.pl(u(14.0))
                .child(div().flex_1().min_w_0().flex().items_center().gap(u(8.0)).child(one_line(name)).when(deleted, |d| {
                    d.children(tool.map(|tool| div().flex_none().px(u(4.0)).rounded(px(2.0)).bg(ca("accent", 0.12)).text_color(c("accent")).text_size(u(9.6)).child(tool)))
                }))
                .when(deleted, |d| {
                    let left = if *days <= 1 { t("cloud.trash.lastDay") } else { tp("cloud.trash.left", &[("count", &days.to_string())]) };
                    d.child(div().flex_none().text_color(c("dim")).text_size(u(11.0)).child(left))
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let deleted = self.tab == Tab::Deleted;
        let total = self.total.to_string();
        let title = t(if deleted { "cloud.trash.title" } else { "cloud.archive.title" });
        let inside = if self.total == 0 {
            let none = if deleted { tp("cloud.trash.none", &[("count", KEPT_DAYS)]) } else { t("cloud.archive.none") };
            div().mb(u(6.0)).text_color(c("dim")).child(none)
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
            let height = (rows.len() as f32 * f32::from(u(ROW).to_pixels(window.rem_size()))).min(f32::from(window.viewport_size().height) * 0.5);
            let list = uniform_list("archive-rows", rows.len(), move |range, _, _| range.filter_map(|i| Some(row(i, rows.get(i)?, deleted))).collect::<Vec<_>>()).track_scroll(&self.scroll).h(px(height));
            div().child(head).child(list)
        };
        // `#arcmodal`: rgba(0,0,0,.62) and a 10 px blur.
        kit::over_dimmed(true, &self.focus, 0.62).child(
            kit::sheet(u(560.0))
                .aria_label(title.clone())
                .child(kit::sheet_title(title, false, cx))
                .child(div().px(u(16.0)).py(u(14.0)).child(inside))
                .child(kit::sheet_foot(t("cloud.settings.escClose")).child(kit::foot_button("close", t("common.close"), Look::Plain, true, |_, window, cx| layer::close_sheet(window, cx)))),
        )
        .backdrop(10.0, 1.0, px(0.0))
    }
}
