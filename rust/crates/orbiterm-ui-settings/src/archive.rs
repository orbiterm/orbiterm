//! The archived chats and the deleted ones, as a sheet over the window: put back what you want, delete the rest for good.

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_model::trash::{self, Roots};
use orbiterm_ui::controls::{Look, button, pill};
use orbiterm_ui::hub::{Hub, HubEvent};
use orbiterm_ui::{ask, c, ca, em, hair, layer, one_line};
use serde_json::Value;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Archived,
    Deleted,
}

enum Row {
    Folder { cwd: String, label: String, whole: bool, count: usize },
    Chat { id: String, title: String, tool: String, days: Option<i64> },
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
    layer::sheet(sheet, window, cx);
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
        let mut rows = Vec::new();
        let mut total = 0;
        for f in json.as_array().into_iter().flatten() {
            let chats = f["chats"].as_array().cloned().unwrap_or_default();
            total += chats.len();
            rows.push(Row::Folder { cwd: s(&f["cwd"]), label: s(&f["label"]), whole: f["whole"].as_bool().unwrap_or(false), count: chats.len() });
            for ch in &chats {
                rows.push(Row::Chat { id: s(&ch["id"]), title: s(&ch["title"]), tool: s(&ch["tool"]), days: ch["days"].as_i64() });
            }
        }
        self.rows = Rc::new(rows);
        self.total = total;
        cx.notify();
    }
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn edit(cx: &mut App, f: impl FnOnce(&mut orbiterm_model::sidebar::SidebarModel)) {
    Hub::global(cx).update(cx, |hub, cx| hub.edit(cx, f));
}

/// Deletes these chats from their tools for good: the files go in the background.
fn erase(ids: Vec<String>, cx: &mut App) {
    let hub = Hub::global(cx);
    let chats = hub.update(cx, |hub, cx| {
        let mut out = Vec::new();
        hub.edit(cx, |m| out = m.begin_erase(&ids));
        out
    });
    if chats.is_empty() {
        return;
    }
    cx.spawn(async move |cx| {
        let list = chats.clone();
        let failed = cx.background_executor().spawn(async move { orbiterm_model::sidebar::SidebarModel::erase_files(&list, &Roots::for_user()) }).await;
        cx.update(|cx| {
            hub.update(cx, |hub, cx| hub.edit(cx, |m| {
                m.finish_erase(&chats, &failed);
            }));
        });
    })
    .detach();
}

impl Focusable for ArchiveSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ArchiveSheet {
    fn render(&mut self, _: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let deleted = self.tab == Tab::Deleted;
        let n = self.total;
        let title = t(if deleted { "cloud.trash.title" } else { "cloud.archive.title" });
        let count = if n == 0 {
            if deleted { tp("cloud.trash.none", &[("count", &trash::KEEP.to_string())]) } else { t("cloud.archive.none") }
        } else {
            tp(if deleted { "cloud.trash.count" } else { "cloud.archive.count" }, &[("count", &n.to_string())])
        };
        let rows = self.rows.clone();
        let list = uniform_list("archive-rows", rows.len(), move |range, _, _| {
            range
                .filter_map(|i| {
                    let row = rows.get(i)?;
                    Some(match row {
                        Row::Folder { cwd, label, whole, count } => {
                            let cwd = cwd.clone();
                            let all: Vec<String> = Vec::new();
                            let _ = all;
                            div()
                                .id(("folder", i))
                                .flex()
                                .items_center()
                                .gap(em(0.8))
                                .h(em(2.6))
                                .px(em(0.6))
                                .border_b_1()
                                .border_color(hair())
                                .child(one_line(format!("{label} \u{b7} {count}")).flex_1().text_color(c("accent-soft")).font_weight(FontWeight::BOLD))
                                .when(!deleted && (*whole || *count > 0), |d| {
                                    d.child(button(("unfolder", i), t("cloud.archive.folder"), Look::Quiet).on_click(move |_, _, cx| {
                                        let cwd = cwd.clone();
                                        edit(cx, move |m| m.set_folder(&cwd, false));
                                    }))
                                })
                                .into_any_element()
                        }
                        Row::Chat { id, title, tool, days } => {
                            let (id1, id2) = (id.clone(), id.clone());
                            div()
                                .id(("chat", i))
                                .flex()
                                .items_center()
                                .gap(em(0.8))
                                .h(em(2.6))
                                .pl(em(1.6))
                                .pr(em(0.6))
                                .child(one_line(if title.is_empty() { t("cloud.chat.untitled") } else { title.clone() }).flex_1().text_color(c("txt")))
                                .when(!tool.is_empty() && tool != "claude", |d| d.child(pill(tool.clone(), c("txt3"))))
                                .when_some(*days, |d, days| {
                                    d.child(div().flex_none().text_color(c("txt3")).child(if days <= 1 { t("cloud.trash.lastDay") } else { tp("cloud.trash.left", &[("count", &days.to_string())]) }))
                                })
                                .child(button(("back", i), t(if deleted { "cloud.trash.back" } else { "cloud.archive.one" }), Look::Plain).on_click(move |_, _, cx| {
                                    let id = id1.clone();
                                    edit(cx, move |m| if deleted { m.put_back(&id) } else { m.restore(&id) });
                                }))
                                .when(deleted, |d| {
                                    d.child(button(("erase", i), t("cloud.trash.erase"), Look::Danger).on_click(move |_, window, cx| {
                                        let id = id2.clone();
                                        ask::confirm(t("cloud.trash.erase"), "", t("cloud.trash.erase"), window, cx, move |_, cx| erase(vec![id], cx));
                                    }))
                                })
                                .into_any_element()
                        }
                    })
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll)
        .h(em(26.0));
        let ids: Vec<String> = self.rows.iter().filter_map(|r| if let Row::Chat { id, .. } = r { Some(id.clone()) } else { None }).collect();
        layer::frame(title, 52.0)
            .track_focus(&self.focus)
            .child(div().text_color(c("txt3")).child(count))
            .when(n > 0, |d| d.child(div().rounded(em(0.5)).border_1().border_color(ca("accent", 0.2)).bg(black().opacity(0.2)).child(list)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(em(0.6))
                    .when(n > 0 && !deleted, |d| d.child(button("all", t("cloud.archive.all"), Look::Plain).on_click(|_, _, cx| edit(cx, |m| m.restore_all()))))
                    .when(n > 0 && deleted, |d| {
                        d.child(button("back-all", t("cloud.trash.backAll"), Look::Plain).on_click(|_, _, cx| edit(cx, |m| m.put_back_all()))).child(
                            button("erase-all", t("cloud.trash.eraseAll"), Look::Danger).on_click(move |_, window, cx| {
                                let ids = ids.clone();
                                ask::confirm(t("cloud.trash.eraseAll"), "", t("cloud.trash.eraseAll"), window, cx, move |_, cx| erase(ids, cx));
                            }),
                        )
                    })
                    .child(button("close", t("common.close"), Look::Main).on_click(|_, window, cx| layer::close_sheet(window, cx))),
            )
    }
}
