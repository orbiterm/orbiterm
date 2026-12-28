//! The "/" menu: the blocks one can make, found by what is typed after the slash.

use super::NoteEditor;
use crate::{c, ca, em};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_notes::util::{len16, slice16};

#[derive(Clone)]
pub struct Cmd {
    pub kind: &'static str,
    pub name: String,
    pub hint: String,
    pub icon: &'static str,
    pub keys: Vec<String>,
}

pub(crate) struct Slash {
    pub block: usize,
    pub from: usize,
    pub q: String,
    pub items: Vec<Cmd>,
    pub active: usize,
}

const KINDS: [(&str, &str, &[&str]); 11] = [
    ("p", "T", &["text", "plain", "paragraph"]),
    ("h1", "H1", &["h1", "heading", "title"]),
    ("h2", "H2", &["h2", "heading", "subtitle"]),
    ("h3", "H3", &["h3", "heading"]),
    ("todo", "☐", &["todo", "to-do", "task", "check", "checkbox"]),
    ("bullet", "•", &["bullet", "list", "ul", "unordered"]),
    ("num", "1.", &["numbered", "number", "num", "ol", "ordered", "list"]),
    ("quote", "❝", &["quote", "blockquote", "citation"]),
    ("code", "</>", &["code", "snippet", "pre"]),
    ("divider", "—", &["divider", "div", "hr", "line", "separator"]),
    ("file", "+", &["file", "image", "picture", "photo", "attachment", "upload", "pdf"]),
];

pub fn commands() -> Vec<Cmd> {
    KINDS
        .iter()
        .map(|(kind, icon, keys)| {
            let mut ks: Vec<String> = keys.iter().map(|k| (*k).to_owned()).collect();
            ks.extend(t(&format!("notes.cmd.{kind}.keys")).split(',').map(str::to_owned));
            Cmd { kind, name: t(&format!("notes.cmd.{kind}.name")), hint: t(&format!("notes.cmd.{kind}.hint")), icon, keys: ks }
        })
        .collect()
}

fn matching(q: &str) -> Vec<Cmd> {
    let all = commands();
    if q.is_empty() {
        return all;
    }
    let rank = |c: &Cmd| {
        let name = c.name.to_lowercase();
        if name.starts_with(q) || c.keys.iter().any(|k| k == q) {
            0
        } else if c.keys.iter().any(|k| k.starts_with(q)) || name.split([' ', '-']).any(|w| w.starts_with(q)) {
            1
        } else if name.contains(q) {
            2
        } else {
            9
        }
    };
    let mut ranked: Vec<(i32, Cmd)> = all.into_iter().map(|c| (rank(&c), c)).filter(|(r, _)| *r < 9).collect();
    ranked.sort_by_key(|(r, _)| *r);
    ranked.into_iter().map(|(_, c)| c).collect()
}

impl NoteEditor {
    /// After a letter: a "/" at a word's start with what follows it opens the menu (or keeps it up to date).
    pub(crate) fn update_slash(&mut self, cx: &mut Context<Self>) {
        let b = &self.blocks[self.caret.b];
        if self.selection().is_some() || b.kind == "code" || !b.has_text() {
            return self.close_slash();
        }
        let before = slice16(&b.text, 0, self.caret.at);
        let Some(slash) = before.rfind('/') else { return self.close_slash() };
        let (head, q) = (&before[..slash], &before[slash + 1..]);
        let ok = (head.is_empty() || head.ends_with(char::is_whitespace)) && q.chars().count() <= 20 && !q.contains(char::is_whitespace) && !q.contains('/');
        if !ok {
            return self.close_slash();
        }
        let q = q.to_lowercase();
        let items = matching(&q);
        // A long word nothing matches is text that has a "/" in it, not a command.
        if items.is_empty() && q.chars().count() > 6 {
            return self.close_slash();
        }
        let same = self.slash.as_ref().is_some_and(|s| s.block == self.caret.b && s.q == q);
        let active = if same { self.slash.as_ref().map_or(0, |s| s.active) } else { 0 };
        let from = len16(head);
        self.slash = Some(Slash { block: self.caret.b, from, q, items, active });
        cx.notify();
    }

    pub(crate) fn close_slash(&mut self) {
        self.slash = None;
    }

    /// The keys the open menu takes. False lets the block have them.
    pub(crate) fn slash_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(s) = self.slash.as_mut() else { return false };
        match key {
            "down" | "up" if !s.items.is_empty() => {
                let n = s.items.len() as isize;
                s.active = (s.active as isize + if key == "down" { 1 } else { -1 }).rem_euclid(n) as usize;
                cx.notify();
                true
            }
            "enter" | "tab" if !s.items.is_empty() => {
                let i = s.active;
                self.choose(i, window, cx);
                true
            }
            "escape" => {
                self.slash = None;
                cx.notify();
                true
            }
            _ => false,
        }
    }

    pub(crate) fn choose(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.slash.take() else { return };
        let Some(cmd) = s.items.get(i).cloned() else { return };
        let b = &self.blocks[s.block];
        let (id, from) = (b.id.clone(), s.from);
        let to = self.caret.at.max(from);
        self.caret.b = s.block;
        // The slash and what was typed after it go; the block becomes what was asked.
        self.lib.typed();
        self.edit(|d| {
            d.stop_capturing();
            d.text_delete(&id, from, to - from);
        });
        self.reload();
        self.caret.at = from;
        self.anchor = None;
        if cmd.kind == "file" {
            self.pick_files(window, cx);
        } else {
            self.retype(cmd.kind, cx);
        }
        self.reveal(window);
        cx.notify();
    }

    pub(crate) fn render_slash(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.slash.as_ref()?;
        let at = self.caret_win.unwrap_or_else(|| point(px(40.0), px(40.0)));
        let list = div()
            .id("slash")
            .occlude()
            .w(em(21.5))
            .max_h(em(25.0))
            .overflow_y_scroll()
            .p(em(0.3))
            .rounded(em(0.65))
            .border_1()
            .border_color(ca("accent", 0.45))
            .bg(c("panel"))
            .shadow_lg()
            .text_color(c("txt"))
            .child(if s.items.is_empty() {
                div().px(em(0.7)).py(em(0.5)).text_color(c("dim")).child(t("notes.menu.none")).into_any_element()
            } else {
                div()
                    .child(div().px(em(0.7)).pt(em(0.4)).pb(em(0.3)).text_color(c("dim2")).text_size(em(0.8)).child(t("notes.menu.basic").to_uppercase()))
                    .children(s.items.iter().enumerate().map(|(i, cmd)| {
                        let on = i == s.active;
                        div()
                            .id(("slash-item", i))
                            .flex()
                            .items_center()
                            .gap(em(0.75))
                            .px(em(0.6))
                            .py(em(0.3))
                            .rounded(em(0.4))
                            .cursor_pointer()
                            .when(on, |d| d.bg(ca("accent", 0.18)))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| this.choose(i, window, cx)))
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(em(2.5))
                                    .rounded(em(0.35))
                                    .border_1()
                                    .border_color(if on { c("accent") } else { crate::line() })
                                    .bg(black().opacity(0.3))
                                    .text_color(if on { c("accent") } else { c("hi") })
                                    .font_weight(FontWeight::BOLD)
                                    .child(cmd.icon),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(cmd.name.clone()))
                                    .child(div().text_color(c("dim")).text_size(em(0.88)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(cmd.hint.clone())),
                            )
                    }))
                    .into_any_element()
            });
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.0)).child(list)).with_priority(2).into_any_element())
    }
}
