//! The "/" menu: the blocks one can make, found by what is typed after the slash.

use super::{floating, NoteEditor, Pos};
use crate::{c, ca, em};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_notes::util::{len16, slice16};
use orbiterm_ui::hand::{self, Looks};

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
    list: ScrollHandle,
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

/// The square with a command's sign.
fn tile(on: bool, u: f32) -> Div {
    if hand::own() {
        return div().flex().flex_none().items_center().justify_center().w(px(26.0 * u)).font_weight(FontWeight::BOLD).text_color(if on { hand::on() } else { c("sky") });
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(30.0 * u))
        .rounded(px(4.0 * u))
        .border_1()
        .border_color(if on { c("accent") } else { crate::line() })
        .bg(hand::well(0.3))
        .text_color(if on { c("accent") } else { c("hi") })
        .font_weight(FontWeight::BOLD)
}

impl NoteEditor {
    /// After a letter: a "/" at a word's start with what follows it opens the menu (or keeps it up to date).
    pub(crate) fn update_slash(&mut self) {
        let was = self.slash.take();
        let b = &self.blocks[self.caret.b];
        if self.selection().is_some() || self.marked.is_some() || b.kind == "code" || !b.has_text() {
            return;
        }
        let before = slice16(&b.text, 0, self.caret.at);
        let Some(slash) = before.rfind('/') else { return };
        let (head, q) = (&before[..slash], &before[slash + 1..]);
        if !(head.is_empty() || head.ends_with(char::is_whitespace)) || q.chars().count() > 20 || q.contains(char::is_whitespace) {
            return;
        }
        let q = q.to_lowercase();
        let items = matching(&q);
        // A long word nothing matches is text that has a "/" in it, not a command.
        if items.is_empty() && q.chars().count() > 6 {
            return;
        }
        let active = was.filter(|s| s.block == self.caret.b && s.q == q).map_or(0, |s| s.active);
        let list = ScrollHandle::new();
        self.slash = Some(Slash { block: self.caret.b, from: len16(head), q, items, active, list });
    }

    /// The keys the open menu takes. False lets the block have them.
    pub(crate) fn slash_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(s) = self.slash.as_mut() else { return false };
        match key {
            "down" | "up" => {
                let n = s.items.len() as isize;
                if n == 0 {
                    return true;
                }
                s.active = (s.active as isize + if key == "down" { 1 } else { -1 }).rem_euclid(n) as usize;
                // (The heading is the list's first child.)
                s.list.scroll_to_item(if s.active == 0 { 0 } else { s.active + 1 });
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
        let (Some(cmd), Some(b)) = (s.items.get(i), self.blocks.get(s.block)) else { return };
        let (id, from, to) = (b.id.clone(), s.from, self.caret.at.max(s.from));
        // The slash and what was typed after it go; the block becomes what was asked.
        self.lib.typed();
        self.edit(|d| {
            d.stop_capturing();
            d.text_delete(&id, from, to - from);
        });
        self.reload_block(s.block);
        self.set_caret(Pos { b: s.block, at: from }, false);
        self.after_edit(cx);
        if cmd.kind == "file" {
            self.pick_files(cx);
        } else {
            self.retype(cmd.kind, cx);
        }
        self.reveal(window);
    }

    pub(crate) fn render_slash(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let block = self.slash.as_ref().map(|s| s.block)?;
        if block >= self.blocks.len() || f32::from(self.area.size.height) <= 0.0 {
            return None;
        }
        let (x, letters, foot) = self.letters_at(Pos { b: block, at: self.caret.at }, window);
        let u = self.unit;
        let s = self.slash.as_ref()?;
        let rows = s.items.iter().enumerate().map(|(i, cmd)| {
            let on = i == s.active;
            div()
                .id(("slash-item", i))
                .flex()
                .items_center()
                .gap(px(9.0 * u))
                .px(px(8.0 * u))
                .py(px(4.0 * u))
                .rounded(px(5.0 * u))
                .cursor_pointer()
                .role(Role::ListBoxOption)
                .aria_selected(on)
                .aria_label(cmd.name.clone())
                .when(on, |d| d.bg(hand::pick(0.18)))
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if let Some(s) = this.slash.as_mut().filter(|s| s.active != i) {
                        s.active = i;
                        cx.notify();
                    }
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| this.choose(i, window, cx)))
                .child(tile(on, u).child(cmd.icon))
                .child(
                    div()
                        .min_w_0()
                        .child(div().text_color(if on { hand::either(c("hi"), hand::on()) } else { c("hi") }).font_weight(FontWeight::SEMIBOLD).line_height(px((16.2 * u).floor())).child(cmd.name.clone()))
                        .child(orbiterm_ui::one_line(cmd.hint.clone()).text_color(c(hand::either("dim", "txt3"))).text_size(px(10.5 * u)).line_height(px((14.175 * u).floor()))),
                )
        });
        let rows: Vec<_> = rows.collect();
        let list = div()
            .id("slash")
            .occlude()
            .role(Role::ListBox)
            .aria_label(t("notes.menu.basic"))
            .w(px(270.0 * u))
            .max_h(px(320.0 * u))
            .track_scroll(&s.list)
            .overflow_y_scroll()
            .scroll_bar(orbiterm_ui::scroll::slim())
            .p(px(4.0 * u))
            .rounded(px(8.0 * u))
            .border_1()
            .border_color(hand::rim(0.45))
            .bg(crate::pop::ground())
            .shadow(vec![
                BoxShadow { color: ca("accent", 0.18), offset: point(px(0.0), px(0.0)), blur_radius: px(22.0 * u), spread_radius: px(0.0), inset: false },
                BoxShadow { color: black().opacity(0.6), offset: point(px(0.0), px(16.0 * u)), blur_radius: px(44.0 * u), spread_radius: px(0.0), inset: false },
            ])
            .as_float()
            .font_family(self.mono.clone())
            .text_size(em(1.0))
            .line_height(relative(1.35))
            .text_color(c("txt"))
            // A press on it leaves the caret in the block.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            });
        let list = if rows.is_empty() {
            list.child(div().px(em(0.7)).py(em(0.5)).text_color(c(hand::either("dim", "txt3"))).child(t("notes.menu.none")))
        } else {
            list.child(div().px(px(8.0 * u)).pt(px(5.0 * u)).pb(px(4.0 * u)).text_color(hand::either(c("dim2"), hand::heading(c("hi")))).when(hand::own(), |d| d.font_weight(FontWeight::BOLD)).text_size(px(10.0 * u)).line_height(px((13.5 * u).floor())).child(orbiterm_ui::shape::spaced(&orbiterm_ui::shape::upper(&t("notes.menu.basic")), if hand::characters() { 0.04 } else { 0.14 }))).children(rows)
        };
        // Under the letters, or over them where there is no room below.
        let height = px((if s.items.is_empty() { 40.0 } else { (32.0 + 38.0 * s.items.len() as f32).min(320.0) }) * u);
        let below = foot + px(4.0 * u);
        let top = if below + height > window.viewport_size().height - px(8.0 * u) { (letters - height - px(4.0 * u)).max(px(8.0 * u)) } else { below };
        Some(floating(point(x, top), px(8.0 * u), list))
    }
}
