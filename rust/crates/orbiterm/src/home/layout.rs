//! The dashboard's small panels, laid out as the user likes: moved, hidden and sized. Kept as the older app keeps it, so the
//! settings sync carries it between the two.

use gpui::*;
use orbiterm_base::prefs;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

pub const KEY: &str = "layout.dashboard";
pub const RIGHT: [&str; 4] = ["p-research", "p-notes", "p-files", "p-mix"];
pub const BOTTOM: [&str; 4] = ["p-log", "p-workers", "p-spend", "p-call"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Right,
    Bottom,
}

/// A panel's place in its area before the user moves it: its share, 0 for "as tall as what is in it".
fn own_share(id: &str) -> f64 {
    match id {
        "p-research" => 1.35,
        "p-notes" => 1.2,
        "p-mix" => 0.0,
        "p-log" => 1.6,
        "p-spend" => 0.95,
        _ => 1.0,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Kept {
    right: Vec<&'static str>,
    bottom: Vec<&'static str>,
    hidden: Vec<&'static str>,
    grow: BTreeMap<&'static str, f64>,
    /// Shares of the window: the right column's and the chats list's of its width, the bottom row's of its height.
    right_w: Option<f64>,
    bottom_h: Option<f64>,
    chats_w: Option<f64>,
}

fn known(id: &str) -> Option<&'static str> {
    RIGHT.into_iter().chain(BOTTOM).find(|k| *k == id)
}

impl Kept {
    fn fresh() -> Kept {
        Kept { right: RIGHT.to_vec(), bottom: BOTTOM.to_vec(), ..Default::default() }
    }

    /// Whatever was kept or came from another computer, as a layout this build can draw: every panel once, one it doesn't
    /// know left out, a new one put where it belongs.
    fn read(v: Option<&Value>) -> Kept {
        let Some(v) = v.filter(|v| v["v"] == 2) else { return Kept::fresh() };
        let mut seen: Vec<&'static str> = Vec::new();
        let mut ids = |key: &str| -> Vec<&'static str> {
            let mut out = Vec::new();
            for id in v[key].as_array().into_iter().flatten().filter_map(|i| known(i.as_str()?)) {
                if !seen.contains(&id) {
                    seen.push(id);
                    out.push(id);
                }
            }
            out
        };
        let (mut right, mut bottom) = (ids("right"), ids("bottom"));
        for (list, own) in [(&mut right, RIGHT), (&mut bottom, BOTTOM)] {
            for (i, id) in own.into_iter().enumerate() {
                if !seen.contains(&id) {
                    let after = own[..i].iter().rev().find_map(|p| list.iter().position(|l| l == p));
                    list.insert(after.map_or(0, |a| a + 1), id);
                }
            }
        }
        let share = |key: &str| v[key].as_f64().filter(|n| *n > 0.0 && *n <= 1.0);
        Kept {
            right,
            bottom,
            hidden: v["hidden"].as_array().into_iter().flatten().filter_map(|i| known(i.as_str()?)).collect(),
            grow: v["grow"].as_object().into_iter().flatten().filter_map(|(id, g)| Some((known(id)?, g.as_f64().filter(|g| *g > 0.0)?))).collect(),
            right_w: share("rightW"),
            bottom_h: share("bottomH"),
            chats_w: share("sessW"),
        }
    }

    fn json(&self) -> Value {
        // Each area's shares add up to 1, so they mean the same on another screen.
        let mut grow = serde_json::Map::new();
        for list in [&self.right, &self.bottom] {
            let sum: f64 = list.iter().filter_map(|id| self.grow.get(id)).sum();
            for id in list {
                if let Some(g) = self.grow.get(id) {
                    // Shares that came from another computer go back out as they came: a digit rounded anew would send the two back and forth.
                    grow.insert((*id).into(), json!(if (sum - 1.0).abs() < 0.001 { *g } else { (g / sum * 10_000.0).round() / 10_000.0 }));
                }
            }
        }
        json!({"v": 2, "right": self.right, "bottom": self.bottom, "hidden": self.hidden, "grow": grow, "rightW": self.right_w, "bottomH": self.bottom_h, "sessW": self.chats_w})
    }

    /// Nothing moved, hidden or sized is no layout: another computer keeps its own then.
    fn keep(&self) {
        if *self == Kept::fresh() { prefs::remove(KEY) } else { prefs::set(KEY, self.json()) }
    }
}

pub struct Layout {
    kept: Kept,
    saving: Option<Task<()>>,
    /// How tall the map and the panels are together, one under the other in a narrow window (`column.rs`).
    pub stacked: Rc<Cell<Pixels>>,
}

struct Global_(Entity<Layout>);
impl Global for Global_ {}

impl Layout {
    pub fn global(cx: &mut App) -> Entity<Layout> {
        if let Some(l) = cx.try_global::<Global_>() {
            return l.0.clone();
        }
        let kept = Kept::read(prefs::get(KEY).as_ref());
        // The older app's page left its sizes in pixels, and its own layout written out too.
        kept.keep();
        let layout = cx.new(|_| Layout { kept, saving: None, stacked: Default::default() });
        cx.set_global(Global_(layout.clone()));
        layout
    }

