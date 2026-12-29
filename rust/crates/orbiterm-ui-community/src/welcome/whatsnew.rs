//! What's new after an update, and Help → Tips (cloud.js openWhatsNew / openTips, whatsnew.js).

use super::notes::{self, Keys, Line};
use super::rich;
use crate::chrome::{pk, pk_body, pk_button, pk_foot, pk_title};
use crate::common::{app_version, bold, iso_ms, since};
use crate::inbox::items::full_time;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::feed::{self, ReleaseNotes};
use orbiterm_cloud::roadmap;
use orbiterm_ui::online::{self, Online};
use orbiterm_ui::{self as ui, c, em, layer};
use serde_json::Value;

pub struct WhatsNewDialog {
    release: ReleaseNotes,
    top: Vec<Line>,
    more: Vec<Line>,
    all: bool,
    scroll: ScrollHandle,
    focus: FocusHandle,
}

struct Asking;
impl Global for Asking {}

/// Opens the notes of a version (the one you're on when `version` is None) as a sheet, once they came. `opened` runs when the
/// window is up (the notes of the version that came by itself stop counting as unread). Says so when there are none.
pub fn open_whats_new(version: Option<String>, window: &mut Window, cx: &mut App, opened: impl FnOnce(&mut App) + 'static) {
    // One window, however often it is asked for while the notes are on their way.
    if cx.has_global::<Asking>() {
        return;
    }
    cx.set_global(Asking);
    let build = Online::global(cx).map_or(0, |o| i64::from(o.read(cx).cloud.build()));
    let asked = version.clone().unwrap_or_else(|| app_version(cx));
    let ask = online::ask(cx, move |c| {
        let mut list = feed::releases(c, 8)?;
        let build = if version.is_some() { 0 } else { build };
        // The version you're on even when it's older than the newest few: asked for by its build.
        if build != 0
            && !list.iter().any(|r| r.build == build || notes::norm(&r.version) == notes::norm(&asked))
            && let Some(r) = feed::release_of_build(c, build)?
        {
            list.push(r);
            list.sort_by_key(|r| -r.build);
        }
        let found = notes::find(&list, &asked, build).map(|i| list.swap_remove(i));
        let voted: Vec<String> = match found {
            Some(ref r) => voted_for(c, &r.version),
            None => Vec::new(),
        };
        Ok((found, voted))
    });
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let answer = ask.await;
        cx.update(|cx| cx.remove_global::<Asking>());
        let _ = handle.update(cx, |_, window, cx| match answer {
            Ok((Some(release), voted)) => {
                let view = cx.new(|cx| WhatsNewDialog::new(release, &voted, cx));
                layer::sheet(view, window, cx);
                opened(cx);
            }
            Ok((None, _)) => layer::toast(t("cloud.whatsnew.none"), cx),
            Err(e) => layer::toast_error(crate::welcome::err(&e.code), cx),
        });
    })
    .detach();
}

