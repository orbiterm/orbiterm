//! The layouts: where the parts of the main window stand. A theme is its colours, a layout its places, and each goes with
//! every other. Here are the ready ones, the small panels' arrangement and the layouts copied from other people.

use crate::{prefs, themes};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// The ready layouts by their ids, the first one for who never picked any. Their words: `layout.<id>.name` and `.about`.
pub const READY: [&str; 2] = ["orbit", "t3"];

/// Whether a ready layout keeps the terminals in the main window, as tabs and splits of it; the first one gives each a window.
pub fn docks(id: &str) -> bool {
    READY[1..].contains(&id)
}

/// The theme a ready layout comes in the first time it is picked. None: it has the user's own.
pub fn own_theme(id: &str) -> Option<&'static str> {
    match id {
        "t3" => Some("orbiterm-t3"),
        _ => None,
    }
}

/// The arrangement showing now, kept as the older app keeps it: the settings sync carries it between the two.
pub const BOARD: &str = "layout.dashboard";
/// The layout picked and those that aren't showing.
pub const SHELF: &str = "layouts";
/// Copied layouts kept at most; the account takes a setting of up to 16,000 characters.
pub const MOST_COPIES: usize = 12;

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

fn known(id: &str) -> Option<&'static str> {
    RIGHT.into_iter().chain(BOTTOM).find(|k| *k == id)
}

/// The dashboard's small panels as somebody arranged them: moved, hidden and sized.
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub right: Vec<&'static str>,
    pub bottom: Vec<&'static str>,
    pub hidden: Vec<&'static str>,
    pub grow: BTreeMap<&'static str, f64>,
    /// Shares of the window: the right column's and the chats list's of its width, the bottom row's of its height.
    pub right_w: Option<f64>,
    pub bottom_h: Option<f64>,
    pub chats_w: Option<f64>,
}

impl Default for Board {
    fn default() -> Board {
        Board { right: RIGHT.to_vec(), bottom: BOTTOM.to_vec(), hidden: Vec::new(), grow: BTreeMap::new(), right_w: None, bottom_h: None, chats_w: None }
    }
}

impl Board {
    /// Whatever was kept or came from another computer, as an arrangement this build can draw: every panel once, one it
    /// doesn't know left out, a new one put where it belongs.
    pub fn read(v: Option<&Value>) -> Board {
        let Some(v) = v.filter(|v| v["v"] == 2) else { return Board::default() };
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
        Board {
            right,
            bottom,
            hidden: v["hidden"].as_array().into_iter().flatten().filter_map(|i| known(i.as_str()?)).collect(),
            grow: v["grow"].as_object().into_iter().flatten().filter_map(|(id, g)| Some((known(id)?, g.as_f64().filter(|g| *g > 0.0)?))).collect(),
            right_w: share("rightW"),
            bottom_h: share("bottomH"),
            chats_w: share("sessW"),
        }
    }

    pub fn json(&self) -> Value {
        // Each area's shares add up to 1, so they mean the same on another screen.
        let mut grow = Map::new();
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

    pub fn kept() -> Board {
        Board::read(prefs::get(BOARD).as_ref())
    }

    /// Nothing moved, hidden or sized is no arrangement: another computer keeps its own then. Written out all the same once a
    /// layout was picked: the sync tells the others nothing of a setting that isn't there, and they would stay with the last one.
    pub fn keep(&self) {
        if *self == Board::default() && prefs::get(SHELF).is_none() { prefs::remove(BOARD) } else { prefs::set(BOARD, self.json()) }
    }

    /// The panels of an area, in order, the hidden ones too.
    pub fn all(&self, area: Area) -> &[&'static str] {
        if area == Area::Right { &self.right } else { &self.bottom }
    }

    pub fn shown(&self, area: Area) -> Vec<&'static str> {
        self.all(area).iter().copied().filter(|id| !self.hidden.contains(id)).collect()
    }

