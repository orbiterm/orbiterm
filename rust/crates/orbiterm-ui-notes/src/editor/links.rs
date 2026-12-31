//! The box under a link (its address, Edit, Open, Unlink) or under selected words (make them a link).

use super::{floating, geom, NoteEditor, Pos};
use crate::{c, ca, em, pt};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEditorStyle, InputEvent, InputState};
use orbiterm_base::t;
use orbiterm_notes::markdown::{self, Link};
use orbiterm_notes::secrets;
use orbiterm_notes::util::{len16, slice16};
use orbiterm_ui::hand::{self, Looks};

/// What the box is for: a place in a block's text, and the link there.
#[derive(Clone)]
pub(crate) struct LinkAt {
    b: usize,
    s: usize,
    e: usize,
    link: Option<Link>,
}

/// The address being typed.
pub(crate) struct LinkInput {
    at: LinkAt,
    input: Entity<InputState>,
    bad: bool,
    _sub: Subscription,
}

/// An address as it is read: without its scheme and "www.".
fn short(href: &str) -> String {
    let s = href.strip_prefix("https://").or_else(|| href.strip_prefix("http://")).unwrap_or(href);
    let s = s.strip_prefix("www.").unwrap_or(s);
    s.strip_suffix('/').unwrap_or(s).to_owned()
}

impl NoteEditor {
    fn link_at(&self) -> Option<LinkAt> {
        if self.bsel.is_some() || self.across().is_some() || self.marked.is_some() {
            return None;
        }
        let b = self.caret.b;
        let block = &self.blocks[b];
        if block.kind == "code" {
            return None;
        }
        let (s, e) = self.selection().map_or((self.caret.at, self.caret.at), |(a, z)| (a.at, z.at));
        let masks = secrets::masks(&block.text, &block.hide, &block.show);
        let link = markdown::links_in(&block.text, &masks).into_iter().find(|k| {
            let (from, to) = if k.md { (k.ts, k.te) } else { (k.s, k.e) };
            if s == e { s >= k.s && s <= k.e } else { s >= from && e <= to }
        });
        match &link {
            None => self.words_of_link(b, s, e).map(|_| LinkAt { b, s, e, link: None }),
            // A bare address is changed as text.
            Some(k) if !k.md => None,
            Some(_) => Some(LinkAt { b, s, e, link }),
        }
    }

