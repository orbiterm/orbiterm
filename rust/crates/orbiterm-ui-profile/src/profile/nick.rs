//! The nickname's field and the moderation tag.
use super::*;

pub(super) enum NickEvent {
    Set(String),
    Cancel,
}

pub(super) struct NickPop {
    pub(super) at: Point<Pixels>,
    pub(super) field: Entity<InputState>,
    /// They have one already: it can be taken off.
    pub(super) had: bool,
    pub(super) _sub: Subscription,
}

impl EventEmitter<NickEvent> for NickPop {}

impl Render for NickPop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::common::act;
        use orbiterm_ui::controls::Look;
        use orbiterm_ui::hand::Looks;
        let row = div()
            .flex()
            .justify_end()
            .gap(u(6.0))
            .when(self.had, |d| d.child(act("nick-clear", t("profile.nick.clear"), Look::Plain).on_click(cx.listener(|_, _, _, cx| cx.emit(NickEvent::Set(String::new()))))))
            .child(act("nick-save", t("common.save"), Look::Main).on_click(cx.listener(|this, _, _, cx| this.save(cx))));
        let pop = div()
            .id("nick-pop")
            .occlude()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .w(u(260.0))
            .p(u(10.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(orbiterm_ui::line())
            .bg(c("panel"))
            .shadow_lg()
            .as_float()
            .font_family(sans())
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(NickEvent::Cancel);
                }
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(NickEvent::Cancel)))
            .child(orbiterm_ui::field(Input::new(&self.field)))
            .child(row);
        deferred(anchored().position(self.at).snap_to_window_with_margin(px(8.0)).child(pop)).with_priority(2)
    }
}

/// The second sign that the moderation mode is on (moderation.css `.md-tag`): a plate on terminal black slanted at both ends, an
/// orange cell with the `#`, then the word.
pub(super) fn moderation_tag() -> Div {
    if orbiterm_ui::hand::own() {
        let mark = div().text_color(orbiterm_ui::c("warn")).child("#");
        return div().flex().flex_none().items_center().gap(u(5.0)).text_color(orbiterm_ui::c("amber")).font_weight(FontWeight::BOLD).child(mark).child(orbiterm_ui::shape::spaced(&t("profile.admin.tag"), 0.04));
    }
    let (ground, cream) = (rgb(0x0f0907), rgb(0xfff1de));
    let slant = u(5.0);
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(5.0))
        .h_full()
        .ml(u(-4.0))
        .pl(u(10.0))
        .pr(u(12.0))
        .text_color(cream)
        .font_weight(FontWeight::BOLD)
        .child(
            canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    let slant = slant.to_pixels(window.rem_size());
                    let mut plate = PathBuilder::fill();
                    plate.move_to(point(b.left() + slant, b.top()));
                    plate.line_to(point(b.right(), b.top()));
                    plate.line_to(point(b.right() - slant, b.bottom()));
                    plate.line_to(point(b.left(), b.bottom()));
                    plate.close();
                    if let Ok(plate) = plate.build() {
                        window.paint_path(plate, ground);
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(div().relative().flex().items_center().justify_center().w(u(10.0)).h(u(13.0)).bg(rgb(0xff8a1a)).text_color(rgb(0x1a0d00)).font_weight(FontWeight::EXTRA_BOLD).line_height(relative(1.0)).child("#"))
        .child(orbiterm_ui::shape::spaced(&t("profile.admin.tag"), 0.04).relative())
}

impl NickPop {
    pub(super) fn new(at: Point<Pixels>, name: &str, nick: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let had = nick.is_some();
        let field = cx.new(|cx| InputState::new(window, cx).default_value(nick.unwrap_or_default()).placeholder(tp("profile.nick.placeholder", &[("name", name)])));
        let sub = cx.subscribe_in(&field, window, |this, field, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.save(cx),
            InputEvent::Change => {
                let v = field.read(cx).value();
                if v.chars().count() > social::NICKNAME_MAX {
                    let cut: String = v.chars().take(social::NICKNAME_MAX).collect();
                    field.update(cx, |f, cx| {
                        f.set_value(cut.clone(), window, cx);
                        f.set_selected_range(cut.len()..cut.len(), cx);
                    });
                }
            }
            _ => {}
        });
        field.update(cx, |f, cx| {
            f.focus(window, cx);
            f.select_all(window, cx);
        });
        NickPop { at, field, had, _sub: sub }
    }

    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        cx.emit(NickEvent::Set(self.field.read(cx).value().trim().to_owned()));
    }
}
