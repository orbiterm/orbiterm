//! The update sheet: what is in the new version, and the button that installs it.

use crate::kit::{self, Look, u};
use crate::{general, host};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::backdrop::{BackdropExt, DIALOG};
use orbiterm_base::{t, tp};
use orbiterm_cloud::cloud::State;
use orbiterm_ui::hand;
use orbiterm_ui::online::Online;
use orbiterm_ui::{c, layer, motion, shape};
use std::ops::Range;
use std::time::Duration;

pub struct UpdateSheet {
    focus: FocusHandle,
    _sub: Option<Subscription>,
}

struct Open(WeakEntity<UpdateSheet>);
impl Global for Open {}

pub fn open(window: &mut Window, cx: &mut App) {
    let Some(online) = Online::global(cx).filter(|o| o.read(cx).state.update.is_some()) else { return };
    if is_open(cx) {
        return;
    }
    let sheet = cx.new(|cx| {
        // Without an update left to take there is nothing to show any more.
        let sub = cx.observe_in(&online, window, |_, online, window, cx| {
            let state = &online.read(cx).state;
            if state.update.is_none() && state.updating.is_none() { layer::close_view(cx.entity_id(), window, cx) } else { cx.notify() }
        });
        UpdateSheet { focus: cx.focus_handle(), _sub: Some(sub) }
    });
    cx.set_global(Open(sheet.downgrade()));
    layer::sheet_bare(sheet, window, cx);
}

/// Whether the update sheet is open.
pub fn is_open(cx: &App) -> bool {
    cx.try_global::<Open>().is_some_and(|o| layer::is_sheet(o.0.entity_id(), cx))
}

/// A release's lines for this platform. On the Mac a line for Windows goes ("Windows: ...", "(Windows only)") and one for the Mac
/// loses its mark, which says nothing there.
fn lines(notes: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in notes.lines() {
        let line = line.trim().trim_start_matches(['-', '\u{2022}', '*']).trim();
        if line.is_empty() {
            continue;
        }
        if cfg!(windows) {
            out.push(line.to_owned());
            continue;
        }
        if line.to_lowercase().strip_prefix("windows").is_some_and(|r| r.trim_start().starts_with(':')) {
            continue;
        }
        let (mut text, mut other, mut from) = (line.to_owned(), false, 0);
        while let Some(open) = text[from..].find('(').map(|i| i + from) {
            let Some(close) = text[open..].find(')').map(|i| i + open) else { break };
            let mark = text[open + 1..close].to_lowercase();
            let mark = mark.trim();
            let mark = mark.strip_prefix("yaln\u{131}zca ").or_else(|| mark.strip_prefix("sadece ")).unwrap_or(mark);
            match mark.strip_suffix(" only").unwrap_or(mark).trim() {
                "windows" => other = true,
                "mac" | "macos" => {
                    let start = text[..open].trim_end().len();
                    text.replace_range(start..=close, "");
                    from = start;
                    continue;
                }
                _ => {}
            }
            from = close;
        }
        if !other {
            out.push(text.trim().to_owned());
        }
    }
    out
}

/// The links in a line: addresses, and "@name", which is somebody on GitHub.
fn links(text: &str) -> Vec<(Range<usize>, String)> {
    let mut out: Vec<(Range<usize>, String)> = Vec::new();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest.find(|c: char| c.is_whitespace() || "<>\"'`".contains(c)).unwrap_or(rest.len());
            // The sentence's punctuation isn't part of the link, nor a ")" opened before it.
            let mut url = &rest[..end];
            while url.ends_with(['.', ',', ';', ':', '!', '?', ']']) || (url.ends_with(')') && url.matches('(').count() < url.matches(')').count()) {
                url = &url[..url.len() - 1];
            }
            if url.split_once("//").is_some_and(|(_, host)| !host.is_empty()) {
                out.push((at..at + url.len(), url.to_owned()));
            }
            at += end;
            continue;
        }
        let free = !text[..at].chars().next_back().is_some_and(|p| p.is_alphanumeric() || "_@./-".contains(p));
        if c == '@' && free {
            let name = rest[1..].split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).next().unwrap_or_default();
            let after = rest[1 + name.len()..].chars().next();
            if (1..=39).contains(&name.len()) && !name.starts_with('-') && !name.ends_with('-') && !after.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                out.push((at..at + 1 + name.len(), format!("https://github.com/{name}")));
                at += 1 + name.len();
                continue;
            }
        }
        at += c.len_utf8();
    }
    out
}

