//! What the mouse opens on a colour in the text, as Monaco has it: the colour's name in one of three forms, the colour it was, and
//! fields to pick another, which is written when the mouse lets go.
use super::*;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::notice::light;

/// The box with its line, and the fields' sizes.
const WIDE: f32 = 318.0;
const TALL: f32 = 192.0;
const FIELD: (f32, f32) = (234.0, 150.0);
const STRIP: f32 = 25.0;
/// A strip's slider is as high as this, its line included.
const SLIDER: f32 = 6.0;
/// How long the mouse lies on a colour before the box comes, and away from both before it goes.
const WAIT: Duration = Duration::from_millis(300);
/// On a longer line colours are not looked for.
const LONG: usize = 10_000;

/// A colour, and how the fields have it: the hue in whole degrees, the others from 0 to 1.
#[derive(Clone, Copy, PartialEq)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
    a: f32,
    rgb: [u8; 3],
}

/// The hue in whole degrees, and the least and the greatest part.
fn hue([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let (low, high) = (r.min(g).min(b), r.max(g).max(b));
    let span = high - low;
    let sixth = if span == 0.0 {
        0.0
    } else if high == r {
        ((g - b) / span).rem_euclid(6.0)
    } else if high == g {
        (b - r) / span + 2.0
    } else {
        (r - g) / span + 4.0
    };
    ((sixth * 60.0).round(), low, high)
}

impl Hsv {
    fn of(color: Hsla) -> Self {
        let color = color.to_rgb();
        let parts = [color.r, color.g, color.b];
        let (h, low, high) = hue(parts);
        Hsv { h, s: if high == 0.0 { 0.0 } else { (high - low) / high }, v: high, a: color.a, rgb: parts.map(|p| (p * 255.0).round() as u8) }
    }

    /// As picked: to three digits.
    fn new(h: f32, s: f32, v: f32, a: f32) -> Self {
        let [s, v, a] = [s, v, a].map(|p| (p * 1000.0).round() / 1000.0);
        let (part, sixth) = (v * s, h / 60.0);
        let other = part * (1.0 - (sixth % 2.0 - 1.0).abs());
        let (r, g, b) = match sixth as u8 {
            0 => (part, other, 0.0),
            1 => (other, part, 0.0),
            2 => (0.0, part, other),
            3 => (0.0, other, part),
            4 => (other, 0.0, part),
            _ => (part, 0.0, other),
        };
        Hsv { h, s, v, a, rgb: [r, g, b].map(|p| ((p + v - part) * 255.0).round() as u8) }
    }

    fn color(self) -> Hsla {
        let [r, g, b] = self.rgb.map(|p| f32::from(p) / 255.0);
        Rgba { r, g, b, a: self.a }.into()
    }

    /// rgb(…), hsl(…) or "#…".
    fn name(self, form: usize) -> String {
        let ([r, g, b], a, clear) = (self.rgb, format!("{:.2}", self.a), self.a < 1.0);
        match form {
            0 if clear => format!("rgba({r}, {g}, {b}, {})", a.trim_end_matches('0').trim_end_matches('.')),
            0 => format!("rgb({r}, {g}, {b})"),
            1 => {
                let (h, low, high) = hue([r, g, b].map(|p| f32::from(p) / 255.0));
                let l = (low + high) / 2.0;
                let s = if high == low { 0.0 } else { ((high - low) / if l <= 0.5 { 2.0 * l } else { 2.0 - 2.0 * l }).min(1.0) };
                let (s, l) = ((s * 100.0).round(), (l * 100.0).round());
                if clear { format!("hsla({h}, {s}%, {l}%, {a})") } else { format!("hsl({h}, {s}%, {l}%)") }
            }
            _ if clear => format!("#{r:02x}{g:02x}{b:02x}{:02x}", (self.a * 255.0).round() as u8),
            _ => format!("#{r:02x}{g:02x}{b:02x}"),
        }
    }

    /// Whether black is to be read on it.
    fn is_light(self) -> bool {
        let [r, g, b] = self.rgb.map(f32::from);
        r * 299.0 + g * 587.0 + b * 114.0 >= 128_000.0
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Shade,
    Alpha,
    Hue,
}

/// The colour the mouse lies on.
pub(super) struct Picker {
    range: Range<usize>,
    was: Hsv,
    now: Hsv,
    form: usize,
    /// The mouse lay on it long enough.
    shown: bool,
    /// Until it is shown, or goes.
    wait: Option<Task<()>>,
    /// The mouse is in the box.
    inside: bool,
    drag: Option<Field>,
    /// The box writes: that change of the text doesn't shut it.
    writes: bool,
    /// How far the text was scrolled.
    top: f64,
}

impl FileView {
    /// The colour whose name or box lies there.
    fn color_at(&self, at: Point<Pixels>, cx: &App) -> Option<(Range<usize>, Hsla)> {
        let s = self.state.read(cx);
        let row = self.tools.read(cx).line_at(at.y - self.corner(cx).y, cx)?;
        let line = s.text().slice_line(row);
        if line.len() > LONG {
            return None;
        }
        let start = s.text().line_start_offset(row);
        code::colors(&line.to_string()).into_iter().map(|(r, color)| (start + r.start..start + r.end, color)).find(|(r, _)| {
            s.range_to_bounds(r).is_some_and(|b| (b.left() - px(look::code_size())..b.right()).contains(&at.x) && (b.top()..b.bottom()).contains(&at.y))
        })
    }

    /// The mouse moved over the text; `pressed`: on a colour's square it opens the box at once.
    pub(super) fn over_color(&mut self, at: Point<Pixels>, pressed: bool, cx: &mut Context<Self>) {
        if self.color.as_ref().is_some_and(|p| p.drag.is_some()) {
            return;
        }
        let under = self.color_at(at, cx);
        let Some((range, color)) = under else {
            if pressed { self.color = None } else { self.leave_color(cx) }
            return;
        };
        let s = self.state.read(cx);
        let on_square = pressed && s.range_to_bounds(&range).is_some_and(|b| at.x < b.left());
        if self.color.as_ref().is_none_or(|p| p.range != range) {
            let (was, written) = (Hsv::of(color), s.text().slice(range.clone()).to_string().to_lowercase());
            let names = [0, 1, 2].map(|form| was.name(form));
            let kind = written.split('(').next().unwrap_or_default();
            let form = names.iter().position(|n| *n == written).or_else(|| names.iter().position(|n| n.starts_with(kind))).unwrap_or(0);
            let top = s.scroll_y_f64();
            let wait = Some(self.wait_color(cx, |this| {
                if let Some(p) = &mut this.color {
                    (p.shown, p.wait) = (true, None);
                }
            }));
            self.color = Some(Picker { range, was, now: was, form, shown: false, wait, inside: false, drag: None, writes: false, top });
            cx.notify();
        } else if let Some(p) = self.color.as_mut().filter(|p| p.shown) {
            p.wait = None;
        }
        if on_square && let Some(p) = &mut self.color {
            (p.shown, p.wait) = (true, None);
            cx.notify();
        }
    }

    fn wait_color(&self, cx: &mut Context<Self>, then: fn(&mut Self)) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WAIT).await;
            let _ = this.update(cx, |this, cx| {
                then(this);
                cx.notify();
            });
        })
    }

    /// The mouse is on neither the colour nor its box.
    pub(super) fn leave_color(&mut self, cx: &mut Context<Self>) {
        match &self.color {
            Some(p) if !p.shown => self.color = None,
            Some(p) if p.wait.is_none() && p.drag.is_none() && !p.inside => {
                let wait = self.wait_color(cx, |this| this.color = None);
                if let Some(p) = &mut self.color {
                    p.wait = Some(wait);
                }
            }
            _ => {}
        }
    }

    /// The text changed, or was scrolled: a colour's box stays only over what it wrote itself.
    pub(super) fn keep_color(&mut self, changed: bool, cx: &App) {
        let top = self.state.read(cx).scroll_y_f64();
        if let Some(p) = &mut self.color
            && (changed && !std::mem::take(&mut p.writes) || p.top != top)
        {
            self.color = None;
        }
    }

    /// A key shuts it. True: it was there.
    pub(super) fn shut_color(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.color.take().is_some_and(|p| p.shown)
    }

    fn write_color(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.color else { return };
        let (name, mut text) = (p.now.name(p.form), self.state.read(cx).text().to_string());
        if text.get(p.range.clone()).is_none_or(|old| old == name) || self.state.read(cx).presentation().is_readonly() {
            return;
        }
        text.replace_range(p.range.clone(), &name);
        p.range.end = p.range.start + name.len();
        p.writes = true;
        self.set_text(&text, window, cx);
    }

    /// The mouse went down in a field, or goes on in it.
    fn pick(&mut self, field: Field, area: Bounds<Pixels>, at: Point<Pixels>, down: bool, cx: &mut Context<Self>) {
        let Some(p) = &mut self.color else { return };
        if down {
            p.drag = Some(field);
        } else if p.drag != Some(field) {
            return;
        }
        let (at, now) = (at - area.origin, p.now);
        let part = |x: Pixels, of: Pixels| (x / of).clamp(0.0, 1.0);
        let way = area.size.height - look::cpx(SLIDER);
        // A press on the mark itself moves nothing yet.
        let on = |mark: Pixels| down && (mark..mark + look::cpx(SLIDER)).contains(&at.y);
        p.now = match field {
            Field::Shade => {
                let mark = point(area.size.width * now.s, area.size.height * (1.0 - now.v));
                if down && (at.x - mark.x).abs().max((at.y - mark.y).abs()) <= look::cpx(5.5) {
                    return;
                }
                Hsv::new(now.h, part(at.x, area.size.width), 1.0 - part(at.y, area.size.height), now.a)
            }
            Field::Alpha if !on(way * (1.0 - now.a)) => Hsv::new(now.h, now.s, now.v, 1.0 - part(at.y, way)),
            Field::Hue if !on(way * (now.h / 360.0)) => Hsv::new((part(at.y, way) * 360.0).floor() % 360.0, now.s, now.v, now.a),
            _ => return,
        };
        cx.notify();
    }

    /// Hears the mouse in a field, and wherever it goes from there.
    fn hear(&self, field: Field, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        canvas(
            |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
            move |b, hitbox, window, _| {
                let it = view.clone();
                window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                    if phase.bubble() && ev.button == MouseButton::Left && hitbox.is_hovered(window) {
                        it.update(cx, |this, cx| this.pick(field, b, ev.position, true, cx));
                    }
                });
                let it = view.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() && it.read(cx).color.as_ref().is_some_and(|p| p.drag == Some(field)) {
                        it.update(cx, |this, cx| this.pick(field, b, ev.position, false, cx));
                    }
                });
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() && ev.button == MouseButton::Left {
                        view.update(cx, |this, cx| {
                            if this.color.as_mut().is_some_and(|p| p.drag.take_if(|f| *f == field).is_some()) {
                                this.write_color(window, cx);
                            }
                        });
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// The colour the box is open for.
    pub(super) fn colored(&self) -> Option<&Range<usize>> {
        self.color.as_ref().filter(|p| p.shown).map(|p| &p.range)
    }

    pub(super) fn color_box(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let p = self.color.as_ref().filter(|p| p.shown)?;
        let (at, corner) = (self.state.read(cx).range_to_bounds(&p.range)?, self.corner(cx));
        let behind = if p.now.a < 0.5 { Hsv::of(look::code_bg()) } else { p.now };
        let ink = if behind.is_light() { gpui::black() } else { gpui::white() };
        let head = div()
            .relative()
            .flex()
            .h(u(24.0))
            .child(checks())
            .child(
                div()
                    .id("color-form")
                    .relative()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .items_center()
                    .justify_center()
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .bg(p.now.color())
                    .text_color(ink)
                    .aria_label(p.now.name(p.form))
                    .tooltip(orbiterm_ui::tip(t("editor.color.form")))
                    .child(ci_sized("color-mode", 14.0, ink))
                    .child(div().mx(u(5.0)).child(p.now.name(p.form)))
                    .act(cx, |this: &mut Self, _, window, cx| {
                        if let Some(p) = &mut this.color {
                            p.form = (p.form + 1) % 3;
                        }
                        this.write_color(window, cx);
                        cx.notify();
                    }),
            )
            .child(div().id("color-was").relative().w(u(74.0)).cursor_pointer().bg(p.was.color()).act(cx, |this: &mut Self, _, window, cx| {
                if let Some(p) = &mut this.color {
                    p.now = p.was;
                }
                this.write_color(window, cx);
                cx.notify();
            }));
        let body = div().flex().gap(u(8.0)).p(u(8.0)).child(self.shades(p, cx)).child(self.alphas(p, cx)).child(self.hues(p, cx));
        Some(
            div()
                .id("color-box")
                .absolute()
                .left((at.left() - px(look::code_size())).floor() - corner.x)
                .top(beside(at, TALL) - corner.y)
                .w(u(WIDE))
                .h(u(TALL))
                .occlude()
                .text_selectable(false)
                .border_1()
                .border_color(hand::rim(0.27))
                .bg(look::code_bg())
                .as_float()
                .font_family(look::font())
                .text_size(u(13.0))
                .line_height(u(24.0))
                .on_hover(cx.listener(|this, over: &bool, _, cx| {
                    let Some(p) = &mut this.color else { return };
                    (p.inside, p.wait) = (*over, None);
                    this.leave_color(cx);
                }))
                .child(head)
                .child(body),
        )
    }

    /// From white to the hue, and down to black.
    fn shades(&self, p: &Picker, cx: &Context<Self>) -> Div {
        let (full, now) = (Hsv::new(p.now.h, 1.0, 1.0, 1.0).color(), p.now);
        let ring = div()
            .absolute()
            .left(u(FIELD.0 * now.s - 5.0))
            .top(u(FIELD.1 * (1.0 - now.v) - 5.0))
            .size(u(11.0))
            .rounded_full()
            .border_1()
            .border_color(gpui::white())
            .shadow(vec![light(gpui::black().opacity(0.8), 2.0)]);
        field(FIELD.0).overflow_hidden().bg(full).child(ramp(90.0, gpui::white(), gpui::white().opacity(0.0))).child(ramp(180.0, gpui::black().opacity(0.0), gpui::black())).child(ring).child(self.hear(Field::Shade, cx))
    }

    fn alphas(&self, p: &Picker, cx: &Context<Self>) -> Div {
        let full = Hsv { a: 1.0, ..p.now }.color();
        field(STRIP).cursor_grab().child(checks()).child(ramp(180.0, full, full.opacity(0.0))).child(slider(1.0 - p.now.a)).child(self.hear(Field::Alpha, cx))
    }

    fn hues(&self, p: &Picker, cx: &Context<Self>) -> Div {
        const STOPS: [(f32, u32); 7] = [(0.0, 0xff0000), (0.17, 0xffff00), (0.33, 0x00ff00), (0.5, 0x00ffff), (0.67, 0x0000ff), (0.83, 0xff00ff), (1.0, 0xff0000)];
        let bands = STOPS.windows(2).map(|w| ramp(180.0, rgb(w[0].1).into(), rgb(w[1].1).into()).top(relative(w[0].0)).bottom(relative(1.0 - w[1].0)));
        field(STRIP).cursor_grab().children(bands).child(slider(p.now.h / 360.0)).child(self.hear(Field::Hue, cx))
    }
}

