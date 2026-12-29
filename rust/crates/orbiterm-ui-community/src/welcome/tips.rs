//! The dashboard's tip of the day: a small card beside the control it is about, at most one a day, until the feature was used
//! or the tip put away (whatsnew.js). On the Mac only, as the rest of "What's new".
//!
//! The app: `tips::anchor(id)` as a child of each control (made `.relative()`) with the ids of `notes::TIPS` (newchat, notes,
//! streamer, themes), one `TipOfDay` drawn last in the dashboard, and `tips::used(id, cx)` once a feature was used (wheel,
//! notes, streamer, themes).

use super::notes::{self, Keys, TIPS, Tip};
use crate::common::{arrive, lang};
use chrono::Local;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t, tp};
use orbiterm_ui::{self as ui, c, ca, layer};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;

const KEY: &str = "whatsnew.tips";

/// What is kept: the features used, the tips put away, the day of the last tip and which one it was.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    used: Vec<String>,
    gone: Vec<String>,
    day: String,
    id: String,
}

impl Kept {
    fn load() -> Kept {
        prefs::get(KEY).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }

    fn save(&self) {
        prefs::set(KEY, serde_json::json!(self));
    }

    fn open(&self, tip: &Tip) -> bool {
        // The Ring keeps its own mark, as the app before this one did.
        !self.used.iter().chain(&self.gone).any(|id| id == tip.id) && !(tip.id == "wheel" && prefs::bool("tipUsedWheel", false))
    }
}

/// Where a control is drawn; it lives as long as the control is on screen.
struct Spot(Bounds<Pixels>);

#[derive(Default)]
struct Current {
    spots: HashMap<&'static str, WeakEntity<Spot>>,
    card: Option<WeakEntity<TipOfDay>>,
}
impl Global for Current {}