/// The Roadmap features you voted for that shipped in a version.
fn voted_for(c: &orbiterm_cloud::Client, version: &str) -> Vec<String> {
    let Ok(v) = roadmap::list(c) else { return Vec::new() };
    let want = notes::norm(version);
    v.get("moved")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|i| i.get("status").and_then(Value::as_str) == Some("shipped") && i.get("mine").and_then(Value::as_bool) == Some(true))
                .filter(|i| notes::norm(i.get("version").and_then(Value::as_str).unwrap_or_default()) == want)
                .filter_map(|i| i.get("title").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

impl WhatsNewDialog {
    pub fn new(release: ReleaseNotes, voted: &[String], cx: &mut Context<Self>) -> Self {
        let (top, more) = notes::arrange(&release.notes, voted);
        WhatsNewDialog { release, top, more, all: false, scroll: ScrollHandle::new(), focus: cx.focus_handle() }
    }
}

impl Focusable for WhatsNewDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn note_line(id: (&'static str, usize), l: &Line) -> Div {
    div()
        .relative()
        .mb(px(7.0))
        .pl(px(16.0))
        .text_color(c("hi"))
        .line_height(relative(1.45))
        .child(div().absolute().left(px(2.0)).text_color(c("green")).font_weight(FontWeight::BOLD).child("›"))
        .child(rich::tagged(id, &l.text, l.voted.then(|| t("cloud.whatsnew.voted"))))
}

impl Render for WhatsNewDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let r = &self.release;
        let at = iso_ms(&r.published_at);
        let fallback = [Line { text: t("cloud.update.fixes"), voted: false }];
        let top: &[Line] = if self.top.is_empty() { &fallback } else { &self.top };
        let count = self.top.len() + self.more.len();
        pk(36.8)
            .id("whatsnew")
            .track_focus(&self.focus)
            .role(Role::Dialog)
            .aria_label(tp("cloud.update.whatsNew", &[("version", &r.version)]))
            .child(pk_title("ORBITERM", r.version.clone(), Some(c("green")), cx))
            .child(
                pk_body()
                    .child(div().mb(px(7.0)).text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(em(0.82)).child(tp("cloud.update.whatsNew", &[("version", &r.version)])))
                    .child(
                        div()
                            .id("wn-notes")
                            .max_h(px(f32::from(window.viewport_size().height) * 0.42))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .flex()
                            .flex_col()
                            .children(top.iter().enumerate().map(|(i, l)| note_line(("wn-top", i), l)))
                            .when(self.all, |d| d.children(self.more.iter().enumerate().map(|(i, l)| note_line(("wn-more", i), l)))),
                    )
                    .when(!self.more.is_empty() && !self.all, |d| {
                        d.child(
                            div()
                                .id("wn-all")
                                .ml(px(16.0))
                                .cursor_pointer()
                                .text_color(c("green"))
                                .hover(|s| s.text_color(c("hi")))
                                .aria_label(tp("cloud.whatsnew.all", &[("count", &count.to_string())]))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.all = true;
                                    cx.notify();
                                }))
                                .child(tp("cloud.whatsnew.all", &[("count", &count.to_string())])),
                        )
                    }),
            )
            .child(
                pk_foot()
                    .child(div().id("wn-when").flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(c("dim")).tooltip(ui::tip(at.map(full_time).unwrap_or_default())).child(tp("cloud.whatsnew.cameOut", &[("when", &at.map(since).unwrap_or_default())])))
                    .child(pk_button("wn-ok", t("common.ok"), true).on_click(|_, window, cx| layer::close_sheet(window, cx))),
            )
    }
}

// ---------- tips ----------

pub struct TipsDialog {
    tips: Vec<(String, String)>,
    focus: FocusHandle,
}

/// Help → Tips: the features few people find, a sentence each, with the keys as they are set now. `keys`: from the shortcut
/// settings (`notes::Keys`).
pub fn open_tips(keys: Keys, window: &mut Window, cx: &mut App) {
    if !notes::ON {
        return;
    }
    let view = cx.new(|cx| TipsDialog::new(&keys, cx));
    layer::sheet(view, window, cx);
}

impl TipsDialog {
    pub fn new(keys: &Keys, cx: &mut Context<Self>) -> Self {
        let tips = notes::TIPS.iter().filter_map(|tip| notes::tip_text(tip, keys).map(|text| (notes::tip_title(tip), text))).collect();
        TipsDialog { tips, focus: cx.focus_handle() }
    }
}

impl Focusable for TipsDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TipsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        pk(36.8)
            .id("tips")
            .track_focus(&self.focus)
            .role(Role::Dialog)
            .aria_label(t("cloud.tips.title"))
            .child(pk_title(t("cloud.tips.title"), "", None, cx))
            .child(
                pk_body()
                    .child(div().mb(px(7.0)).text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(em(0.82)).child(t("cloud.tips.head")))
                    .child(div().id("tips-list").max_h(px(f32::from(window.viewport_size().height) * 0.42)).overflow_y_scroll().flex().flex_col().children(self.tips.iter().map(|(title, text)| {
                        div()
                            .relative()
                            .mb(px(7.0))
                            .pl(px(16.0))
                            .text_color(c("hi"))
                            .line_height(relative(1.45))
                            .child(div().absolute().left(px(2.0)).text_color(c("green")).font_weight(FontWeight::BOLD).child("›"))
                            .child(StyledText::new(format!("{title} · {text}")).with_highlights([(0..title.len(), bold(c("hi")))]))
                    }))),
            )
            .child(pk_foot().child(div().flex_1().text_color(c("dim")).child(t("cloud.tips.foot"))).child(pk_button("tips-ok", t("common.ok"), true).on_click(|_, window, cx| layer::close_sheet(window, cx))))
    }
}