fn field(wide: f32) -> Div {
    div().relative().flex_none().w(u(wide)).h(u(FIELD.1))
}

fn ramp(angle: f32, from: Hsla, to: Hsla) -> Div {
    div().absolute().inset_0().bg(linear_gradient(angle, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0)))
}

fn slider(down: f32) -> Div {
    div()
        .absolute()
        .top(u(down * (FIELD.1 - SLIDER)))
        .left(u(-2.0))
        .w(u(STRIP + 6.0))
        .h(u(SLIDER))
        .border_1()
        .border_color(gpui::white().opacity(0.71))
        .shadow(vec![light(gpui::black().opacity(0.85), 1.0)])
}

/// The pattern that shows through where a colour lets it.
fn checks() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |b, _, window, _| {
            let (side, ink) = (look::cpx(4.5), [rgba(0xbbbbbb19), rgba(0x44444419)]);
            let (across, down) = ((b.size.width / side).ceil() as usize, (b.size.height / side).ceil() as usize);
            window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
                for (x, y) in (0..down).flat_map(|y| (0..across).map(move |x| (x, y))) {
                    let at = b.origin + point(side * x as f32, side * y as f32);
                    window.paint_quad(fill(Bounds::new(at, size(side, side)), ink[(x + y) % 2]));
                }
            });
        },
    )
    .absolute()
    .size_full()
}
