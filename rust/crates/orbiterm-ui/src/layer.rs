//! What lies over a window: a sheet with a screen of its own in the middle, and short notes at the bottom.

use super::{backdrop::{self, BackdropExt}, c, ca, controls::{Look, button}, ease, em, icon_button, icons, mono, crt::{Crt, OFF, crt}, scope::{self, cpx}};
use gpui::prelude::*;
use gpui::*;
use std::rc::Rc;
use std::time::{Duration, Instant};

struct Sheet {
    window: WindowId,
    view: AnyView,
    /// The view's own place for the keys.
    focus: FocusHandle,
    before: Option<FocusHandle>,
    /// A view that fills the window and keeps its own keys and closing (the Ring, the folder picker): no dim, no padding.
    bare: bool,
    /// The dimming behind it: its alpha and its blur (the pages' veils differ: 0.4 and 4 px, or 0.32 and 3 px).
    veil: (f32, f32),
    /// The dimming is the theme's `--deep-rgb` and not black.
    deep: bool,
    /// Covers only this part of the window (a page's own box, `.fc-ask`) and not all of it.
    region: Option<Bounds<Pixels>>,
    /// Its panel goes on and off as an old screen (`crt`).
    screen: bool,
    opened: Instant,
    closed: Option<Instant>,
}

impl Sheet {
    /// Opened by `sheet_screen`.
    fn dialog(&self) -> bool {
        self.screen && !self.bare
    }
}

struct Toast {
    /// The appearance it belongs to: a new text in place of one that is there doesn't fade in again.
    shown: usize,
    /// Which of the texts it is: only the last one's timer takes it away.
    id: usize,
    text: SharedString,
    act: Option<Act>,
    leaves: bool,
    /// The window it is about; without one in front, all of them.
    window: Option<WindowId>,
}

/// A button in the note: what it says and does.
type Act = (SharedString, Rc<dyn Fn(&mut Window, &mut App)>);

const TOAST_STAYS: Duration = Duration::from_millis(2400);
/// One with a button: time to read it and to reach it.
const ACT_STAYS: Duration = Duration::from_secs(8);
const TOAST_FADES: Duration = Duration::from_millis(300);

#[derive(Default)]
struct Layers {
    sheets: Vec<Sheet>,
    /// Closed, and still going off.
    leaving: Vec<Sheet>,
    toast: Option<Toast>,
    next: usize,
}

struct Global_(Entity<Layers>);
impl Global for Global_ {}

pub fn init(cx: &mut App) {
    let layers = cx.new(|_| Layers::default());
    cx.set_global(Global_(layers));
}

/// Shows a view over the window, with the rest behind it dimmed. The view draws its own frame and closes with `close_sheet`; a
/// click beside it or Esc closes it too.
pub fn sheet<V: Render + Focusable>(view: Entity<V>, window: &mut Window, cx: &mut App) {
    sheet_veiled(view, (0.4, 4.0), window, cx)
}

/// `sheet` with the dimming of your own page: `(alpha, blur px)`.
pub fn sheet_veiled<V: Render + Focusable>(view: Entity<V>, veil: (f32, f32), window: &mut Window, cx: &mut App) {
    sheet_at(view, veil, false, None, window, cx)
}

/// `sheet_veiled` with the theme's deep colour as the dimming (`rgba(var(--deep-rgb), alpha)`).
pub fn sheet_deep<V: Render + Focusable>(view: Entity<V>, veil: (f32, f32), window: &mut Window, cx: &mut App) {
    sheet_at(view, veil, true, None, window, cx)
}

/// `sheet_deep` over one part of the window (a page's own box), centred in it.
pub fn sheet_deep_in<V: Render + Focusable>(view: Entity<V>, veil: (f32, f32), region: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    sheet_at(view, veil, true, Some(region), window, cx)
}

fn sheet_at<V: Render + Focusable>(view: Entity<V>, veil: (f32, f32), deep: bool, region: Option<Bounds<Pixels>>, window: &mut Window, cx: &mut App) {
    open(view, |s| Sheet { veil, deep, region, ..s }, window, cx);
}

/// `sheet` for a dialog of the pages (`.pk`), which draws all of itself: it goes on and off as an old screen. There is one at a time
/// (`#cloudui`): it takes another's place, and hides Settings until it is closed.
pub fn sheet_screen<V: Render + Focusable>(view: Entity<V>, window: &mut Window, cx: &mut App) {
    open(view, |s| Sheet { screen: true, ..s }, window, cx);
}

