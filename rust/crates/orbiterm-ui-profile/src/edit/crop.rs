//! The Adjust picture sheet: a square cut out of the picture.
use super::*;
use gpui_base::FocusTrapElement;

pub enum CropEvent {
    Apply { jpeg: Vec<u8>, small: bool, preview: Arc<RenderImage> },
    Cancel,
}

impl EventEmitter<CropEvent> for Crop {}

pub(super) const STAGE: f32 = 288.0;

pub(super) const FRAME: f32 = 224.0;

const KNOB: f32 = 16.0;

/// The zoom's knob, narrower in the two themes.
fn knob_wide() -> f32 {
    hand::either(KNOB, 10.0)
}

pub struct Crop {
    pub(super) img: Arc<DynamicImage>,
    pub(super) preview: Arc<RenderImage>,
    pub(super) w: f32,
    pub(super) h: f32,
    /// Zoom 1 to 4 and the centre in the picture's pixels.
    pub(super) z: f32,
    pub(super) cx: f32,
    pub(super) cy: f32,
    pub(super) rc: Hsla,
    /// Where the drag began, and the centre then.
    pub(super) drag: Option<(Point<Pixels>, f32, f32)>,
    /// The zoom's knob is held.
    pub(super) sliding: bool,
    pub(super) busy: bool,
    pub(super) err: String,
    pub(super) track: Bounds<Pixels>,
    pub(super) focus: FocusHandle,
}

/// − or + beside the slider.
fn sign(id: &'static str, text: &'static str, name: String) -> Stateful<Div> {
    button(id, text, Kind::Plain, true).aria_label(name.clone()).tooltip(tip(name)).w(u(28.0)).px_0().text_size(u(16.0))
}

/// The square around (x, y) as the JPEG that is sent, and its picture.
pub(super) fn cut(img: &DynamicImage, side: f32, x: f32, y: f32) -> Option<(Vec<u8>, Arc<RenderImage>)> {
    let (left, top) = ((x - side / 2.0).max(0.0), (y - side / 2.0).max(0.0));
    let px = (side.round() as u32).max(1);
    let crop = img.crop_imm(left.round() as u32, top.round() as u32, px, px);
    let out = crop.width().min(crop.height()).clamp(1, api::AVATAR_PX);
    // On black, as a JPEG has no see-through parts.
    let mut flat = image::RgbaImage::from_pixel(out, out, image::Rgba([0, 0, 0, 255]));
    image::imageops::overlay(&mut flat, &crop.resize_exact(out, out, image::imageops::FilterType::Lanczos3).to_rgba8(), 0, 0);
    let sized = DynamicImage::ImageRgba8(flat).to_rgb8();
    [88u8, 78, 65].into_iter().find_map(|q| {
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, q).encode_image(&sized).ok()?;
        let preview = (bytes.len() <= api::AVATAR_MAX_BYTES).then(|| common::picture_of(&bytes, 256)).flatten()?;
        Some((bytes, preview))
    })
}

impl Focusable for Crop {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Crop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Only Cancel, Apply and Esc close it: a click beside it doesn't, and what was cut stays.
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(black().opacity(0.6))
            .child(self.sheet(cx))
            .with_animation("crop-in", Animation::new(Duration::from_millis(140)).with_easing(orbiterm_ui::ease::ease_out), |d, k| d.opacity(k))
            .backdrop(6.0, 1.0, px(0.0))
    }
}