    /// A panel's share of the area's room; 0: as tall as what is in it.
    pub fn share(&self, id: &'static str, area: Area) -> f32 {
        let of = |id: &'static str| {
            let own = own_share(id);
            self.grow.get(id).copied().unwrap_or(if own == 0.0 && area == Area::Bottom { 1.0 } else { own })
        };
        let mine = of(id);
        // Shares kept as parts of 1 (the file carries them so) sum to less when a panel is hidden, and a flex line whose grows
        // sum below 1 leaves the rest of the room empty: they are taken as parts of what is shown.
        let shown: f64 = self.shown(area).into_iter().map(of).sum();
        (if shown > 0.0 && shown < 1.0 { mine / shown } else { mine }) as f32
    }
}

/// What a window wears: its places and its colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Worn {
    pub board: Board,
    /// The theme's id.
    pub theme: String,
}

impl Worn {
    /// The same arrangement and colours, whatever way they were written.
    pub fn same(&self, other: &Worn) -> bool {
        self.theme == other.theme && self.board.json() == other.board.json()
    }
}

/// Somebody's layout as it was when it was copied; what they change later doesn't reach it.
#[derive(Clone, Debug, PartialEq)]
pub struct Copied {
    /// Their account, and the name they had.
    pub from: String,
    pub by: String,
    /// The ready layout it is made of.
    pub of: String,
    pub worn: Worn,
}

impl Copied {
    /// Their layout as the server tells it (`said`), with the theme they use. None: an app from before the layouts, or one
    /// this build doesn't have.
    pub fn theirs(from: &str, by: &str, layout: &Value, theme: Option<&str>) -> Option<Copied> {
        let of = layout["id"].as_str().filter(|id| READY.contains(id))?;
        let theme = theme.filter(|t| themes::all().iter().any(|x| x.spec.id == *t)).unwrap_or(&themes::all()[0].spec.id);
        Some(Copied { from: from.into(), by: by.into(), of: of.into(), worn: Worn { board: Board::read(layout.get("board")), theme: theme.into() } })
    }

    /// What `Shelf::on` says while it shows.
    pub fn id(&self) -> String {
        format!("copy:{}", self.from)
    }

    fn read(v: &Value) -> Option<Copied> {
        let text = |key: &str| v[key].as_str().map(str::to_owned);
        Some(Copied { from: text("from")?, by: text("by")?, of: text("of")?, worn: Worn { board: Board::read(v.get("board")), theme: text("theme")? } })
    }

    fn json(&self) -> Value {
        json!({"from": self.from, "by": self.by, "of": self.of, "theme": self.worn.theme, "board": self.worn.board.json()})
    }
}

/// Which layout shows, and what the others look like: each comes back as it was left.
#[derive(Clone, Debug, PartialEq)]
pub struct Shelf {
    /// A ready layout's id or a `Copied::id`.
    on: String,
    /// The arrangements of the ready layouts that were left.
    boards: BTreeMap<String, Board>,
    /// The user's own theme while a layout shows one of its own.
    theme: Option<String>,
    /// The themes of the ready layouts that come in their own, as they were left.
    themes: BTreeMap<String, String>,
    pub copies: Vec<Copied>,
}

impl Default for Shelf {
    fn default() -> Shelf {
        Shelf { on: READY[0].into(), boards: BTreeMap::new(), theme: None, themes: BTreeMap::new(), copies: Vec::new() }
    }
}

impl Shelf {
    pub fn read(v: Option<&Value>) -> Shelf {
        let Some(v) = v.filter(|v| v["v"] == 1) else { return Shelf::default() };
        let copies: Vec<Copied> = v["copies"].as_array().into_iter().flatten().filter_map(Copied::read).take(MOST_COPIES).collect();
        let on = v["on"].as_str().filter(|on| READY.contains(on) || copies.iter().any(|c| c.id() == *on)).unwrap_or(READY[0]);
        let boards = v["boards"].as_object().into_iter().flatten().map(|(id, b)| (id.clone(), Board::read(Some(b)))).collect();
        let themes = v["themes"].as_object().into_iter().flatten().filter_map(|(id, t)| Some((id.clone(), t.as_str()?.to_owned()))).collect();
        Shelf { on: on.into(), boards, theme: v["theme"].as_str().map(str::to_owned), themes, copies }
    }