/// An empty layer for the control a tip sits beside: it says where the control is, and that it is on screen.
pub fn anchor(id: &'static str) -> impl IntoElement {
    canvas(
        move |at, window, cx| {
            let spot = window.use_keyed_state(SharedString::from(format!("tip-at-{id}")), cx, |_, _| Spot(at));
            if spot.read(cx).0 != at {
                spot.update(cx, |s, _| s.0 = at);
                refresh(cx);
            }
            cx.default_global::<Current>().spots.insert(id, spot.downgrade());
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

fn refresh(cx: &mut App) {
    if let Some(card) = cx.default_global::<Current>().card.as_ref().and_then(WeakEntity::upgrade)
        && card.read(cx).tip.is_some()
    {
        cx.defer(move |cx| card.update(cx, |_, cx| cx.notify()));
    }
}

/// A feature was used: its tip never shows, and goes if it is up.
pub fn used(id: &str, cx: &mut App) {
    let mut kept = Kept::load();
    if !kept.used.iter().any(|u| u == id) {
        kept.used.push(id.to_owned());
        kept.save();
        refresh(cx);
    }
}

fn spot(tip: &Tip, cx: &App) -> Option<Entity<Spot>> {
    cx.try_global::<Current>()?.spots.get(tip.at?)?.upgrade()
}

fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub struct TipOfDay {
    /// The tip on screen and the keys its text names.
    tip: Option<(&'static Tip, Keys)>,
    /// Its control went off the screen: the card goes with it.
    _gone: Option<Subscription>,
    _turns: Task<()>,
}

impl TipOfDay {
    /// `keys`: the shortcuts as they are set now.
    pub fn new(keys: impl Fn(&App) -> Keys + 'static, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.default_global::<Current>().card = Some(cx.weak_entity());
        // A minute after the start, then every half minute until today's has shown.
        let turns = cx.spawn_in(window, async move |this, cx| {
            let mut wait = Duration::from_secs(60);
            loop {
                if !notes::ON {
                    break;
                }
                cx.background_executor().timer(wait).await;
                match this.update_in(cx, |this, window, cx| this.turn(&keys, window, cx)) {
                    Ok(Some(next)) => wait = next,
                    _ => break,
                }
            }
        });
        TipOfDay { tip: None, _gone: None, _turns: turns }
    }

    /// Today's tip, or the next one after yesterday's. Says when to look again, None when no tip is left.
    fn turn(&mut self, keys: &dyn Fn(&App) -> Keys, window: &mut Window, cx: &mut Context<Self>) -> Option<Duration> {
        const SOON: Duration = Duration::from_secs(30);
        // Decided for today: the day only has to pass.
        const LATER: Duration = Duration::from_secs(1800);
        let mut kept = Kept::load();
        if !TIPS.iter().any(|x| x.at.is_some() && kept.open(x)) {
            return None;
        }
        if self.tip.is_some() {
            return Some(LATER);
        }
        if !window.is_window_active() || layer::has_sheet(window, cx) {
            return Some(SOON);
        }
        let can = |x: &Tip| kept.open(x) && spot(x, cx).is_some();
        let next = if kept.day == today() {
            match TIPS.iter().find(|x| x.id == kept.id && kept.open(x)) {
                None => return Some(LATER),
                Some(x) => can(x).then_some(x),
            }
        } else {
            let from = TIPS.iter().position(|x| x.id == kept.id).map_or(0, |i| i + 1);
            TIPS[from..].iter().chain(&TIPS[..from]).find(|x| can(x))
        };
        let Some(tip) = next else { return Some(SOON) };
        if kept.day != today() {
            kept.day = today();
            kept.id = tip.id.to_owned();
            kept.save();
        }
        // One whose keys were taken off waits for the next day's.
        let keys = keys(cx);
        if notes::tip_text(tip, &keys).is_some() {
            self.show(tip, keys, cx);
        }
        Some(LATER)
    }

    fn show(&mut self, tip: &'static Tip, keys: Keys, cx: &mut Context<Self>) {
        self.tip = Some((tip, keys));
        cx.notify();
    }

    /// Shows a tip now (for a picture).
    pub fn preview(&mut self, id: &str, keys: &Keys, cx: &mut Context<Self>) {
        if let Some(tip) = TIPS.iter().find(|x| x.id == id) {
            self.show(tip, keys.clone(), cx);
        }
    }
}

impl Render for TipOfDay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((tip, keys)) = self.tip.clone() else { return Empty.into_any_element() };
        // Made anew each time: the language may change under it.
        let text = notes::tip_text(tip, &keys).unwrap_or_default();
        if !Kept::load().open(tip) {
            self.tip = None;
            return Empty.into_any_element();
        }
        let Some(spot) = spot(tip, cx) else { return Empty.into_any_element() };
        self._gone = Some(cx.observe_release(&spot, |_, _, cx| cx.notify()));
        let r = spot.read(cx).0;
        // To the right of the activity bar's icons; under the others, or over them near the window's end.
        let (at, corner) = if r.left() < px(60.0) {
            (point(r.right() + px(10.0), r.center().y), Anchor::LeftCenter)
        } else if r.bottom() + px(130.0) > window.viewport_size().height {
            (point(r.center().x, r.top() - px(8.0)), Anchor::BottomCenter)
        } else {
            (point(r.center().x, r.bottom() + px(8.0)), Anchor::TopCenter)
        };
        let title = notes::tip_title(tip);
        let title = if lang() == "tr" { title.replace('I', "ı").replace('İ', "i") } else { title }.to_lowercase();
        let id = tip.id;
        let card = div()
            .relative()
            .occlude()
            .w(px(300.0))
            .pl(px(10.0))
            .pr(px(30.0))
            .py(px(8.0))
            .border_1()
            .border_color(c("accent-soft"))
            .bg(c("surface"))
            .shadow(vec![BoxShadow { color: ca("accent", 0.3), offset: point(px(0.0), px(0.0)), blur_radius: px(24.0), spread_radius: px(0.0), inset: false }])
            .font_family(ui::mono())
            .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(tp("whatsnew.tip.head", &[("title", &title)])))
            .child(div().mt(px(3.0)).text_color(c("txt")).line_height(relative(1.45)).child(text))
            .child(
                ui::icon_button("tip-x", ui::icons::CLOSE, t("whatsnew.tip.gotIt"))
                    .absolute()
                    .top(px(5.0))
                    .right(px(5.0))
                    .size(px(20.0))
                    .aria_label(t("whatsnew.tip.dismiss"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut kept = Kept::load();
                        kept.gone.push(id.to_owned());
                        kept.save();
                        this.tip = None;
                        cx.notify();
                    })),
            );
        deferred(anchored().position(at).anchor(corner).snap_to_window_with_margin(px(8.0)).child(arrive(id, 0, card))).into_any_element()
    }
}