impl Crop {
    /// The picture under its frame: dragged, or turned with the wheel.
    fn stage(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let k = self.base() * self.z;
        let (left, top) = (STAGE / 2.0 - self.cx * k, STAGE / 2.0 - self.cy * k);
        let margin = (STAGE - FRAME) / 2.0;
        let dim = black().opacity(0.62);
        div()
            .id("pe-stage")
            .relative()
            .size(u(STAGE))
            .flex_none()
            .overflow_hidden()
            .rounded(u(4.0))
            .bg(black())
            .cursor(if self.drag.is_some() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
            .aria_label(format!("{}, {}", t("profile.crop.label"), t("profile.crop.role")))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                this.drag = Some((ev.position, this.cx, this.cy));
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                let dy = f32::from(ev.delta.pixel_delta(px(16.0)).y);
                this.zoom_to(this.z * (dy * 0.0025).exp(), false, cx);
            }))
            .child(img(self.preview.clone()).absolute().left(u(left)).top(u(top)).w(u(self.w * k)).h(u(self.h * k)))
            .child(div().absolute().top_0().left_0().right_0().h(u(margin)).bg(dim))
            .child(div().absolute().bottom_0().left_0().right_0().h(u(margin)).bg(dim))
            .child(div().absolute().top(u(margin)).left_0().w(u(margin)).h(u(FRAME)).bg(dim))
            .child(div().absolute().top(u(margin)).right_0().w(u(margin)).h(u(FRAME)).bg(dim))
            .child(div().absolute().top(u(margin)).left(u(margin)).size(u(FRAME)).rounded(u(2.0)).shadow(vec![BoxShadow { spread_radius: px(1.0), ..light(white().opacity(0.85), 0.0) }]))
    }

    /// How near: 1 to 4.
    fn slider(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let frac = (self.z - 1.0) / 3.0;
        let me = cx.weak_entity();
        div()
            .id("pe-range")
            .relative()
            .flex_1()
            .h(u(28.0))
            .cursor(pointer())
            .role(Role::Slider)
            .aria_label(t("profile.crop.zoom"))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                this.sliding = true;
                this.dragged(ev.position, window, cx);
            }))
            .group("pe-range")
            .map(|d| {
                // Its knob stays inside the track's ends.
                let knob = div().absolute().left(relative(frac)).ml(u(-knob_wide() * frac)).w(u(knob_wide()));
                if let Some(bar) = hand::bar(frac, c("accent"), hand::RAIL) {
                    let knob = knob.top(u(4.0)).h(u(20.0)).bg(c("hi")).shadow(vec![BoxShadow { spread_radius: px(2.0), ..light(c("bg"), 0.0) }]).group_hover("pe-range", |s| s.bg(hand::on()));
                    return d.child(div().absolute().top(u(10.0)).left_0().right_0().h(u(8.0)).child(bar)).child(knob);
                }
                let knob = knob.top(u(6.0)).h(u(KNOB)).rounded_full().border_2().border_color(c("ink")).bg(c("accent-pale")).shadow(vec![BoxShadow { spread_radius: px(1.0), ..light(c("accent"), 0.0) }]);
                let track = || div().absolute().top(u(12.0)).left_0().h(u(4.0)).rounded(u(2.0));
                d.child(track().right_0().bg(ca("accent", 0.25))).child(track().w(relative(frac)).bg(c("accent"))).child(knob)
            })
            .child(canvas(move |b, _, cx| { let _ = me.update(cx, |s, _| s.track = b); }, |_, _, _, _| {}).absolute().size_full())
    }

    /// The sizes it shows at: a card, a list, the top bar.
    fn sizes(&self) -> Div {
        let side = self.side();
        let thumb = |css: f32, label: String| {
            let (bx, by) = (self.cx - side / 2.0, self.cy - side / 2.0);
            let f = css / side;
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(u(6.0))
                .child(div().relative().size(u(css)).overflow_hidden().rounded(u(2.0)).bg(black()).shadow(vec![BoxShadow { spread_radius: px(1.0), ..light(if hand::own() { line() } else { self.rc.opacity(0.7) }, 0.0) }]).child(img(self.preview.clone()).absolute().left(u(-bx * f)).top(u(-by * f)).w(u(self.w * f)).h(u(self.h * f))))
                .child(div().text_color(c("txt3")).text_size(u(11.0)).line_height(u(14.0)).whitespace_nowrap().child(label))
        };
        div().flex().items_end().gap(u(hand::either(24.0, 12.0))).mt(u(16.0)).child(thumb(96.0, t("profile.crop.sizeCard"))).child(thumb(40.0, t("profile.crop.sizeList"))).child(thumb(24.0, t("profile.crop.sizeBar")))
    }

    fn sheet(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // While held, the pointer counts wherever it goes.
        let held = (self.drag.is_some() || self.sliding).then(|| {
            let me = cx.weak_entity();
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let moved = me.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                        if phase.capture() {
                            let _ = moved.update(cx, |s, cx| s.dragged(ev.position, window, cx));
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase.capture() {
                            let _ = me.update(cx, |s, cx| {
                                (s.drag, s.sliding) = (None, false);
                                cx.notify();
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });
        div()
            .id("pe-crop")
            .children(held)
            .track_focus(&self.focus)
            .key_context("ProfileCrop")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let n = if ev.keystroke.modifiers.shift { 16.0 } else { 4.0 };
                // A button that has the keys answers Return itself.
                if ev.keystroke.key != "escape" && !this.focus.is_focused(window) {
                    return;
                }
                match ev.keystroke.key.as_str() {
                    "left" => this.move_by(n, 0.0, cx),
                    "right" => this.move_by(-n, 0.0, cx),
                    "up" => this.move_by(0.0, n, cx),
                    "down" => this.move_by(0.0, -n, cx),
                    "+" | "=" => this.zoom_to(this.z + 0.25, false, cx),
                    "-" => this.zoom_to(this.z - 0.25, false, cx),
                    "enter" => this.apply(cx),
                    "escape" => cx.emit(CropEvent::Cancel),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .flex()
            .flex_col()
            .w(u(336.0))
            .p(u(20.0))
            .px(u(24.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(line())
            .bg(c("panel"))
            .shadow(vec![BoxShadow { offset: point(px(0.0), px(24.0)), ..light(black().opacity(0.7), 60.0) }, light(ca("accent", 0.18), 24.0)])
            .as_sheet(line())
            .font_family(sans())
            .text_size(u(13.0))
            .line_height(u(18.0))
            .text_color(c("txt"))
            .role(Role::Dialog)
            .aria_label(t("profile.crop.title"))
            .child(div().mb(u(16.0)).text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD).text_size(u(hand::either(15.0, 13.0))).line_height(u(20.0)).child(t("profile.crop.title")))
            .child(self.stage(cx))
            .child(hint(t("profile.crop.hint")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .mt(u(12.0))
                    .child(sign("z-out", "−", t("profile.crop.zoomOut")).on_click(cx.listener(|this, _, _, cx| this.zoom_to(this.z - 0.25, false, cx))))
                    .child(self.slider(cx))
                    .child(sign("z-in", "+", t("profile.crop.zoomIn")).on_click(cx.listener(|this, _, _, cx| this.zoom_to(this.z + 0.25, false, cx))))
                    .child(button("z-reset", t("profile.crop.reset"), Kind::Plain, true).on_click(cx.listener(|this, _, _, cx| this.zoom_to(1.0, true, cx)))),
            )
            .child(self.sizes())
            .when(self.side() < 256.0, |d| d.child(warn_line(t("profile.edit.small"), c("amber"))))
            .when(!self.err.is_empty(), |d| d.child(warn_line(self.err.clone(), err_ink())))
            .child(div().flex().justify_end().gap(u(8.0)).mt(u(20.0)).child(tall(button("c-cancel", t("common.cancel"), Kind::Plain, true)).on_click(cx.listener(|_, _, _, cx| cx.emit(CropEvent::Cancel)))).child(tall(button("c-apply", t("profile.crop.apply"), Kind::Main, true)).on_click(cx.listener(|this, _, _, cx| this.apply(cx)))))
            .focus_trap("crop-trap", &self.focus)
    }
}

impl Crop {
    pub(super) fn new(img: DynamicImage, preview: Arc<RenderImage>, rc: Hsla, cx: &mut Context<Self>) -> Self {
        let (w, h) = (img.width() as f32, img.height() as f32);
        Crop { img: Arc::new(img), preview, w, h, z: 1.0, cx: w / 2.0, cy: h / 2.0, rc, drag: None, sliding: false, busy: false, err: String::new(), track: Bounds::default(), focus: cx.focus_handle() }
    }

    pub(super) fn base(&self) -> f32 {
        FRAME / self.w.min(self.h)
    }

    pub(super) fn side(&self) -> f32 {
        self.w.min(self.h) / self.z
    }

    pub(super) fn fit(&mut self) {
        let half = self.side() / 2.0;
        self.cx = self.cx.clamp(half, self.w - half);
        self.cy = self.cy.clamp(half, self.h - half);
    }

    pub(super) fn zoom_to(&mut self, z: f32, reset: bool, cx: &mut Context<Self>) {
        self.z = z.clamp(1.0, 4.0);
        if reset {
            (self.cx, self.cy) = (self.w / 2.0, self.h / 2.0);
        }
        self.fit();
        cx.notify();
    }

    pub(super) fn move_by(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        let k = self.base() * self.z;
        self.cx += dx / k;
        self.cy += dy / k;
        self.fit();
        cx.notify();
    }

    /// The pointer while something is held: the picture follows it, or the zoom.
    pub(super) fn dragged(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        if self.sliding {
            let knob = u(knob_wide()).to_pixels(window.rem_size());
            let k = (at.x - self.track.left() - knob / 2.0) / (self.track.size.width - knob).max(px(1.0));
            return self.zoom_to(1.0 + k.clamp(0.0, 1.0) * 3.0, false, cx);
        }
        let Some((from, cx0, cy0)) = self.drag else { return };
        let k = self.base() * self.z * f32::from(u(1.0).to_pixels(window.rem_size()));
        self.cx = cx0 - f32::from(at.x - from.x) / k;
        self.cy = cy0 - f32::from(at.y - from.y) / k;
        self.fit();
        cx.notify();
    }

    pub(super) fn apply(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        let (img, side, x, y) = (self.img.clone(), self.side(), self.cx, self.cy);
        let work = cx.background_spawn(async move { cut(&img, side, x, y) });
        cx.spawn(async move |this, cx| {
            let made = work.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match made {
                    Some((jpeg, preview)) => cx.emit(CropEvent::Apply { jpeg, small: side < 256.0, preview }),
                    None => {
                        this.err = t("profile.crop.tooBig");
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}
