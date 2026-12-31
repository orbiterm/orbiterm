//! Whether main's pages are looked at. Their decorations rest while another app is in front (style.css `html.behind`), not while one
//! of Orbiterm's own windows has the keys, and the dashboard's also while a window with terminals lies over it (`html.covered`).

use gpui::*;
use std::rc::Rc;
use std::time::Duration;

/// What only the app knows.
pub trait Host {
    /// The dashboard's window, while one with terminals lies over it.
    fn covered(&self, cx: &mut App) -> Option<AnyWindowHandle>;
}

/// Since when the decorations at one place of a window rest, on the clock of the timed transformations. None: they move. It goes when
/// they are drawn there no more.
struct Rest(Option<Duration>);

/// As it was at the last look. Before the first one everything rests.
#[derive(Default)]
struct Asked {
    front: bool,
    covered: Option<AnyWindowHandle>,
    told: Vec<(AnyWindowHandle, WeakEntity<Rest>)>,
    looking: bool,
    host: Option<Rc<dyn Host>>,
}
impl Global for Asked {}

impl Asked {
    fn rests(&self, window: AnyWindowHandle) -> bool {
        !self.front || self.covered == Some(window)
    }
}

pub fn set_host(host: Rc<dyn Host>, cx: &mut App) {
    cx.default_global::<Asked>().host = Some(host);
    look(cx);
}

pub(super) fn init(cx: &mut App) {
    cx.observe_new(|_: &mut gpui_base::Root, window, cx| {
        if let Some(window) = window {
            cx.observe_window_activation(window, |_, _, cx| look(cx)).detach();
            cx.observe_window_bounds(window, |_, _, cx| look(cx)).detach();
            // The Mac tells it for the Dock, a hidden app and another Space too.
            cx.observe_window_visibility(window, |_, _, _, cx| look(cx)).detach();
            look(cx);
        }
    })
    .detach();
    cx.on_window_closed(|cx, _| look(cx)).detach();
}

/// Where a loop of this length rests, 0 to 1, for the view being drawn now; None: it moves. It rests where it was, however often the
/// view is drawn meanwhile, and the view is drawn again when the answer changes.
pub fn rest(period: Duration, window: &mut Window, cx: &mut App) -> Option<f32> {
    let me = window.window_handle();
    let rest = window.use_keyed_state("front-rest", cx, |_, cx| {
        let new = cx.weak_entity();
        cx.default_global::<Asked>().told.push((me, new));
        look(cx);
        Rest(None)
    });
    let (rests, now) = (cx.default_global::<Asked>().rests(me), cx.animation_time());
    let since = rest.update(cx, |r, _| {
        r.0 = rests.then(|| r.0.unwrap_or(now));
        r.0
    });
    since.map(|at| (at.as_secs_f64() / period.as_secs_f64()).fract() as f32)
}

/// The keys left a window or came to one, or one was opened, moved, hidden or closed. Between two of Orbiterm's own there is a moment
/// without any keys: asked 60 ms later. A window that is dragged tells it with every frame, and is looked at once in 60 ms.
fn look(cx: &mut App) {
    if std::mem::replace(&mut cx.default_global::<Asked>().looking, true) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(60)).await;
        cx.update(|cx| {
            // The corner's window and the like have no `Root` and tell nothing here, and a reply typed there doesn't bring the user to
            // the app.
            let front = cx.active_window().is_some_and(|w| w.downcast::<gpui_base::Root>().is_some());
            let host = cx.default_global::<Asked>().host.clone();
            let covered = host.and_then(|h| h.covered(cx));
            let asked = cx.default_global::<Asked>();
            (asked.looking, asked.front, asked.covered) = (false, front, covered);
            let mut told = std::mem::take(&mut asked.told);
            told.retain(|(window, rest)| {
                let Some(rest) = rest.upgrade() else { return false };
                if rest.read(cx).0.is_some() != cx.global::<Asked>().rests(*window) {
                    rest.update(cx, |_, cx| cx.notify());
                }
                true
            });
            cx.default_global::<Asked>().told.append(&mut told);
        });
    })
    .detach();
}
