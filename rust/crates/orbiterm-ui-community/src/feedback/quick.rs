//! The big view of an attached file (Quick Look): its name, its place among the files, the picture large, the facts, and
//! remove and done. ← → go through the files, space, Enter or Esc close it.

use super::compose::FeedbackWindow;
use super::files::Taken;
use super::parts::{self, rem};
use gpui::prelude::*;
use gpui::*;
use gpui_base::FocusTrapElement;
use orbiterm_base::{t, tp};
use orbiterm_cloud::feedback::Kind;
use orbiterm_ui::gradient::{Far, spot};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::notice::light;
use orbiterm_ui::scope::{self, cpx};
use orbiterm_ui::{self as ui, c, ca, layer};
use std::sync::Arc;

/// The longest side of the large picture.
const BIG: u32 = 1600;

pub struct QuickLook {
    owner: WeakEntity<FeedbackWindow>,
    id: u64,
    big: Option<Arc<RenderImage>>,
    focus: FocusHandle,
}

/// Opens the big view of the file `id` over the feedback window.
pub fn open(owner: WeakEntity<FeedbackWindow>, id: u64, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let mut q = QuickLook { owner, id, big: None, focus: cx.focus_handle() };
        q.load(cx);
        q
    });
    layer::sheet_deep(view, (0.66, 10.0), window, cx);
}

impl QuickLook {
    fn file(&self, cx: &App) -> Option<(Taken, usize, usize, bool)> {
        let w = self.owner.upgrade()?;
        let w = w.read(cx);
        let i = w.files().iter().position(|f| f.id == self.id)?;
        Some((w.files()[i].clone(), i, w.files().len(), w.locked()))
    }