/// Shows a view that covers the whole window and brings its own dimming, keys and closing (it ends with `close_sheet`).
pub fn sheet_bare<V: Render + Focusable>(view: Entity<V>, window: &mut Window, cx: &mut App) {
    open(view, |s| Sheet { bare: true, ..s }, window, cx);
}

fn open<V: Render + Focusable>(view: Entity<V>, as_what: impl FnOnce(Sheet) -> Sheet, window: &mut Window, cx: &mut App) {
    let layers = cx.global::<Global_>().0.clone();
    let id = window.window_handle().window_id();
    let focus = view.focus_handle(cx);
    let sheet = as_what(Sheet {
        window: id,
        view: view.into(),
        focus: focus.clone(),
        before: window.focused(cx),
        bare: false,
        veil: (0.4, 4.0),
        deep: false,
        region: None,
        screen: false,
        opened: Instant::now(),
        closed: None,
    });
    layers.update(cx, |l, cx| {
        l.leaving.retain(|s| s.window != id);
        let mut sheet = sheet;
        if sheet.dialog() && let Some(at) = l.sheets.iter().rposition(|s| s.window == id && s.dialog()) {
            sheet.before = l.sheets.remove(at).before;
        }
        l.sheets.push(sheet);
        cx.notify();
    });
    window.focus(&focus, cx);
    window.refresh();
}

/// The panel of a `sheet_bare` that goes on and off as an old screen, for the view's own `render`: once closed, the sheet stays until
/// the panel went off.
pub fn screen<V: 'static>(panel: impl IntoElement, cx: &mut Context<V>) -> Crt {
    let (layers, me) = (cx.global::<Global_>().0.clone(), cx.entity_id());
    let (opened, closed) = layers.update(cx, |l, _| {
        l.sheets.iter_mut().chain(&mut l.leaving).find(|s| s.view.entity_id() == me).map_or((Instant::now(), None), |s| {
            s.screen = true;
            (s.opened, s.closed)
        })
    });
    crt(panel, opened, closed)
}

/// Closes the sheet on top.
pub fn close_sheet(window: &mut Window, cx: &mut App) {
    take(|_| true, window, cx);
}

/// Closes the sheet of this view and no other: for one that closes later than it was asked to (its picture goes off first, a server
/// answers), as another sheet may lie over it by then. Nothing happens when it is gone.
pub fn close_view(view: EntityId, window: &mut Window, cx: &mut App) {
    take(|s| s.view.entity_id() == view, window, cx);
}

fn take(which: impl Fn(&Sheet) -> bool, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let layers = cx.global::<Global_>().0.clone();
    let Some((gone, back)) = layers.update(cx, |l, cx| {
        cx.notify();
        let at = l.sheets.iter().rposition(|s| s.window == id && which(s))?;
        let gone = l.sheets.remove(at);
        // The one over it keeps the keys, and gives them back to where this one had them from.
        if let Some(over) = l.sheets[at..].iter_mut().find(|s| s.window == id) {
            over.before = gone.before;
            return None;
        }
        let hidden = l.sheets.iter_mut().rfind(|s| s.window == id).filter(|_| gone.dialog());
        let back = hidden.map(|s| s.opened = Instant::now()).is_some();
        Some((gone, back))
    }) else {
        return window.refresh();
    };
    match &gone.before {
        Some(before) => window.focus(before, cx),
        // One that goes off hears no key any more.
        None if gone.screen => window.blur(cx),
        None => {}
    }
    if gone.screen && !back && !cx.reduce_motion() {
        let view = gone.view.entity_id();
        layers.update(cx, |l, _| l.leaving.push(Sheet { closed: Some(Instant::now()), ..gone }));
        window
            .spawn(cx, async move |cx| {
                cx.background_executor().timer(OFF).await;
                let _ = cx.update(|window, cx| {
                    layers.update(cx, |l, _| l.leaving.retain(|s| s.view.entity_id() != view));
                    window.refresh();
                });
            })
            .detach();
    }
    window.refresh();
}

/// What had the keys is gone (the button of a row that went): the sheet on top takes them, so Esc still closes it. False
/// without a sheet.
pub fn catch_focus(window: &mut Window, cx: &mut App) -> bool {
    let id = window.window_handle().window_id();
    let top = cx.global::<Global_>().0.read(cx).sheets.iter().rfind(|s| s.window == id).map(|s| s.focus.clone());
    let Some(focus) = top else { return false };
    window.focus(&focus, cx);
    true
}

