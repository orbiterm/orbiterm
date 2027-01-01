//! The layouts to pick from (a tab of the Themes page) and what picking, copying and removing one does, wherever it is asked
//! for: done at once, with a way back in the note that tells it.

use crate::kit::u;
use crate::themes_page::{ThemesPage, framed};
use crate::{Changed, changed};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::layouts::{Copied, READY};
use orbiterm_base::{t, themes, tp};
use orbiterm_ui::layout::{Before, Layout, mini::mini, words};
use orbiterm_ui::line::CssFont;
use orbiterm_ui::{c, ca, icon_button, icons, layer, mono, shape, sound};

/// The layouts in the order of their cards: the ready ones, then the copied ones.
pub(crate) fn ids(cx: &mut App) -> Vec<String> {
    let layout = Layout::global(cx);
    READY.iter().map(|id| (*id).to_owned()).chain(layout.read(cx).copies().iter().map(Copied::id)).collect()
}

pub(crate) fn wear(id: &str, cx: &mut App) {
    let layout = Layout::global(cx);
    if layout.read(cx).on() == id {
        return;
    }
    let name = named(id, layout.read(cx).copies()).0;
    let before = layout.update(cx, |l, cx| l.wear(id, cx));
    told(tp("layout.worn", &[("name", &name)]), before, cx);
}

/// Copies the layout of somebody, as they have it now, and shows it.
pub fn copy(theirs: Copied, cx: &mut App) {
    let by = theirs.by.clone();
    match Layout::global(cx).update(cx, |l, cx| l.copy(theirs, cx)) {
        Some(before) => told(tp("layout.copied", &[("name", &by)]), before, cx),
        None => layer::toast_error(t("layout.full"), cx),
    }
}

/// Removes a copied layout; a ready one stays.
pub(crate) fn forget(id: &str, cx: &mut App) {
    if READY.contains(&id) {
        return;
    }
    let before = Layout::global(cx).update(cx, |l, cx| l.forget(id, cx));
    told(t("layout.forgotten"), before, cx);
}

fn told(text: String, before: Before, cx: &mut App) {
    let theme = before.theme().to_owned();
    let recolor = move |was: &str, cx: &mut App| {
        if themes::chosen().spec.id != was { changed(Changed::Theme, cx) } else { cx.refresh_windows() }
    };
    sound::play("theme-kept");
    recolor(&theme, cx);
    layer::toast_undo(
        text,
        t("layout.undo"),
        move |_, cx| {
            let was = themes::chosen().spec.id.clone();
            Layout::global(cx).update(cx, |l, cx| l.take_back(before.clone(), cx));
            recolor(&was, cx);
        },
        cx,
    );
}

/// A layout's name and the line under it: whose it was, for a copied one.
fn named(id: &str, copies: &[Copied]) -> (String, String) {
    match copies.iter().find(|x| x.id() == id) {
        Some(x) => (format!("{} \u{b7} {}", x.by, words(&x.of).0), tp("layout.copyOf", &[("name", &x.by)])),
        None => words(id),
    }
}

/// One layout: its picture in the colours it is worn with, its name, and what it is for.
pub(crate) fn card(i: usize, id: String, lit: bool, cx: &mut Context<ThemesPage>) -> AnyElement {
    let layout = Layout::global(cx);
    let (on, of, worn, (name, about)) = {
        let l = layout.read(cx);
        (l.on() == id, l.of(&id).to_owned(), l.look(&id), named(&id, l.copies()))
    };
    let copied = !READY.contains(&id.as_str());
    let drop = (copied && lit).then(|| {
        let id = id.clone();
        div().absolute().top(u(6.0)).right(u(6.0)).child(
            icon_button("layout-forget", icons::CLOSE, t("layout.forget"))
                .text_color(c("hi"))
                .bg(ca("bg", 0.85))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    forget(&id, cx);
                }),
        )
    });
    let mut picture = div().relative().w_full().overflow_hidden().rounded(u(6.0)).border_1().child(mini(&of, &worn, 1.15)).children(drop);
    picture.style().aspect_ratio = Some(1.6);
    div()
        .id(("layout", i))
        .flex()
        .flex_col()
        .gap(u(6.0))
        .min_w_0()
        .max_w(u(460.0))
        .cursor(shape::pointer())
        .role(Role::Button)
        .aria_label(if on { format!("{name} \u{b7} {}", t("cloud.themes.active")) } else { format!("{name} \u{b7} {about}") })
        .on_hover(cx.listener(move |p, over: &bool, _, cx| p.point(i, *over, cx)))
        .on_click(move |_, _, cx| wear(&id, cx))
        .child(framed(picture, c("accent"), on, lit))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(u(2.0))
                .px(u(2.0))
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(u(6.0))
                        .css_font(mono(), 12.0)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(if on || lit { "hi" } else { "txt" }))
                        .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                        .when(on, |d| d.child(shape::spaced(&t("cloud.themes.active"), 0.1).flex_none().mb(u(1.0)).css_font(mono(), 9.0).text_color(c("accent")))),
                )
                .child(div().css_font(mono(), 11.0).text_color(c("dim")).overflow_hidden().text_ellipsis().whitespace_nowrap().child(about)),
        )
        .into_any_element()
}
