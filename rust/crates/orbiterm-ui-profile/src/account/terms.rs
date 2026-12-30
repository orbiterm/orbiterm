//! The terms sheet asked once after signing in.
use super::*;

pub(super) static TERMS_SHOWN: AtomicBool = AtomicBool::new(false);

/// Once per launch: an account with a name that hasn't agreed to the Terms of now is asked ("not now" asks again at the next
/// launch and takes nothing away). Call it when the account is known and nothing else is asked.
pub fn ask_terms_once(info: &AccountInfo, window: &mut Window, cx: &mut App) {
    if info.name.as_deref().is_none_or(str::is_empty) || info.terms.accepted >= info.terms.current || TERMS_SHOWN.swap(true, Ordering::Relaxed) {
        return;
    }
    let version = info.terms.current;
    let view = cx.new(|cx| Terms { version, busy: false, focus: cx.focus_handle() });
    layer::sheet_veiled(view, askbox::VEIL, window, cx);
}

pub(super) struct Terms {
    /// The one the server says is of now.
    pub(super) version: i64,
    pub(super) busy: bool,
    /// "Not now" has the keyboard: the question comes by itself, and a stray Enter mustn't agree.
    pub(super) focus: FocusHandle,
}

impl Focusable for Terms {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Terms {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = askbox::size(window);
        let agree = askbox::button("agree", t("account.terms.agree"), Tone::Go);
        let agree = if self.busy { controls::off(agree) } else { agree.on_click(cx.listener(|this, _, window, cx| this.agree(window, cx))) };
        let delete = div()
            .id("delete")
            .role(Role::Button)
            .aria_label(t("account.terms.delete"))
            .tab_index(0)
            .cursor(pointer())
            .text_color(c("txt3"))
            .text_size(u(size * 0.9))
            .underline()
            .hover(|s| s.text_color(c("red")))
            .focus_visible(|s| s.text_color(c("red")))
            .child(t("account.terms.delete"))
            .on_click(|_, window, cx| {
                layer::close_sheet(window, cx);
                delete_data(window, cx);
            });
        askbox::over(t("account.terms.title"), 440.0, window)
            .child(askbox::text(format!("{} {}", t("account.terms.p1"), t("account.terms.p2"))).mb(u(10.0)))
            .child(div().flex().gap(u(size * 0.55)).mb(u(14.0)).text_color(c("txt3")).text_size(u(size * 0.92)).line_height(relative(1.5)).child(web("privacy").underline()).child("·").child(web("terms").underline()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(u(8.0))
                    .child(delete)
                    .child(askbox::buttons().ml_auto().child(askbox::button("later", t("account.notNow"), Tone::Plain).track_focus(&self.focus).on_click(|_, window, cx| layer::close_sheet(window, cx))).child(agree)),
            )
    }
}

impl Terms {
    pub(super) fn agree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let version = self.version;
        let task = online::ask(cx, move |c| account::accept_terms(c, version));
        cx.spawn_in(window, async move |this, cx| {
            let got = task.await;
            let _ = this.update_in(cx, |this, window, cx| match got {
                Ok(info) => {
                    mine(cx).update(cx, |m, cx| m.set_account(info, cx));
                    layer::close_view(cx.entity_id(), window, cx);
                }
                Err(e) => {
                    this.busy = false;
                    cx.notify();
                    layer::toast_error(err_text(&e.code), cx);
                }
            });
        })
        .detach();
    }
}
