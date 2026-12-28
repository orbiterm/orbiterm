//! The share sheet: who is in a shared note, add people, stop sharing or leave.

use crate::{c, em};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::controls::{button, Look};
use serde_json::Value;

pub struct ShareSheet {
    focus: FocusHandle,
    note: String,
}

impl Focusable for ShareSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

pub fn open(note: &str, window: &mut Window, cx: &mut App) {
    let note = note.to_owned();
    let view = cx.new(|cx| ShareSheet { focus: cx.focus_handle(), note });
    orbiterm_ui::layer::sheet(view, window, cx);
}

/// What an error from the sharing says (its codes are `errors.*`).
pub fn error_text(code: &str) -> String {
    let key = format!("notes.sheet.err.{code}");
    let s = t(&key);
    if s == key { t("notes.share.stillShared") } else { s }
}

impl Render for ShareSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (lib, sharing) = (crate::state::library(cx), crate::state::sharing(cx));
        let shared = lib.as_ref().and_then(|l| l.shared_of(&self.note));
        let shared_id = shared.as_ref().and_then(|s| s.get("id").and_then(Value::as_str).map(str::to_owned));
        let here: Vec<String> = match (&sharing, &shared_id) {
            (Some(s), Some(id)) => s.presence(id).as_array().map(|a| a.iter().filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_owned)).collect()).unwrap_or_default(),
            _ => Vec::new(),
        };
        let members: Vec<(String, String)> = shared
            .as_ref()
            .and_then(|s| s.get("members"))
            .and_then(Value::as_array)
            .map(|a| a.iter().map(|m| (m.get("name").and_then(Value::as_str).unwrap_or("?").to_owned(), m.get("role").and_then(Value::as_str).unwrap_or("").to_owned())).collect())
            .unwrap_or_default();
        let owner = shared.as_ref().and_then(|s| s.get("owner")).and_then(Value::as_bool).unwrap_or(false);
        let note = self.note.clone();
        let mut f = orbiterm_ui::layer::frame(t("notes.sheet.title"), 30.0).track_focus(&self.focus);
        if sharing.is_none() {
            f = f.child(div().text_color(c("txt2")).child(t("notes.si.text.share")));
        } else if shared.is_none() {
            f = f.child(div().text_color(c("txt2")).child(t("notes.sheet.explain"))).child(div().text_color(c("red")).text_size(em(0.9)).child(t("notes.sheet.risky")));
        } else {
            f = f
                .child(div().text_color(c("dim")).child(tp("notes.sheet.hereNow", &[("names", &here.join(", "))])))
                .children(members.iter().map(|(n, r)| div().flex().justify_between().child(div().text_color(c("hi")).child(n.clone())).child(div().text_color(c("dim")).child(r.clone()))));
        }
        let stop = {
            let (sharing, note) = (sharing.clone(), note.clone());
            move |keep: bool| {
                let (sharing, note) = (sharing.clone(), note.clone());
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    let (sharing, note) = (sharing.clone(), note.clone());
                    let work = move || {
                        let Some(s) = sharing else { return Ok(()) };
                        let r = if owner { s.stop_sharing(&note) } else { s.leave(&note, keep) };
                        r.map_err(|e| e.to_string())
                    };
                    cx.spawn(async move |cx| {
                        let r = cx.background_spawn(async move { work() }).await;
                        cx.update(|cx| {
                            if let Err(e) = r {
                                orbiterm_ui::layer::toast_error(error_text(&e), cx);
                            }
                        });
                    })
                    .detach();
                    orbiterm_ui::layer::close_sheet(window, cx);
                }
            }
        };
        f.child(
            div()
                .flex()
                .justify_end()
                .gap(em(0.6))
                .when(shared.is_some(), |d| d.child(button("share-stop", t(if owner { "notes.sheet.stop" } else { "notes.sheet.leave" }), Look::Danger).on_click(stop(true))))
                .child(button("share-close", t("common.close"), Look::Main).on_click(|_, window, cx| orbiterm_ui::layer::close_sheet(window, cx))),
        )
    }
}