    /// Drawn at once, written a moment later: a line being dragged changes it with every move.
    fn save(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            let _ = this.update(cx, |l, _| l.kept.keep());
        }));
    }

    /// The panels of an area, in order, without the hidden ones.
    pub fn shown(&self, area: Area) -> Vec<&'static str> {
        self.all(area).iter().copied().filter(|id| !self.hidden(id)).collect()
    }

    pub fn all(&self, area: Area) -> &[&'static str] {
        if area == Area::Right { &self.kept.right } else { &self.kept.bottom }
    }

    pub fn hidden(&self, id: &str) -> bool {
        self.kept.hidden.contains(&id)
    }

    pub fn hide(&mut self, id: &'static str, hide: bool, cx: &mut Context<Self>) {
        self.kept.hidden.retain(|h| *h != id);
        if hide {
            self.kept.hidden.push(id);
        }
        self.save(cx);
    }

    /// Its share of the area's room; 0: as tall as what is in it.
    pub fn share(&self, id: &'static str, area: Area) -> f32 {
        let of = |id: &'static str| {
            let own = own_share(id);
            self.kept.grow.get(id).copied().unwrap_or(if own == 0.0 && area == Area::Bottom { 1.0 } else { own })
        };
        let mine = of(id);
        // Shares kept as parts of 1 (the file carries them so) sum to less when a panel is hidden, and a flex line whose grows
        // sum below 1 leaves the rest of the room empty: they are taken as parts of what is shown.
        let shown: f64 = self.all(area).iter().filter(|p| !self.hidden(p)).map(|p| of(*p)).sum();
        (if shown > 0.0 && shown < 1.0 { mine / shown } else { mine }) as f32
    }

    /// Puts a panel before `before` in an area, at its end when there is none.
    pub fn place(&mut self, id: &'static str, area: Area, before: Option<&'static str>, cx: &mut Context<Self>) {
        if before == Some(id) {
            return;
        }
        let other = !self.all(area).contains(&id);
        self.kept.right.retain(|p| *p != id);
        self.kept.bottom.retain(|p| *p != id);
        let list = if area == Area::Right { &mut self.kept.right } else { &mut self.kept.bottom };
        let at = before.and_then(|b| list.iter().position(|p| *p == b)).unwrap_or(list.len());
        list.insert(at, id);
        // Over to the other one: an even share there, the others' average when they were sized.
        if other {
            self.kept.grow.remove(id);
            let sized: Vec<f64> = self.all(area).iter().filter_map(|p| self.kept.grow.get(p).copied()).collect();
            if !sized.is_empty() {
                self.kept.grow.insert(id, sized.iter().sum::<f64>() / sized.len() as f64);
            }
        }
        self.save(cx);
    }

    /// Every panel of an area takes its size as it is now, so moving one line moves nothing else.
    pub fn size(&mut self, sizes: &[(&'static str, f64)], cx: &mut Context<Self>) {
        for (id, size) in sizes {
            self.kept.grow.insert(id, size.max(1.0));
        }
        self.save(cx);
    }

    /// The area's panels back to their own shares.
    pub fn even(&mut self, area: Area, cx: &mut Context<Self>) {
        for id in self.all(area).to_vec() {
            self.kept.grow.remove(id);
        }
        self.save(cx);
    }

    pub fn right_width(&self, window: Size<Pixels>) -> Pixels {
        self.kept.right_w.map_or_else(
            || {
                // style.css: the right column is `minmax(270px, 23%)` of the grid (the window less its 8 px edges), `minmax(240px, 24%)` below 1250 px.
                let (z, narrow) = (orbiterm_ui::scope::zoom(), window.width <= px(1250.0 * orbiterm_ui::scope::zoom()));
                let (share, least) = if narrow { (0.24, 240.0) } else { (0.23, 270.0) };
                ((window.width - px(16.0 * z)) * share).max(px(least * z))
            },
            |s| window.width * s as f32,
        )
    }

    pub fn bottom_height(&self, window: Size<Pixels>) -> Pixels {
        self.kept.bottom_h.map_or_else(|| (window.height * 0.27).max(px(176.0 * orbiterm_ui::scope::zoom())), |s| window.height * s as f32)
    }

    pub fn chats_width(&self, window: Size<Pixels>) -> Pixels {
        self.kept.chats_w.map_or_else(
            || {
                // `minmax(266px, 21% + 16px)`, `minmax(246px, 26% + 16px)` below 1250 px.
                let (z, narrow) = (orbiterm_ui::scope::zoom(), window.width <= px(1250.0 * orbiterm_ui::scope::zoom()));
                let (share, least) = if narrow { (0.26, 246.0) } else { (0.21, 266.0) };
                ((window.width - px(16.0 * z)) * share + px(16.0 * z)).max(px(least * z))
            },
            |s| window.width * s as f32,
        )
    }

    pub fn set_right_width(&mut self, w: Option<Pixels>, window: Size<Pixels>, cx: &mut Context<Self>) {
        self.kept.right_w = w.map(|w| f64::from(w / window.width).clamp(0.05, 0.9));
        self.save(cx);
    }

    pub fn set_bottom_height(&mut self, h: Option<Pixels>, window: Size<Pixels>, cx: &mut Context<Self>) {
        self.kept.bottom_h = h.map(|h| f64::from(h / window.height).clamp(0.05, 0.9));
        self.save(cx);
    }

    pub fn set_chats_width(&mut self, w: Option<Pixels>, window: Size<Pixels>, cx: &mut Context<Self>) {
        self.kept.chats_w = w.map(|w| f64::from(w / window.width).clamp(0.05, 0.9));
        self.save(cx);
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.kept = Kept::fresh();
        self.save(cx);
    }

    /// A layout from another computer (the settings sync), drawn at once.
    pub fn import(&mut self, v: Option<&Value>, cx: &mut Context<Self>) {
        self.kept = Kept::read(v);
        self.save(cx);
    }
}