    /// The large picture, made in the background.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.big = None;
        let Some((f, ..)) = self.file(cx) else { return };
        if f.kind != Kind::Image {
            return;
        }
        let id = self.id;
        let task = cx.background_spawn(async move { std::fs::read(&f.path).ok().and_then(|b| ui::pictures::decode(&b, BIG).ok()).map(Arc::new) });
        cx.spawn(async move |this, cx| {
            let big = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.id == id {
                    this.big = big;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(owner) = self.owner.upgrade() else { return };
        let ids: Vec<u64> = owner.read(cx).files().iter().map(|f| f.id).collect();
        let n = ids.len() as isize;
        let Some(i) = ids.iter().position(|x| *x == self.id) else { return };
        if n > 1 {
            self.id = ids[((i as isize + by).rem_euclid(n)) as usize];
            self.load(cx);
            cx.notify();
        }
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = self.owner.upgrade() else { return };
        let id = self.id;
        let Some(at) = owner.update(cx, |o, cx| o.remove(id, cx)) else { return };
        let rest: Vec<u64> = owner.read(cx).files().iter().map(|f| f.id).collect();
        match rest.get(at.min(rest.len().saturating_sub(1))) {
            Some(next) => {
                self.id = *next;
                self.load(cx);
                cx.notify();
            }
            None => layer::close_sheet(window, cx),
        }
    }
}

impl Focusable for QuickLook {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for QuickLook {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((f, i, n, locked)) = self.file(cx) else {
            return div().track_focus(&self.focus).into_any_element();
        };
        let meta = {
            let kind = parts::type_of(&f.name);
            let strong = (0..kind.len(), HighlightStyle { color: Some(c("txt")), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() });
            let facts = f.length().into_iter().chain(f.dim.map(|(w, h)| format!("{w} × {h}"))).chain([parts::size_text(f.size)]);
            let line = std::iter::once(kind).chain(facts).collect::<Vec<_>>().join(" · ");
            div().text_color(c("txt3")).child(StyledText::new(line).with_highlights([strong]))
        };
        let button = |id: &'static str, label: String| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .gap(rem(0.375))
                .h(rem(1.875))
                .min_w(rem(1.875))
                .px(rem(0.5))
                .rounded(rem(0.375))
                .border_1()
                .border_color(hand::rim(0.3))
                .text_color(c("txt"))
                .when(hand::own(), |d| d.border_color(transparent_black()).text_color(c("txt2")).as_key())
                .cursor(ui::shape::pointer())
                .role(Role::Button)
                .aria_label(label)
        };
        let nav_off = n < 2;
        let nav = |id: &'static str, icon: &'static str, label: String, by: isize, cx: &mut Context<Self>| {
            let b = button(id, label.clone()).child(parts::glyph(icon, 12.0, c("txt")));
            if nav_off { b.opacity(0.35).cursor_default() } else { b.on_click(cx.listener(move |this, _, _, cx| this.step(by, cx))) }
        };
        let wide = rem(58.0).min(window.viewport_size().width * 0.86);
        let high = rem(31.0).min(window.viewport_size().height * 0.64);
        let media = match (&f.kind, &self.big) {
            (Kind::Image, Some(big)) => {
                // As large as the picture itself, or as the view lets it be.
                let (pw, ph) = f.dim.map_or((1.0, 1.0), |(w, h)| (w.max(1) as f32, h.max(1) as f32));
                let k = ((wide - rem(2.0)) / px(pw)).min((high - rem(2.0)) / px(ph)).min(1.0);
                img(big.clone()).w(px(pw * k)).h(px(ph * k)).rounded(rem(0.25)).shadow(vec![
                    BoxShadow { offset: point(px(0.0), cpx(10.0)), ..light(black().opacity(0.6), 40.0) },
                    BoxShadow { spread_radius: cpx(1.0), ..light(parts::cream(0.08), 0.0) },
                ]).into_any_element()
            }
            (Kind::Image, None) => div().text_color(c("dim")).child(t("common.loading")).into_any_element(),
            // The app has no player of its own: the button plays it in the system's.
            (Kind::Video, _) => {
                let path = f.path.clone();
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(f.still.clone().map(|still| img(still).size_full().object_fit(ObjectFit::Contain)))
                    .child(
                        div().absolute().inset_0().flex().items_center().justify_center().child(
                            div()
                                .id("ql-play")
                                .size(rem(4.0))
                                .rounded_full()
                                .bg(c("bg").opacity(0.62))
                                .border_1()
                                .border_color(parts::cream(0.22))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(ui::shape::pointer())
                                .hover(|s| s.bg(c("bg").opacity(0.85)))
                                .aria_label(f.name.clone())
                                .child(parts::glyph(parts::PLAY, 22.0, white()).ml(cpx(3.0)))
                                .on_click(move |_, _, cx| cx.open_with_system(&path)),
                        ),
                    )
                    .into_any_element()
            }
        };
        let rm = button("ql-rm", t("cloud.feedback.remove")).border_color(ca("red", 0.38)).text_color(c("red-soft")).child(parts::glyph(parts::X, 12.0, c("red-soft"))).child(t("cloud.feedback.remove"));
        let rm = rm.when(hand::own(), |d| d.border_color(transparent_black()).text_color(c("red")).as_key());
        let rm = if locked { rm.cursor_default() } else { rm.hover(|s| s.bg(ca("red", hand::either(0.08, 0.12)))).on_click(cx.listener(|this, _, window, cx| this.remove(window, cx))) };
        let done = button("ql-done", t("cloud.feedback.done")).border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD).child(t("cloud.feedback.done")).on_click(|_, window, cx| layer::close_sheet(window, cx));

        let panel = div()
            .id("quick-look")
            .track_focus(&self.focus)
            .key_context("QuickLook")
            .role(Role::Dialog)
            .aria_label(f.name.clone())
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| match ev.keystroke.key.as_str() {
                "left" => {
                    this.step(-1, cx);
                    cx.stop_propagation();
                }
                "right" => {
                    this.step(1, cx);
                    cx.stop_propagation();
                }
                "space" | "enter" => {
                    layer::close_sheet(window, cx);
                    cx.stop_propagation();
                }
                "delete" | "backspace" => {
                    this.remove(window, cx);
                    cx.stop_propagation();
                }
                _ => {}
            }))
            .flex()
            .flex_col()
            .w(wide)
            .overflow_hidden()
            .rounded(rem(0.875))
            .bg(c("surface").opacity(0.96))
            .shadow(vec![
                BoxShadow { offset: point(px(0.0), cpx(40.0)), ..light(black().opacity(0.7), 120.0) },
                BoxShadow { spread_radius: cpx(1.0), ..light(ca("accent", 0.28), 0.0) },
                BoxShadow { offset: point(px(0.0), cpx(1.0)), inset: true, ..light(white().opacity(0.12), 0.0) },
            ])
            .when(hand::own(), |d| d.shadow(Vec::new()).border_1().as_float())
            .text_color(c("txt"))
            .line_height(relative(1.4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(rem(0.75))
                    .h(rem(2.75))
                    .pl(rem(1.0))
                    .pr(rem(0.625))
                    .border_b_1()
                    .border_color(hand::rim(0.16))
                    .child(ui::one_line(f.name.clone()).flex_1().text_color(hand::heading(c("hi"))).font_weight(FontWeight::SEMIBOLD))
                    .child(div().text_color(c("txt3")).child(tp("cloud.feedback.of", &[("i", &(i + 1).to_string()), ("n", &n.to_string())])))
                    .child(div().flex().gap(rem(0.25)).child(nav("ql-prev", parts::LEFT, t("cloud.feedback.prev"), -1, cx)).child(nav("ql-next", parts::RIGHT, t("cloud.feedback.next"), 1, cx))),
            )
            .child(div().flex().items_center().justify_center().relative().h(high).p(rem(1.0)).when(!hand::own(), |d| d.bg(c("deep")).child(div().absolute().inset_0().child(spot(ca("accent", 0.06), (0.5, 0.4), Far::Parts(0.707, 0.849), 0.7)))).child(media))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(rem(0.5))
                    .h(rem(3.0))
                    .pl(rem(1.0))
                    .pr(rem(0.625))
                    .border_t_1()
                    .border_color(hand::rim(0.16))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().flex().items_center().gap(cpx(19.44)).text_size(cpx(10.8)).child(meta).child(div().text_color(c("dim")).child(t("cloud.feedback.keys"))))
                    .child(rm)
                    .child(done),
            );
        scope::dialog(parts::fade_in("quick-look-in", 240, FocusTrapElement::focus_trap(panel, "ql-trap", &self.focus))).into_any_element()
    }
}
