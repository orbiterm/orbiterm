//! The clipboard, the capsule over a masked value (copied without being shown) and the right-click menu.

use super::edit::Span;
use super::{NoteEditor, Pos};
use crate::{c, ca, glyph, pt};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_notes::util::{byte_of, len16, slice16};
use orbiterm_notes::{editor as ops, markdown, secrets};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::textmenu::{self, Edit};
use std::time::Duration;

/// The masked value the capsule is over.
pub(crate) struct Capsule {
    pub at: Span,
    /// The caret brought it, not the pointer.
    pub caret: bool,
    copied: bool,
    /// Puts it away (or "Copied" back) after a moment.
    later: Option<Task<()>>,
}

fn put(text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

impl NoteEditor {
    pub fn selected_text(&self) -> String {
        if let Some((a, z)) = self.bsel {
            return markdown::to_text(&self.blocks[..=z], a);
        }
        let Some((a, z)) = self.selection() else { return String::new() };
        if a.b == z.b {
            return self.copy_text(a.b, a.at, z.at);
        }
        let line = |i: usize| {
            let b = &self.blocks[i];
            match b.kind.as_str() {
                "divider" => "---",
                _ if i == a.b => slice16(&b.text, a.at, usize::MAX),
                _ if i == z.b => slice16(&b.text, 0, z.at),
                _ => b.text.as_str(),
            }
        };
        (a.b..=z.b).map(line).collect::<Vec<_>>().join("\n")
    }

    /// A selection for the clipboard: a link taken whole goes as its Markdown, one taken in part as its words.
    fn copy_text(&self, i: usize, a: usize, z: usize) -> String {
        let b = &self.blocks[i];
        let cut = |s: usize, e: usize| if e > s { slice16(&b.text, s, e) } else { "" };
        let mut out = String::new();
        let mut at = a;
        if b.kind != "code" {
            for k in markdown::links_in(&b.text, &secrets::masks(&b.text, &b.hide, &b.show)) {
                if !k.md || k.e <= a || k.s >= z || k.s >= a && k.e <= z {
                    continue;
                }
                out.push_str(cut(at, k.s));
                out.push_str(cut(a.max(k.ts).max(at), z.min(k.te)));
                at = z.min(k.e);
            }
        }
        out.push_str(cut(at, z));
        out
    }

    /// The whole of the masked value the caret is in, for ⌘C with nothing selected.
    fn secret_at_caret(&self) -> Option<String> {
        if self.selection().is_some() || self.bsel.is_some() {
            return None;
        }
        let b = self.blocks.get(self.caret.b)?;
        let (s, e, shown) = secrets::run_at(&b.text, &b.hide, &b.show, self.caret.at)?;
        (!shown).then(|| slice16(&b.text, s, e).to_owned())
    }

    pub fn copy(&mut self, cut: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = self.secret_at_caret().filter(|_| !cut) {
            return put(v, cx);
        }
        let text = self.selected_text();
        if text.is_empty() {
            return;
        }
        put(text, cx);
        if !cut || self.locked() {
            return;
        }
        if self.bsel.is_some() {
            self.clear_blocks(cx);
        } else {
            self.insert_text(None, "", false, window, cx);
        }
    }

    pub fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if let Some(item) = cx.read_from_clipboard() {
            self.paste_item(&item, crate::clipboard::html(), window, cx);
        }
    }

    /// What was copied, and the page it came from when it came from a browser (`html`).
    pub fn paste_item(&mut self, item: &ClipboardItem, html: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked() || self.paste_files(item, html.as_ref().is_some_and(|h| !h.is_empty()), cx) {
            return;
        }
        if let Some(text) = item.text() {
            // A page copied in a browser keeps its links (not in a code block, nor over whole blocks: those take the plain text).
            let in_code = self.selection().map_or(self.caret.b, |(a, _)| a.b);
            let plain = self.bsel.is_some() || self.blocks.get(in_code).is_none_or(|b| b.kind == "code");
            let linked = (!plain).then(|| html.and_then(|h| orbiterm_notes::pasted::html_text(&h))).flatten();
            self.paste_text(&linked.unwrap_or(text), window, cx);
        }
    }

    pub(crate) fn paste_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if text.is_empty() || self.locked() {
            return;
        }
        self.lib.typed();
        self.slash = None;
        if let Some((a, z)) = self.bsel.take() {
            // Pasted over whole blocks, the lines take their place.
            let ids: Vec<String> = self.blocks[a..=z].iter().map(|b| b.id.clone()).collect();
            let before = a.checked_sub(1).map(|i| self.blocks[i].id.clone());
            let made = markdown::from_text(&text);
            let last = made.iter().rev().find(|b| b.has_text()).map(|b| orbiterm_notes::document::Focus { id: b.id.clone(), at: len16(&b.text) });
            self.structural(cx, |d| {
                d.stop_capturing();
                d.remove(&ids);
                d.insert(before.as_deref(), &made);
                last
            });
            return self.reveal(window);
        }
        let (a, z) = self.selection().unwrap_or((self.caret, self.caret));
        if !self.blocks[a.b].has_text() {
            return;
        }
        let (id, last) = (self.blocks[a.b].id.clone(), self.blocks[z.b].id.clone());
        let words = if a.b == z.b { self.words_of_link(a.b, a.at, z.at) } else { None };
        let link = words.and_then(|words| {
            let raw = text.trim();
            let low = raw.to_ascii_lowercase();
            let address = !raw.contains(char::is_whitespace) && ["http://", "https://", "www.", "mailto:"].iter().any(|p| low.starts_with(p));
            Some(format!("[{words}]({})", address.then(|| markdown::address_of(raw))??))
        });
        // An address pasted over words makes them a link.
        if let Some(md) = link {
            return self.put_link(a.b, a.at, z.at, &md, window, cx);
        }
        self.structural(cx, |d| {
            d.stop_capturing();
            ops::take_out(d, (&id, a.at), (&last, z.at));
            ops::paste(d, &id, a.at, &text)
        });
        self.reveal(window);
    }

    // ---------- the capsule ----------

    /// The masked value at a place of the page, and where it is drawn.
    fn secret_under(&mut self, x: f32, y: f32, window: &mut Window) -> Option<Span> {
        if x < 0.0 || y < 0.0 || y > self.total() {
            return None;
        }
        let i = self.block_at_y(y);
        if !self.blocks[i].has_text() {
            return None;
        }
        let s = self.shaped(i, window);
        let g = super::geom(&self.blocks[i], self.unit, i == 0);
        let (px_, py_) = (x - g.x, y - self.tops[i] - g.top - g.pad_t);
        let text = &self.blocks[i].text;
        let run = s.masks.iter().find(|m| s.span_rects(text, m.s, m.e).iter().any(|(rx, ry, rw)| px_ >= *rx && px_ <= rx + rw && py_ >= *ry && py_ <= ry + s.line_h))?;
        Some((i, run.s, run.e))
    }

    /// The pointer moved: over a masked value the capsule comes, away from it it goes after a moment.
    pub(crate) fn capsule_hover(&mut self, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        match self.secret_under(x, y, window) {
            Some(at) => {
                if let Some(k) = self.capsule.as_mut().filter(|k| k.at == at) {
                    if !k.copied {
                        k.later = None;
                    }
                    return;
                }
                self.capsule = Some(Capsule { at, caret: false, copied: false, later: None });
                cx.notify();
            }
            None if self.capsule.as_ref().is_some_and(|k| !k.caret && k.later.is_none()) => self.capsule_away(cx),
            None => {}
        }
    }

    fn capsule_away(&mut self, cx: &mut Context<Self>) {
        let later = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(220)).await;
            let _ = this.update(cx, |ed, cx| {
                ed.capsule = None;
                cx.notify();
            });
        });
        if let Some(k) = self.capsule.as_mut() {
            k.later = Some(later);
        }
    }

    /// The caret in a masked value brings the capsule; out of it, the one it brought goes.
    fn capsule_at_caret(&mut self, window: &Window) {
        let b = &self.blocks[self.caret.b];
        let here = (self.anchor.is_none() && self.bsel.is_none() && self.marked.is_none() && self.drag.is_none() && !self.link_off && !self.away && self.focus.is_focused(window))
            .then(|| secrets::run_at(&b.text, &b.hide, &b.show, self.caret.at).filter(|r| !r.2))
            .flatten()
            .map(|(s, e, _)| (self.caret.b, s, e));
        match (here, &self.capsule) {
            (Some(at), k) if k.as_ref().is_none_or(|k| k.at != at) => self.capsule = Some(Capsule { at, caret: true, copied: false, later: None }),
            (None, Some(k)) if k.caret => self.capsule = None,
            _ => {}
        }
    }

    /// What the hidden value says when it is pointed at: how to show it, or that it is hidden for everyone in the note.
    pub(crate) fn secret_tip(&mut self, window: &mut Window) -> Vec<AnyElement> {
        let Some((b, s, e)) = self.capsule.as_ref().map(|k| k.at) else { return Vec::new() };
        if self.blocks.get(b).is_none_or(|x| len16(&x.text) < e) || !self.blocks[b].has_text() {
            return Vec::new();
        }
        let shaped = self.shaped(b, window);
        let Some(run) = shaped.masks.iter().find(|m| m.s == s && m.e == e) else { return Vec::new() };
        let tip = t(if run.man { "notes.secret.tipHidden" } else { "notes.secret.tip" });
        let rects = shaped.span_rects(&self.blocks[b].text, s, e);
        let lh = shaped.line_h;
        let g = super::geom(&self.blocks[b], self.unit, b == 0);
        let top = self.tops[b] + g.top + g.pad_t;
        rects
            .into_iter()
            .enumerate()
            .map(|(i, (rx, ry, rw))| {
                let at = self.on_window(g.x + rx, top + ry) - self.area.origin;
                div().id(("secret-tip", i)).absolute().left(at.x).top(at.y).w(px(rw)).h(px(lh)).tooltip(orbiterm_ui::tip(tip.clone())).into_any_element()
            })
            .collect()
    }

    pub(crate) fn render_capsule(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if f32::from(self.area.size.height) <= 0.0 || self.menu.is_some() {
            return None;
        }
        self.capsule_at_caret(window);
        let k = self.capsule.as_ref()?;
        let ((b, s, e), copied) = (k.at, k.copied);
        if self.blocks.get(b).is_none_or(|b| len16(&b.text) < e) {
            self.capsule = None;
            return None;
        }
        let (x, y, lh) = self.place_of(Pos { b, at: s }, window);
        let at = self.on_window(x, y);
        if at.y < self.area.origin.y || at.y > self.area.origin.y + self.area.size.height {
            return None;
        }
        let btn = |id: &'static str, icon: Div, label: String, done: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(pt(5.0))
                .px(pt(10.0))
                .py(pt(3.0))
                .rounded_full()
                .cursor_pointer()
                .aria_label(label.clone())
                .map(|d| if hand::own() { crate::pop::band_key(d) } else { d.text_color(c("txt")).hover(|s| s.bg(ca("accent", 0.16)).text_color(c("hi"))) })
                .when(done, |d| d.text_color(c("green")))
                .child(icon)
                .child(label)
        };
        let (icon, label) = if copied { (glyph::sign(glyph::TICK, 13.0), "notes.secret.copied") } else { (glyph::sign(glyph::COPY, 13.0), "notes.secret.copy") };
        let bar = div()
            .id("secret-capsule")
            .occlude()
            .flex()
            .gap(px(2.0))
            .p(px(3.0))
            .rounded_full()
            .border_1()
            .border_color(hand::rim(0.45))
            .bg(crate::pop::ground())
            .shadow(vec![BoxShadow::new(px(0.0), pt(8.0), black().opacity(0.5)).blur_radius(pt(24.0))])
            .as_float()
            .font_family(orbiterm_ui::mono())
            .text_size(pt(12.0))
            .line_height(pt(15.6))
            // A press on it leaves the caret and the selection where they are.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_hover(cx.listener(|this, over: &bool, _, cx| match this.capsule.as_mut() {
                Some(k) if *over && !k.copied => k.later = None,
                Some(k) if !*over && !k.caret => this.capsule_away(cx),
                _ => {}
            }))
            .child(btn("cap-copy", icon, t(label), copied).on_click(cx.listener(move |this, _, _, cx| {
                let Some(text) = this.blocks.get(b).map(|x| slice16(&x.text, s, e).to_owned()) else { return };
                put(text, cx);
                let later = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(1500)).await;
                    let _ = this.update(cx, |ed, cx| {
                        if let Some(k) = ed.capsule.as_mut() {
                            (k.copied, k.later) = (false, None);
                        }
                        cx.notify();
                    });
                });
                if let Some(k) = this.capsule.as_mut() {
                    (k.copied, k.later) = (true, Some(later));
                }
                cx.notify();
            })))
            .when(!self.locked(), |d| {
                d.child(btn("cap-show", glyph::sign(glyph::EYE, 13.0), t("notes.secret.show"), false).on_click(cx.listener(move |this, _, _, cx| {
                    this.capsule = None;
                    this.set_hidden(&[(b, s, e)], false, cx);
                })))
            });
        let h = px(30.0 * self.unit);
        // 6 px from the letters, not from their line.
        let (middle, letters) = (at.y + px(lh / 2.0), px(super::geom(&self.blocks[b], self.unit, b == 0).font_px * 0.58));
        let above = middle - letters - h - px(6.0);
        let top = if above >= px(4.0) { above } else { middle + letters + px(6.0) };
        Some(deferred(anchored().position(point(at.x, top)).snap_to_window_with_margin(px(4.0)).child(bar)).with_priority(2).into_any_element())
    }

    // ---------- the right-click menu ----------

    pub(crate) fn context_menu(&mut self, at: Point<Pixels>, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let secret = self.secret_under(x, y, window);
        self.capsule = None;
        self.slash = None;
        if self.bsel.is_none() && secret.is_none() {
            self.point_at(x, y, window);
        }
        let this = cx.weak_entity();
        let act = |label: String, f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let this = this.clone();
            Item::new(label, move |window, cx| {
                let _ = this.update(cx, |ed, cx| f(ed, window, cx));
            })
        };
        let keys = if cfg!(target_os = "macos") { "⌘⇧H" } else { "Ctrl+Shift+H" };
        let hide_item = |spans: Vec<Span>, hide: bool| {
            let this = this.clone();
            let label = format!("{} {keys}", t(if hide { "notes.secret.hide" } else { "notes.secret.unhide" }));
            Item::new(label, move |_, cx| {
                let _ = this.update(cx, |ed, cx| ed.set_hidden(&spans, hide, cx));
            })
        };
        let mut items = Vec::new();
        if self.bsel.is_some() {
            items.push(act(t("common.copy"), |e, w, c| e.copy(false, w, c)));
        } else if let Some((b, s, e)) = secret {
            let value = slice16(&self.blocks[b].text, s, e).to_owned();
            items.push(Item::new(t("common.copy"), move |_, cx| put(value.clone(), cx)));
            if !self.locked() {
                items.push(hide_item(vec![(b, s, e)], false));
            }
        } else if self.selection().is_some() {
            if !self.locked() {
                items.push(act(t("notes.secret.cut"), |e, w, c| e.copy(true, w, c)));
            }
            items.push(act(t("common.copy"), |e, w, c| e.copy(false, w, c)));
            let spans = self.hide_spans();
            if !self.locked() && !spans.is_empty() {
                let hide = !self.all_masked(&spans);
                items.push(hide_item(spans, hide));
            }
        }
        // Nothing to hide or show: the page leaves it to the system.
        let menu = if items.is_empty() {
            let edit = move |edit: Edit, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |ed, cx| match edit {
                    Edit::Cut | Edit::Copy => ed.copy(matches!(edit, Edit::Cut), window, cx),
                    Edit::Paste => ed.paste(window, cx),
                    Edit::SelectAll => ed.select_all(window, cx),
                });
            };
            Menu::system(textmenu::items(!self.locked(), false, edit), at, window, cx)
        } else {
            let menu = Menu::open(items, at, window, cx);
            menu.update(cx, |m, _| m.panel_look());
            menu
        };
        let sub = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
            this.menu = None;
            this.focus(window, cx);
            cx.notify();
        });
        self.menu = Some((menu, sub));
        cx.notify();
    }

    /// A right click beside what is selected: the word under it is, on the Mac, else the caret goes there.
    fn point_at(&mut self, x: f32, y: f32, window: &mut Window) {
        let p = self.text_near(x, y, window);
        if self.selection().is_some_and(|(a, z)| a <= p && p <= z) {
            return;
        }
        self.set_caret(p, false);
        let (s, e) = self.word_at(p);
        let word = self.blocks[p.b].text.get(byte_of(&self.blocks[p.b].text, s)..byte_of(&self.blocks[p.b].text, e)).is_some_and(|w| w.chars().any(char::is_alphanumeric));
        let (left, ..) = self.place_of(Pos { b: p.b, at: s }, window);
        let (right, ..) = self.place_of(Pos { b: p.b, at: e }, window);
        if cfg!(target_os = "macos") && word && x >= left && x <= right.max(left) {
            self.set_caret(Pos { b: p.b, at: e }, false);
            self.anchor = Some(Pos { b: p.b, at: s });
        }
    }

    /// The words of a selection that can be made a link: none of them brackets, on one line, in no link already.
    pub(crate) fn words_of_link(&self, b: usize, s: usize, e: usize) -> Option<String> {
        let block = &self.blocks[b];
        if e <= s || block.kind == "code" {
            return None;
        }
        let words = &block.text[byte_of(&block.text, s)..byte_of(&block.text, e)];
        let free = !words.contains(['[', ']', '\n']) && !markdown::scan(&block.text).iter().any(|k| k.s < e && k.e > s);
        free.then(|| words.to_owned())
    }
}
