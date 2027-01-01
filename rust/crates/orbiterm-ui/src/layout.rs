//! The layout showing and the ones that can be: the one owner of the arrangement (`orbiterm_base::layouts`). The dashboard draws
//! by it, the Themes page and a profile pick and copy through it.

pub mod mini;

use gpui::*;
use orbiterm_base::layouts::{Board, Copied, READY, Shelf, Worn};
use orbiterm_base::themes;
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;

pub use orbiterm_base::layouts::Area;

/// Everything as it was before another layout was shown, to take the change back.
#[derive(Clone)]
pub struct Before {
    shelf: Shelf,
    worn: Worn,
}

impl Before {
    /// The theme there was.
    pub fn theme(&self) -> &str {
        &self.worn.theme
    }
}

pub struct Layout {
    board: Board,
    shelf: Shelf,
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
        let board = Board::kept();
        // The older app's page left its sizes in pixels, and its own layout written out too.
        board.keep();
        let layout = cx.new(|_| Layout { board, shelf: Shelf::kept(), saving: None, stacked: Default::default() });
        cx.set_global(Global_(layout.clone()));
        layout
    }

    /// Drawn at once, written a moment later: a line being dragged changes it with every move.
    fn save(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            let _ = this.update(cx, |l, _| l.board.keep());
        }));
    }

    /// The panels of an area, in order, without the hidden ones.
    pub fn shown(&self, area: Area) -> Vec<&'static str> {
        self.board.shown(area)
    }

    pub fn all(&self, area: Area) -> &[&'static str] {
        self.board.all(area)
    }

    pub fn hidden(&self, id: &str) -> bool {
        self.board.hidden.contains(&id)
    }

    pub fn hide(&mut self, id: &'static str, hide: bool, cx: &mut Context<Self>) {
        self.board.hidden.retain(|h| *h != id);
        if hide {
            self.board.hidden.push(id);
        }
        self.save(cx);
    }

    pub fn share(&self, id: &'static str, area: Area) -> f32 {
        self.board.share(id, area)
    }

    /// Puts a panel before `before` in an area, at its end when there is none.
    pub fn place(&mut self, id: &'static str, area: Area, before: Option<&'static str>, cx: &mut Context<Self>) {
        if before == Some(id) {
            return;
        }
        let other = !self.all(area).contains(&id);
        self.board.right.retain(|p| *p != id);
        self.board.bottom.retain(|p| *p != id);
        let list = if area == Area::Right { &mut self.board.right } else { &mut self.board.bottom };
        let at = before.and_then(|b| list.iter().position(|p| *p == b)).unwrap_or(list.len());
        list.insert(at, id);
        // Over to the other one: an even share there, the others' average when they were sized.
        if other {
            self.board.grow.remove(id);
            let sized: Vec<f64> = self.all(area).iter().filter_map(|p| self.board.grow.get(p).copied()).collect();
            if !sized.is_empty() {
                self.board.grow.insert(id, sized.iter().sum::<f64>() / sized.len() as f64);
            }
        }
        self.save(cx);
    }

    /// Every panel of an area takes its size as it is now, so moving one line moves nothing else.
    pub fn size(&mut self, sizes: &[(&'static str, f64)], cx: &mut Context<Self>) {
        for (id, size) in sizes {
            self.board.grow.insert(id, size.max(1.0));
        }
        self.save(cx);
    }

    /// The area's panels back to their own shares.
    pub fn even(&mut self, area: Area, cx: &mut Context<Self>) {
        for id in self.all(area).to_vec() {
            self.board.grow.remove(id);
        }
        self.save(cx);
    }

    pub fn right_width(&self, window: Size<Pixels>) -> Pixels {
        self.board.right_w.map_or_else(
            || {
                // style.css: the right column is `minmax(270px, 23%)` of the grid (the window less its 8 px edges), `minmax(240px, 24%)` below 1250 px.
                let (z, narrow) = (crate::scope::zoom(), window.width <= px(1250.0 * crate::scope::zoom()));
                let (share, least) = if narrow { (0.24, 240.0) } else { (0.23, 270.0) };
                ((window.width - px(16.0 * z)) * share).max(px(least * z))
            },
            |s| window.width * s as f32,
        )
    }

    pub fn bottom_height(&self, window: Size<Pixels>) -> Pixels {
        self.board.bottom_h.map_or_else(|| (window.height * 0.27).max(px(176.0 * crate::scope::zoom())), |s| window.height * s as f32)
    }

    pub fn chats_width(&self, window: Size<Pixels>) -> Pixels {
        self.board.chats_w.map_or_else(
            || {
                // `minmax(266px, 21% + 16px)`, `minmax(246px, 26% + 16px)` below 1250 px.
                let (z, narrow) = (crate::scope::zoom(), window.width <= px(1250.0 * crate::scope::zoom()));
                let (share, least) = if narrow { (0.26, 246.0) } else { (0.21, 266.0) };
                ((window.width - px(16.0 * z)) * share + px(16.0 * z)).max(px(least * z))
            },
            |s| window.width * s as f32,
        )
    }

    pub fn set_right_width(&mut self, w: Option<Pixels>, window: Size<Pixels>, cx: &mut Context<Self>) {
        self.board.right_w = w.map(|w| f64::from(w / window.width).clamp(0.05, 0.9));
        self.save(cx);
    }

    pub fn set_bottom_height(&mut self, h: Option<Pixels>, window: Size<Pixels>, cx: &mut Context<Self>) {
        self.board.bottom_h = h.map(|h| f64::from(h / window.height).clamp(0.05, 0.9));
        self.save(cx);
    }

    pub fn set_chats_width(&mut self, w: Option<Pixels>, window: Size<Pixels>, cx: &mut Context<Self>) {
        self.board.chats_w = w.map(|w| f64::from(w / window.width).clamp(0.05, 0.9));
        self.save(cx);
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.board = Board::default();
        self.save(cx);
    }

    /// A layout from another computer (the settings sync), drawn at once.
    pub fn import(&mut self, v: Option<&Value>, cx: &mut Context<Self>) {
        self.board = Board::read(v);
        self.save(cx);
    }

    /// The layout picked and the copied ones, from another computer. Its places and colours come as settings of their own.
    pub fn import_shelf(&mut self, v: Option<&Value>, cx: &mut Context<Self>) {
        self.shelf = Shelf::read(v);
        self.shelf.keep();
        cx.notify();
    }

    pub fn on(&self) -> &str {
        self.shelf.on()
    }

    /// The ready layout a layout is: itself, or the one a copied one is made of.
    pub fn of<'a>(&'a self, id: &'a str) -> &'a str {
        self.shelf.of(id)
    }

    /// The ready layout showing, when it keeps the terminals in the main window (`layouts::docks`).
    pub fn docked(&self) -> Option<&str> {
        Some(self.of(self.on())).filter(|of| orbiterm_base::layouts::docks(of))
    }

    /// The list's and the side panel's widths as shares of the window, for a layout with sizes of its own.
    pub fn shares(&self) -> (Option<f64>, Option<f64>) {
        (self.board.chats_w, self.board.right_w)
    }

    pub fn copies(&self) -> &[Copied] {
        &self.shelf.copies
    }

    /// What a layout looks like, the one showing as it is now.
    pub fn look(&self, id: &str) -> Worn {
        self.shelf.look(id, &self.worn())
    }

    /// What the window wears now.
    pub fn worn(&self) -> Worn {
        Worn { board: self.board.clone(), theme: themes::chosen().spec.id.clone() }
    }

    fn put_on(&mut self, next: Worn, shelf: Shelf, cx: &mut Context<Self>) -> Before {
        let before = Before { shelf: std::mem::replace(&mut self.shelf, shelf), worn: self.worn() };
        self.board = next.board;
        themes::choose(&next.theme);
        // At once, the three together: another computer, or the next start, never finds one without the others.
        self.saving = None;
        self.shelf.keep();
        self.board.keep();
        cx.notify();
        before
    }

    /// Shows a layout. The theme may be another one after this: the caller tells the app (`Changed::Theme`).
    pub fn wear(&mut self, id: &str, cx: &mut Context<Self>) -> Before {
        let mut shelf = self.shelf.clone();
        let next = shelf.wear(id, self.worn());
        self.put_on(next, shelf, cx)
    }

    /// Copies somebody's layout and shows it. None: there is no room for one more.
    pub fn copy(&mut self, copied: Copied, cx: &mut Context<Self>) -> Option<Before> {
        let mut shelf = self.shelf.clone();
        let next = shelf.add(copied, self.worn())?;
        Some(self.put_on(next, shelf, cx))
    }

    /// Lets a copied layout go.
    pub fn forget(&mut self, id: &str, cx: &mut Context<Self>) -> Before {
        let mut shelf = self.shelf.clone();
        let next = shelf.forget(id, self.worn());
        self.put_on(next, shelf, cx)
    }

    pub fn take_back(&mut self, before: Before, cx: &mut Context<Self>) {
        self.put_on(before.worn, before.shelf, cx);
    }
}

/// A layout's name and the line about it, in the app's language.
pub fn words(id: &str) -> (String, String) {
    let id = READY.iter().find(|r| **r == id).unwrap_or(&READY[0]);
    (orbiterm_base::t(&format!("layout.{id}.name")), orbiterm_base::t(&format!("layout.{id}.about")))
}
