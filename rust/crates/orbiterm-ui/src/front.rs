//! Whether Orbiterm is the app in front. Main's pages rest their decorations while another app is (style.css `html.behind`), not while
//! one of Orbiterm's own windows has the keys.

use gpui::*;
use std::collections::HashMap;
use std::time::Duration;

/// The views that asked, with what each was told.
#[derive(Default)]
struct Asked {
    told: HashMap<EntityId, bool>,
    looking: bool,
}
impl Global for Asked {}

pub(super) fn init(cx: &mut App) {
    cx.observe_new(|_: &mut gpui_base::Root, window, cx| {
        if let Some(window) = window {
            cx.observe_window_activation(window, |_, _, cx| look(cx)).detach();
        }
    })
    .detach();
}

/// For the view being drawn now; it is drawn again when the answer changes.
pub fn app(window: &Window, cx: &mut App) -> bool {
    let front = cx.active_window().is_some();
    cx.default_global::<Asked>().told.insert(window.current_view(), front);
    front
}

/// The keys left a window or came to one. Between two of Orbiterm's own there is a moment without any: asked once that is over.
fn look(cx: &mut App) {
    if std::mem::replace(&mut cx.default_global::<Asked>().looking, true) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(60)).await;
        cx.update(|cx| {
            let front = cx.active_window().is_some();
            let asked = cx.default_global::<Asked>();
            asked.looking = false;
            let late: Vec<EntityId> = asked.told.extract_if(|_, told| *told != front).map(|(view, _)| view).collect();
            late.into_iter().for_each(|view| cx.notify(view));
        });
    })
    .detach();
}