/// `.hk-h`
fn heading(title: &str) -> Div {
    if let Some(own) = hand::section(title) {
        return own.mb(u(7.0)).text_size(u(12.0));
    }
    shape::spaced(title, 0.18).mb(u(7.0)).text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(u(9.84)).line_height(relative(1.4))
}

impl Focusable for UpdateSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for UpdateSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state: State = Online::global(cx).map(|o| o.read(cx).state.clone()).unwrap_or_default();
        let version = state.update.as_ref().map(|r| r.version.clone()).unwrap_or_default();
        let busy = state.updating.is_some();
        let mut notes = state.update.as_ref().map(|r| lines(&r.notes)).unwrap_or_default();
        if notes.is_empty() {
            notes.push(t("cloud.update.fixes"));
        }
        let rows = notes.into_iter().enumerate().map(|(i, line)| {
            let (ranges, urls): (Vec<_>, Vec<_>) = links(&line).into_iter().unzip();
            div()
                .relative()
                .mb(u(7.0))
                .pl(u(16.0))
                .line_height(relative(1.45))
                .child(div().text_selectable(false).absolute().top_0().left(u(hand::either(2.0, 0.0))).text_color(c("green")).font_weight(FontWeight::BOLD).child(hand::either("\u{203a}", "+")))
                .child(div().text_color(c(hand::either("hi", "txt"))).child(kit::linked(("note", i), line, ranges, move |i, _, cx| host(cx).open_url(&urls[i], cx))))
        });
        let now = kit::foot_button("update-now", t(if busy { "cloud.update.updatingDots" } else { "cloud.update.now" }), Look::Main, !busy, |_, _, cx| {
            if let Some(o) = Online::global(cx) {
                o.read(cx).cloud.install_update();
            }
        });
        // While it downloads and installs there is no way out: the app restarts at the end.
        // `#cloudui`: rgba(0,0,0,.4) and a 4 px blur.
        let panel = kit::sheet_on(kit::glass(div()), u(460.0))
            .aria_label(t("cloud.update.title"))
            .child(
                kit::sheet_title(t("cloud.update.title"), false)
                    .child(div().text_color(c("green")).child(format!("{} \u{2192} {version}", host(cx).app_version()))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .pt(u(16.0))
                    .px(u(18.0))
                    .pb(u(14.0))
                    .child(heading(&tp("cloud.update.whatsNew", &[("version", &version)])))
                    .child(div().id("update-notes").max_h(window.viewport_size().height * 0.42).overflow_y_scroll().children(rows))
                    .children(state.update_progress.filter(|_| busy).map(|p| {
                        let far = motion::toward("update-bar", p as f32, Duration::from_millis(300), |k| {
                            if let Some(bar) = hand::bar(k, c("accent"), hand::RAIL) {
                                return bar;
                            }
                            div().h_full().w(relative(k)).rounded(u(3.0)).bg(linear_gradient(90.0, linear_color_stop(c("accent"), 0.0), linear_color_stop(c("amber"), 1.0))).into_any_element()
                        });
                        div().mt(u(12.0)).mb(u(4.0)).h(u(hand::either(6.0, 8.0))).rounded(u(3.0)).overflow_hidden().when(!hand::own(), |d| d.bg(hand::bone(0.15))).child(far)
                    }))
                    // `.hk-status`: a line of its own (1.4em) even when empty.
                    .child(
                        div()
                            .min_h(u(17.0))
                            .children(general::updating(&state).map(|now| shape::status_line(&now, false))),
                    ),
            )
            .child(
                kit::sheet_foot(t("cloud.update.restartNote"))
                    .child(kit::foot_button("update-later", t("cloud.update.later"), Look::Plain, !busy, |_, window, cx| layer::close_sheet(window, cx)))
                    .child(now),
            )
            .child(kit::sheet_edge())
            .backdrop(DIALOG.0, DIALOG.1, u(12.0));
        kit::over_dimmed(!busy, &self.focus, 0.4).child(layer::screen(panel, cx)).backdrop(4.0, 1.0, px(0.0))
    }
}
