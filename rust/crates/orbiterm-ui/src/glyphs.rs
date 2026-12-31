//! The icons of the two themes that have their own: LuNiZz's drawn in one character cell of 8 x 8 dots, Marcus7z's in 16 x 16 blocks.
//! Their drawings are mac/scripts/{lunizz,marcus7z}/glyphs.txt; icons.map there and assets/icons.map here say which one takes a
//! line drawing's place, by how its first path begins. A drawing that no row names stays as it is.

use crate::scope::cpx;
use crate::shape::{self, Hand};
use gpui::prelude::*;
use gpui::{Div, div, svg};
use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

/// One theme's icons.
struct Set {
    /// By name, as an svg of blocks.
    svgs: HashMap<&'static str, &'static str>,
    /// Which one stands for a place of VS Code's icon font.
    places: HashMap<char, &'static str>,
}

/// `# …` is a remark, `= name code…` begins an icon, then come its rows.
fn read(text: &'static str) -> Set {
    let (mut svgs, mut places) = (HashMap::new(), HashMap::new());
    let blocks = text.split("\n= ").skip(1);
    for block in blocks {
        let mut lines = block.lines();
        let mut head = lines.next().unwrap_or_default().split_whitespace();
        let Some(name) = head.next() else { continue };
        places.extend(head.filter_map(|code| char::from_u32(u32::from_str_radix(code, 16).ok()?)).map(|place| (place, name)));
        let rows: Vec<&str> = lines.filter(|l| l.starts_with(['.', '#']) && !l.contains(' ')).collect();
        svgs.insert(name, drawn(&rows));
    }
    Set { svgs, places }
}

/// The lit stretches of each row as one path. It lives as long as the app does: each icon is made once.
fn drawn(rows: &[&str]) -> &'static str {
    let side = rows.len();
    let mut path = String::new();
    for (y, row) in rows.iter().enumerate() {
        let mut x = 0;
        while x < row.len() {
            let wide = row[x..].bytes().take_while(|b| *b == b'#').count();
            if wide > 0 {
                path.push_str(&format!("M{x} {y}h{wide}v1h-{wide}z"));
            }
            x += wide.max(1);
        }
    }
    format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {side} {side}" shape-rendering="crispEdges"><path fill="#000" d="{path}"/></svg>"##).leak()
}

static CHARACTERS: LazyLock<Set> = LazyLock::new(|| read(include_str!("../../../../mac/scripts/lunizz/glyphs.txt")));
static BLOCKS: LazyLock<Set> = LazyLock::new(|| read(include_str!("../../../../mac/scripts/marcus7z/glyphs.txt")));

fn set() -> Option<&'static Set> {
    match shape::hand() {
        Hand::Usual => None,
        Hand::Characters => Some(&CHARACTERS),
        Hand::Blocks => Some(&BLOCKS),
    }
}

/// How many dots an icon of the theme is wide: an svg given this in `cells` is drawn with whole pixels for each.
pub fn cells() -> u32 {
    if shape::hand() == Hand::Characters { 8 } else { 16 }
}

/// Where a row of an icon map looks.
enum Place {
    /// A path that begins like this.
    Path(String),
    /// An element with all of these in it: its kind, then its attributes.
    Element(Vec<&'static str>),
}

static MAP: LazyLock<Vec<(&'static str, Place)>> = LazyLock::new(|| {
    let rows = [include_str!("../../../../mac/scripts/lunizz/icons.map"), include_str!("../assets/icons.map")];
    let rows = rows.into_iter().flat_map(str::lines).filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(':'));
    rows.flat_map(|(name, places)| places.split(';').map(move |p| (name, place(p.trim())))).collect()
});

fn place(text: &'static str) -> Place {
    match text.strip_prefix('@') {
        Some(element) => Place::Element(element.split(['[', ']']).filter(|p| !p.is_empty()).collect()),
        None => Place::Path(plain(text)),
    }
}

/// A path's numbers as short as they can be written ("2.400 0.5" and "2.4 .5" are the same).
fn plain(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut number = String::new();
    for ch in path.chars().chain([' ']) {
        if ch.is_ascii_digit() || ch == '.' {
            // ".5.5" are two numbers.
            if ch == '.' && number.contains('.') {
                out.push_str(short(&number));
                number.clear();
            }
            number.push(ch);
            continue;
        }
        out.push_str(short(&number));
        number.clear();
        out.push(if ch == ',' { ' ' } else { ch });
    }
    out.trim().to_string()
}

fn short(number: &str) -> &str {
    let cut = if number.contains('.') { number.trim_end_matches('0').trim_end_matches('.') } else { number };
    if cut.len() > 1 { cut.strip_prefix('0').filter(|rest| rest.starts_with('.')).unwrap_or(cut) } else { cut }
}

/// The name of the icon that takes this drawing's place; the last row that fits.
fn name_of(svg: &str) -> Option<&'static str> {
    let paths: Vec<String> = svg.split("<path").skip(1).filter_map(|p| p.split('>').next()?.split(" d=\"").nth(1)?.split('"').next()).map(plain).collect();
    let fits = |place: &Place| match place {
        Place::Path(start) => paths.iter().any(|p| p.starts_with(start)),
        Place::Element(parts) => svg.split('<').any(|e| e.starts_with(parts[0]) && parts[1..].iter().all(|p| e.contains(p))),
    };
    MAP.iter().rev().find(|(_, place)| fits(place)).map(|(name, _)| *name)
}

/// The theme's own drawing in place of this one, if it has one. `svg` is looked at once.
pub fn own(svg: &'static str) -> Option<&'static str> {
    static KNOWN: OnceLock<parking_lot::Mutex<HashMap<usize, Option<&'static str>>>> = OnceLock::new();
    let set = set()?;
    let name = *KNOWN.get_or_init(Default::default).lock().entry(svg.as_ptr() as usize).or_insert_with(|| name_of(svg));
    set.svgs.get(name?).copied()
}

/// What to draw for this drawing now.
pub fn drawing(svg: &'static str) -> &'static str {
    own(svg).unwrap_or(svg)
}

/// The theme's icon of this name.
pub fn named(name: &str) -> Option<&'static str> {
    set()?.svgs.get(name).copied()
}

/// The theme's icon for a place of VS Code's icon font.
pub fn at_place(place: char) -> Option<&'static str> {
    let set = set()?;
    set.svgs.get(set.places.get(&place)?).copied()
}

/// A sign among words: the theme's icon of this name as large as `css` px in the words' colour, or the character it stands for.
pub fn sign(name: &str, usual: &'static str, css: f32) -> Div {
    let sign = div().flex_none();
    match named(name) {
        Some(own) => sign.size(cpx(css)).child(svg().data(own.as_bytes()).cells(cells()).size_full()),
        None => sign.child(usual),
    }
}
