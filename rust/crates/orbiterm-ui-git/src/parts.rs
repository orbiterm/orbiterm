//! The small pieces the screens share: action labels, file icons, the card with its lit corners.

use orbiterm_ui::codicon::ci;
use orbiterm_ui::hand::{self, Looks};
use crate::look::{self, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::menu::ButtonPlace;
use orbiterm_ui::{c, line, tip};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// An action label of the toolbars: an icon with the tooltip that names it, brighter under the mouse. Give it `act`.
pub fn al(id: impl Into<ElementId>, name: &str, label: String) -> Stateful<Div> {
    bare(id, label).child(hot(ci(name, look::icon_color())))
}

/// The same around whatever it is given.
pub fn bare(id: impl Into<ElementId>, label: String) -> Stateful<Div> {
    let label = SharedString::from(label);
    div()
        .id(id)
        .group("al")
        .flex()
        .flex_none()
        .items_center()
        .p(u(3.0))
        .rounded(u(6.0))
        .cursor_pointer()
        .aria_label(label.clone())
        .tooltip(tip(label))
        .hover(|s| s.bg(look::tool_hover()))
}

/// An icon that lights up with the label around it.
pub fn hot(icon: Div) -> Div {
    icon.group_hover("al", |s| s.text_color(look::icon_hi()))
}

/// A toggle: an action label whose icon is lit while it is on.
pub fn al_toggle(id: impl Into<ElementId>, name: &str, label: String, on: bool) -> Stateful<Div> {
    match on {
        true if hand::own() => bare(id, label).text_color(hand::on()).as_key().bg(look::selected()).child(ci(name, hand::on())),
        true => bare(id, label).bg(look::selected()).child(ci(name, c("accent"))),
        _ => al(id, name, label),
    }
}

/// What a button in a row or a header does: the row under it doesn't take the click too.
pub trait Act: StatefulInteractiveElement + Sized {
    fn act<V: 'static>(self, cx: &Context<V>, f: impl Fn(&mut V, &ClickEvent, &mut Window, &mut Context<V>) + 'static) -> Self {
        self.on_click(cx.listener(move |this, ev, window, cx| {
            cx.stop_propagation();
            f(this, ev, window, cx)
        }))
    }

    /// `act` for a button with a menu: `f` gets the button's left bottom corner, where the menu hangs.
    fn act_menu<V: 'static>(self, cx: &Context<V>, f: impl Fn(&mut V, Point<Pixels>, &mut Window, &mut Context<V>) + 'static) -> Self
    where
        Self: ParentElement + Styled,
    {
        let place = ButtonPlace::default();
        self.relative().child(place.mark()).act(cx, move |this, _, window, cx| f(this, place.below(px(0.0)), window, cx))
    }
}
impl<T: StatefulInteractiveElement> Act for T {}

thread_local! {
    static ICONS: RefCell<HashMap<&'static str, Arc<Image>>> = RefCell::new(HashMap::new());
}

/// A file's icon of the Material Icon Theme, 16 px.
pub fn file_icon(path: &str) -> impl IntoElement {
    let name = orbiterm_git::file_icons::icon_for(path);
    let image = ICONS.with(|m| {
        m.borrow_mut()
            .entry(name)
            .or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Svg, orbiterm_git::file_icons::svg(name).unwrap_or("").as_bytes().to_vec())))
            .clone()
    });
    div().flex_none().w(u(16.0)).h(u(22.0)).mr(u(6.0)).flex().items_center().child(img(image).size(u(16.0)))
}

/// One of the page's two panels: its frame. `shape::brackets` go in last, over everything. `open`: its first row holds its name or tabs.
pub fn frame(open: bool) -> Div {
    if hand::own() {
        return crate::own::card(open);
    }
    div().relative().flex().min_w_0().min_h_0().border_1().border_color(line())
}

/// A count in a round badge (Changes: 12).
pub fn count_badge(n: usize) -> Div {
    if hand::own() {
        return div().flex_none().pr(u(4.0)).text_color(c("amber")).text_size(u(11.0)).font_weight(FontWeight::BOLD).child(n.to_string());
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(u(19.0))
        .h(u(19.0))
        .px(u(6.0))
        .rounded_full()
        .bg(c("accent"))
        .text_color(c("ink"))
        .text_size(u(10.0))
        .line_height(u(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(n.to_string())
}

/// A list forgets the heights its rows were said to have whenever its width changes (the first draw too), and then takes
/// what it hasn't drawn for nothing: its height and its jumps come out wrong. This, drawn after the list, says them again.
#[derive(Clone, Default)]
pub struct Heights(Rc<Cell<f32>>);

impl Heights {
    pub fn keep<V: 'static>(&self, list: &ListState, row: f32, cx: &Context<V>) -> impl IntoElement + use<V> {
        let (width, list, view) = (self.0.clone(), list.clone(), cx.weak_entity());
        canvas(
            move |_, _, cx| {
                let now = f32::from(list.viewport_bounds().size.width);
                if width.replace(now) != now {
                    let _ = list.with_uniform_item_height(px(row));
                    // The rulers were drawn from the old ones.
                    cx.defer(move |cx| {
                        let _ = view.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
    }
}