/// A short note at the bottom of the window in front (`#toast`) that goes away by itself. There is one: a new one takes its place.
pub fn toast(text: impl Into<SharedString>, cx: &mut App) {
    note(text.into(), None, cx);
}

/// The same with a button that takes back what it tells of. It stays longer, and goes when pressed.
pub fn toast_undo(text: impl Into<SharedString>, label: impl Into<SharedString>, undo: impl Fn(&mut Window, &mut App) + 'static, cx: &mut App) {
    note(text.into(), Some((label.into(), Rc::new(undo))), cx);
}

fn note(text: SharedString, act: Option<Act>, cx: &mut App) {
    let stays = if act.is_some() { ACT_STAYS } else { TOAST_STAYS };
    let window = cx.active_window().map(|w| w.window_id());
    let layers = cx.global::<Global_>().0.clone();
    let id = layers.update(cx, |l, _| {
        l.next += 1;
        let shown = l.toast.as_ref().filter(|t| !t.leaves && t.window == window).map_or(l.next, |t| t.shown);
        l.toast = Some(Toast { shown, id: l.next, text, act, leaves: false, window });
        l.next
    });
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(stays).await;
        let last = cx.update(|cx| {
            let last = layers.update(cx, |l, _| l.toast.as_mut().filter(|t| t.id == id).map(|t| t.leaves = true).is_some());
            if last {
                cx.refresh_windows();
            }
            last
        });
        if !last {
            return;
        }
        cx.background_executor().timer(TOAST_FADES).await;
        cx.update(|cx| {
            layers.update(cx, |l, _| l.toast.take_if(|t| t.id == id));
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Takes the note away at once.
fn untoast(id: usize, cx: &mut App) {
    cx.global::<Global_>().0.clone().update(cx, |l, _| l.toast.take_if(|t| t.id == id));
    cx.refresh_windows();
}

/// `toast` for something that went wrong; today's page shows both alike.
pub fn toast_error(text: impl Into<SharedString>, cx: &mut App) {
    toast(text, cx);
}

/// Whether this view is the sheet of a window (one that is closed and goes off is not).
pub fn is_sheet(view: EntityId, cx: &App) -> bool {
    cx.global::<Global_>().0.read(cx).sheets.iter().any(|s| s.view.entity_id() == view)
}

/// Whether a sheet is open over this window.
pub fn has_sheet(window: &Window, cx: &App) -> bool {
    let id = window.window_handle().window_id();
    cx.global::<Global_>().0.read(cx).sheets.iter().any(|s| s.window == id)
}

/// Whether a dialog of the pages (`sheet_screen`) is open over this window.
pub fn has_dialog(window: &Window, cx: &App) -> bool {
    let id = window.window_handle().window_id();
    cx.global::<Global_>().0.read(cx).sheets.iter().any(|s| s.window == id && s.dialog())
}

/// Everything to draw over this window: call it last in the window's own `render`.
pub fn layers(window: &Window, cx: &App) -> Vec<AnyElement> {
    let id = window.window_handle().window_id();
    let l = cx.global::<Global_>().0.read(cx);
    let mut out: Vec<AnyElement> = Vec::new();
    let first = l.sheets.iter().rposition(|s| s.window == id && s.dialog()).unwrap_or(0);
    for s in l.sheets[first..].iter().chain(&l.leaving).filter(|s| s.window == id) {
        // One that goes off takes no press any more.
        let shield = s.closed.map(|_| div().absolute().inset_0().occlude());
        if s.bare {
            out.push(deferred(div().id("sheet-bare").absolute().inset_0().occlude().font_family(mono()).child(s.view.clone()).children(shield)).with_priority(1).into_any_element());
            continue;
        }
        let view: AnyElement = match s.screen {
            true => crt(s.view.clone(), s.opened, s.closed).into_any_element(),
            false => s.view.clone().into_any_element(),
        };
        // `.mn-confirm`'s own corner, inside the page it covers.
        let corner = if s.region.is_some() { cpx(12.0) } else { px(0.0) };
        out.push(
            deferred(
                div()
                    .id("sheet")
                    .absolute()
                    .map(|d| match s.region {
                        Some(r) => d.left(r.origin.x).top(r.origin.y).w(r.size.width).h(r.size.height).rounded(corner),
                        None => d.inset_0(),
                    })
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(em(2.0))
                    .bg(if s.deep { ca("deep", s.veil.0) } else { black().opacity(s.veil.0) })
                    .font_family(mono())
                    // The pages' dialogs close on the press, the others on the click.
                    .map(|d| match s.screen {
                        true => d.on_mouse_down(MouseButton::Left, |_, window, cx| close_sheet(window, cx)),
                        false => d.on_click(|_, window, cx| close_sheet(window, cx)),
                    })
                    .on_key_down(|ev, window, cx| {
                        if ev.keystroke.key == "escape" {
                            cx.stop_propagation();
                            close_sheet(window, cx);
                        }
                    })
                    // A click inside is the view's.
                    .child(
                        div()
                            .id("sheet-body")
                            .max_h_full()
                            // `.pk`: 92vw at most.
                            .max_w(relative(if s.screen { 0.92 } else { 1.0 }))
                            .flex()
                            .flex_col()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(|_, _, cx| cx.stop_propagation())
                            .child(view)
                            .map(|d| if s.screen { d.into_any_element() } else { d.backdrop(backdrop::SHEET.0, backdrop::SHEET.1, em(0.8)).into_any_element() }),
                    )
                    .children(shield)
                    .backdrop(s.veil.1, 1.0, corner),
            )
            .with_priority(1)
            .into_any_element(),
        );
    }
    if let Some(t) = l.toast.as_ref().filter(|t| t.window.is_none_or(|w| w == id)) {
        out.push(said(t));
    }
    out
}

fn said(t: &Toast) -> AnyElement {
    let id = t.id;
    let act = t.act.clone().filter(|_| !t.leaves).map(|(label, run)| {
        let undo = button("toast-act", label, Look::Plain).h(em(1.9)).on_click(move |_, window, cx| {
            untoast(id, cx);
            run(window, cx);
        });
        let close = icon_button("toast-close", icons::CLOSE, orbiterm_base::t("common.close")).on_click(move |_, _, cx| untoast(id, cx));
        div().flex().flex_none().items_center().gap(cpx(6.0)).child(undo).child(close)
    });
    let note = div()
        .flex()
        .items_center()
        .gap(cpx(12.0))
        .when(act.is_some(), |d| d.occlude())
        .py(cpx(6.0))
        .px(cpx(12.0))
        .border_1()
        .border_color(c("accent-soft"))
        .bg(ca("surface", 0.8))
        .text_color(c("txt"))
        .text_size(em(1.0))
        .line_height(relative(1.35))
        .child(div().min_w_0().child(t.text.clone()))
        .children(act)
        .backdrop(backdrop::MENU.0, backdrop::MENU.1, px(0.0));
    let leaves = t.leaves;
    let note = div().child(note).with_animation((if leaves { "toast-out" } else { "toast-in" }, t.shown), Animation::new(TOAST_FADES).with_easing(ease::ease), move |d, k| {
        d.opacity(if leaves { 1.0 - k } else { k })
    });
    // Half the window at most, as what stands at `left: 50%` has no more room.
    deferred(div().absolute().bottom(cpx(40.0)).left_0().right_0().flex().justify_center().font_family(mono()).child(div().max_w(relative(0.5)).child(scope::fs(note))))
        .with_priority(4)
        .into_any_element()
}

/// The ground of a dialog (`.pk`): `--glass-a` over three stops from the top (the glass-top colour, the surface, the
/// background) and a pale light from the top left, each with the dialog's round `corner`. Put its `backdrop(DIALOG)` last on the dialog.
pub fn dialog_ground(d: Div, corner: Pixels) -> Div {
    ground(d, 0.8, corner)
}

/// `dialog_ground` with nothing shining through (`--glass-a: 1`).
pub fn dialog_ground_solid(d: Div, corner: Pixels) -> Div {
    ground(d, 1.0, corner)
}

fn ground(d: Div, a: f32, r: Pixels) -> Div {
    let stop = |color: Hsla, at: f32| linear_color_stop(color, at);
    // (`overflow_hidden` cuts to a rectangle.)
    d.relative().overflow_hidden().child(
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .child(div().flex_none().h(relative(0.4)).rounded_t(r).bg(linear_gradient(180.0, stop(c("glass-top").opacity(a), 0.0), stop(c("surface").opacity(a), 1.0))))
            .child(div().flex_1().rounded_b(r).bg(linear_gradient(180.0, stop(c("surface").opacity(a), 0.0), stop(c("bg").opacity(a), 1.0))))
            .child(div().absolute().inset_0().rounded(r).bg(linear_gradient(135.0, stop(white().opacity(0.08), 0.0), stop(white().opacity(0.0), 0.32)))),
    )
}