    pub fn json(&self) -> Value {
        let boards: Map<String, Value> = self.boards.iter().map(|(id, b)| (id.clone(), b.json())).collect();
        json!({"v": 1, "on": self.on, "boards": boards, "theme": self.theme, "themes": self.themes, "copies": self.copies.iter().map(Copied::json).collect::<Vec<_>>()})
    }

    pub fn kept() -> Shelf {
        Shelf::read(prefs::get(SHELF).as_ref())
    }

    /// Whole, also when it is the first layout with nothing copied again (`Board::keep`).
    pub fn keep(&self) {
        prefs::set(SHELF, self.json());
    }

    pub fn on(&self) -> &str {
        &self.on
    }

    /// The copied layout showing now.
    pub fn copy(&self) -> Option<&Copied> {
        self.copies.iter().find(|c| c.id() == self.on)
    }

    /// The ready layout a layout is: itself, or the one a copied one is made of.
    pub fn of<'a>(&'a self, id: &'a str) -> &'a str {
        self.copies.iter().find(|c| c.id() == id).map_or(id, |c| &c.of)
    }

    /// The theme a ready layout with colours of its own has: as it was left, its own before that.
    fn theme_of(&self, id: &str) -> Option<String> {
        let own = own_theme(id)?;
        let known = |t: &&String| themes::all().iter().any(|x| x.spec.id == **t);
        Some(self.themes.get(id).filter(known).cloned().unwrap_or_else(|| own.to_owned()))
    }

    /// What `id` looks like; `now`: what the window wears.
    pub fn look(&self, id: &str, now: &Worn) -> Worn {
        if id == self.on {
            return now.clone();
        }
        match self.copies.iter().find(|c| c.id() == id) {
            Some(c) => c.worn.clone(),
            None => Worn { board: self.boards.get(id).cloned().unwrap_or_default(), theme: self.theme_of(id).or_else(|| self.theme.clone()).unwrap_or_else(|| now.theme.clone()) },
        }
    }

    /// Shows `id`: what the window wears now stays with the layout that is left, and what it wears next is returned.
    pub fn wear(&mut self, id: &str, now: Worn) -> Worn {
        if id == self.on {
            return now;
        }
        let next = self.look(id, &now);
        let on = std::mem::replace(&mut self.on, id.into());
        match self.copies.iter_mut().find(|c| c.id() == on) {
            Some(c) => c.worn = now,
            None if own_theme(&on).is_some() => {
                self.themes.insert(on.clone(), now.theme);
                self.boards.insert(on, now.board);
            }
            None => {
                self.boards.insert(on, now.board);
                self.theme = Some(now.theme);
            }
        }
        if READY.contains(&id) {
            // In use again, not put away.
            self.boards.remove(id);
            if self.themes.remove(id).is_none() && own_theme(id).is_none() {
                self.theme = None;
            }
        }
        self.boards.retain(|_, b| *b != Board::default());
        next
    }

    /// Keeps somebody's layout, in place of an earlier one of theirs, and shows it. None: there is no room for one more.
    pub fn add(&mut self, copy: Copied, now: Worn) -> Option<Worn> {
        let id = copy.id();
        let there = self.copies.iter().position(|c| c.id() == id);
        if there.is_none() && self.copies.len() >= MOST_COPIES {
            return None;
        }
        // Their earlier one is what is left, if it shows: nothing of it is put away.
        if self.on != id {
            self.wear(&id, now);
        }
        let worn = copy.worn.clone();
        match there {
            Some(i) => self.copies[i] = copy,
            None => self.copies.push(copy),
        }
        Some(worn)
    }

    /// Lets a copied layout go; the one showing gives way to the first ready one.
    pub fn forget(&mut self, id: &str, now: Worn) -> Worn {
        let next = if id == self.on { self.wear(READY[0], now) } else { now };
        self.copies.retain(|c| c.id() != id);
        next
    }
}

/// What a profile shows of this computer's layout (`Copied::theirs` reads it).
pub fn said() -> Value {
    let shelf = Shelf::kept();
    json!({"id": shelf.copy().map_or(shelf.on(), |c| &c.of), "board": Board::kept().json()})
}