    /// ⌘K, or Edit in the box: the address to type.
    pub fn open_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.link_at().filter(|_| !self.locked()) else { return };
        let now = at.link.as_ref().map(|k| {
            // As it is written, not as it is opened.
            let md = slice16(&self.blocks[at.b].text, k.te + 2, k.e - 1);
            if md.is_empty() { k.href.clone() } else { md.to_owned() }
        });
        let input = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("notes.link.ph")).default_value(now.unwrap_or_default()));
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.set_link(window, cx),
            InputEvent::Change => {
                if let Some(l) = this.link.as_mut().filter(|l| l.bad) {
                    l.bad = false;
                    cx.notify();
                }
            }
            _ => {}
        });
        input.update(cx, |i, cx| {
            i.set_editor_style(hand::typed(InputEditorStyle { foreground: c("hi"), muted_foreground: orbiterm_ui::plain_hint(), ..InputEditorStyle::default() }));
            i.focus(window, cx);
            i.select_all(window, cx);
        });
        self.link = Some(LinkInput { at, input, bad: false, _sub: sub });
        self.capsule = None;
        cx.notify();
    }

    /// Put away; the caret (or the selection) is where it was.
    pub(crate) fn close_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.link.take().is_some() {
            self.focus(window, cx);
            cx.notify();
        }
    }

    fn set_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = self.link.as_mut() else { return };
        let raw = l.input.read(cx).value().to_string();
        let address = if raw.trim().is_empty() { Some(String::new()) } else { markdown::address_of(&raw) };
        let Some(address) = address else {
            l.bad = true;
            return cx.notify();
        };
        let at = l.at.clone();
        self.relink(&at, &address, window, cx);
    }

    /// The words of `at` linked to `address`, or plain again when that is empty.
    fn relink(&mut self, at: &LinkAt, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_link(window, cx);
        let text = &self.blocks[at.b].text;
        let (s, e, words) = match &at.link {
            Some(k) => (k.s, k.e, slice16(text, k.ts, k.te)),
            None => (at.s, at.e, slice16(text, at.s, at.e)),
        };
        let made = if address.is_empty() { words.to_owned() } else { format!("[{words}]({address})") };
        if made == slice16(text, s, e) {
            return;
        }
        self.put_link(at.b, s, e, &made, window, cx);
    }

    pub(crate) fn put_link(&mut self, b: usize, s: usize, e: usize, made: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.blocks[b].id.clone();
        self.lib.typed();
        self.edit(|d| {
            d.stop_capturing();
            d.text_replace(&id, s, e, made);
        });
        self.reload_block(b);
        self.set_caret(Pos { b, at: s + len16(made) }, false);
        self.after_edit(cx);
        self.reveal(window);
    }

    /// Opens a link in the browser (only http, https and mail addresses get this far).
    pub(crate) fn open_href(&self, href: &str, cx: &mut Context<Self>) {
        if let Some(url) = markdown::safe_href(href) {
            cx.open_url(&url);
        }
    }

    /// Over each link in view: where it goes.
    pub(crate) fn link_tips(&self) -> Vec<AnyElement> {
        let mut out = Vec::new();
        for (i, _, s) in self.vis.iter().filter(|_| self.drag.is_none()) {
            let Some(b) = self.blocks.get(*i).filter(|b| self.cache.get(&b.id).is_some_and(|c| std::rc::Rc::ptr_eq(c, s))) else { continue };
            let g = geom(b, self.unit, *i == 0);
            let top = self.tops[*i] + g.top + g.pad_t;
            for k in &s.links {
                let (from, to) = if k.md { (k.ts, k.te) } else { (k.s, k.e) };
                for (x, y, w) in s.span_rects(&b.text, from, to) {
                    let at = self.on_window(g.x + x, top + y) - self.area.origin;
                    let tip = orbiterm_ui::tip(secrets::veil(&k.href));
                    out.push(div().id(("link-tip", out.len())).absolute().left(at.x).top(at.y).w(px(w)).h(px(s.line_h)).tooltip(tip).into_any_element());
                }
            }
        }
        out
    }

    /// The box at a link or at chosen words: the address in `input` (and whether it is a wrong one), or what can be done.
    fn link_box(&self, input: Option<(Entity<InputState>, bool)>, at: LinkAt, cx: &mut Context<Self>) -> Stateful<Div> {
        let btn = |id: &'static str, label: String| {
            let d = div().id(id).flex().items_center().flex_none().gap(pt(6.0)).px(pt(8.0)).py(pt(4.0)).rounded(pt(5.0)).cursor_pointer().whitespace_nowrap().aria_label(label.clone());
            if hand::own() { crate::pop::band_key(d) } else { d.text_color(c("txt")).hover(|s| s.bg(ca("accent", 0.18)).text_color(c("hi"))) }.child(label)
        };
        let unlink = |cx: &mut Context<Self>, at: LinkAt| btn("link-off", t("notes.link.unlink")).on_click(cx.listener(move |this, _, window, cx| this.relink(&at, "", window, cx)));
        let row = div()
            .id("link-box")
            .occlude()
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(3.0))
            .max_w(px(420.0 * self.unit))
            .rounded(pt(8.0))
            .border_1()
            .border_color(hand::rim(0.45))
            .bg(crate::pop::ground())
            .shadow(vec![BoxShadow::new(px(0.0), pt(10.0), black().opacity(0.55)).blur_radius(pt(30.0))])
            .as_float()
            .font_family(orbiterm_ui::mono())
            .text_size(pt(12.0))
            .line_height(crate::line_px(12.0, 1.3))
            .text_color(c("txt"))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            });
        match (input, &at.link) {
            (Some((input, bad)), link) => row
                .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_link(window, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w(pt(180.0))
                        .flex()
                        .items_center()
                        .h(pt(25.6))
                        .pt(pt(1.0))
                        .px(pt(8.0))
                        .rounded(pt(5.0))
                        .border_1()
                        .border_color(if bad { c("red") } else { hand::either(c("accent"), hand::on()) })
                        .bg(hand::well(0.3))
                        .as_field()
                        .text_color(c("hi"))
                        .id("link-field")
                        .role(Role::Group)
                        .aria_label(t("notes.link.aria"))
                        .child(Input::new(&input)),
                )
                .child(btn("link-add", t("notes.link.add")).on_click(cx.listener(|this, _, window, cx| this.set_link(window, cx))))
                .when(link.is_some(), |d| d.child(unlink(cx, at.clone()))),
            (None, Some(k)) => {
                // (An address may hold a key: it is shown as the note shows it.)
                let href = k.href.clone();
                // Streamer mode: the address is not shown (nor in a tip), only a bar.
                let hidden = crate::state::streamer(cx);
                let shown = if hidden { String::new() } else { short(&secrets::veil(&href)) };
                row.child(
                    orbiterm_ui::one_line(shown.clone())
                        .id("link-go")
                        .px(pt(8.0))
                        .py(pt(4.0))
                        .cursor_pointer()
                        .text_color(c(hand::either("accent", "sky")))
                        .aria_label(if hidden { t("notes.link.aria") } else { shown })
                        .when(hidden, |d| d.w(em(12.0)).h(em(0.9)).my(em(0.3)).mx(em(0.6)).rounded(em(0.4)).bg(ca("txt", 0.22)))
                        .when(!hidden, |d| d.tooltip(orbiterm_ui::tip(secrets::veil(&href))))
                        .on_click(cx.listener({
                            let href = href.clone();
                            move |this, _, _, cx| this.open_href(&href, cx)
                        })),
                )
                .child(btn("link-edit", t("common.edit")).on_click(cx.listener(|this, _, window, cx| this.open_link(window, cx))))
                .child(btn("link-open", t("common.open")).on_click(cx.listener(move |this, _, _, cx| this.open_href(&href, cx))))
                .child(unlink(cx, at.clone()))
            }
            (None, None) => row.child(
                btn("link-make", t("notes.link.link"))
                    .gap(pt(13.2))
                    .child(div().text_color(c(hand::either("dim", "txt3"))).child(if cfg!(target_os = "macos") { "⌘K" } else { "Ctrl+K" }))
                    .on_click(cx.listener(|this, _, window, cx| this.open_link(window, cx))),
            ),
        }
    }

    pub(crate) fn render_link(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if f32::from(self.area.size.height) <= 0.0 || self.menu.is_some() {
            return None;
        }
        let input = self.link.as_ref().map(|l| (l.input.clone(), l.bad));
        let at = match &self.link {
            Some(l) => l.at.clone(),
            None if self.drag.is_some() || self.link_off || self.locked() || self.away || self.slash.is_some() || !self.focus.is_focused(window) => return None,
            None => self.link_at()?,
        };
        let from = at.link.as_ref().map_or(at.s, |k| k.ts);
        let (x, letters, foot) = self.letters_at(Pos { b: at.b, at: from }, window);
        let h = pt(if input.is_some() { 33.6 } else { 31.0 });
        let row = self.link_box(input, at, cx);
        let (below, above) = (foot + pt(6.0), letters - pt(6.0) - h);
        let room = below + h < window.viewport_size().height || above < pt(4.0);
        Some(floating(point(x, if room { below } else { above }), pt(4.0), row))
    }
}
