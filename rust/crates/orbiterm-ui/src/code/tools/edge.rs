//! How the text stands in its editor in this frame, and what is drawn from that as Monaco draws it: whole lines lit and guides under
//! the text; over it the minimap, the marks at the right edge and the scroll bars.
use super::super::minimap::{Cells, Down, Grid, Layout};
use super::guides::Guides;
use super::mini::Mini;
use super::slide::{Bar, Fade, Hold, Over, Part};
use super::*;
use gpui_base::input::{BufferPoint, DisplayPoint};

/// The vertical scroll bar's width and the horizontal one's height.
pub(super) const DOWN: f64 = 14.0;
pub(super) const SIDE: f64 = 12.0;

/// Everything in css's pixels, of which each is `zoom` of the window's.
#[derive(Clone)]
pub(super) struct Seen {
    pub(super) bounds: Bounds<Pixels>,
    pub(super) zoom: f64,
    /// The screen's pixels in one of css's, as main's page is told.
    pub(super) dpr: f64,
    pub(super) wide: f64,
    pub(super) down: Down,
    /// The room above the first line, the find bar's too.
    pub(super) pad: f64,
    /// How far it is scrolled sideways, and the width of all of it.
    pub(super) left: f64,
    pub(super) whole: f64,
    /// Where the text begins, and the minimap's width.
    pub(super) gutter: f64,
    pub(super) mini: f64,
}

impl Seen {
    fn of(s: &EditorState, f: &Placed, window: &Window) -> Option<Seen> {
        let zoom = f64::from(f.scale);
        // The editor's own bounds are without its paddings.
        let (inner, above) = (s.input_bounds(), px(f.top + f.bar));
        let bounds = Bounds::new(inner.origin - point(px(0.0), above), inner.size + size(px(f.right), above));
        let css = |v: Pixels| f64::from(f32::from(v)) / zoom;
        let (wide, view, line) = (css(bounds.size.width), css(bounds.size.height), f64::from(f.line_h) / zoom);
        let gutter = css(s.text_origin_offset()?);
        let (pad, mini) = (f64::from(f.top + f.bar) / zoom, f64::from(f.mini_w) / zoom);
        let rows = s.display_map().display_row_count();
        if rows == 0 || view <= 0.0 || line <= 0.0 {
            return None;
        }
        let whole = pad + rows as f64 * line + (view - line).max(0.0);
        let down = Down { view, line, whole, top: (-s.scroll_y_f64() / zoom).max(0.0), pad: f64::from(f.top) / zoom, rows };
        let left = -css(s.scroll_offset().x);
        Some(Seen { bounds, zoom, dpr: dpr(window, f.scale), wide, down, pad, left, whole: css(s.row_width()) - gutter, gutter, mini })
    }

    /// Where the text ends at the right, a scroll bar's width under the minimap.
    pub(super) fn text_right(&self) -> f64 {
        self.wide - self.mini
    }

    pub(super) fn place(&self, x: f64, y: f64, w: f64, h: f64) -> Bounds<Pixels> {
        let to = |v: f64| px((v * self.zoom) as f32);
        Bounds::new(self.bounds.origin + point(to(x), to(y)), size(to(w), to(h)))
    }

    /// A row's top in the whole text.
    pub(super) fn y(&self, row: usize) -> f64 {
        self.pad + row as f64 * self.down.line
    }
}

/// The Mac's web view keeps its pixels and stretches them with the text size; Windows' has more of them.
pub(super) fn dpr(window: &Window, scale: f32) -> f64 {
    f64::from(window.scale_factor()) * if cfg!(target_os = "macos") { 1.0 } else { f64::from(scale) }
}

/// The lane of a mark beside the text.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Lane {
    Left,
    Right,
    Full,
}

/// Places marked beside the text and in the minimap, one kind of them; the kinds come in the order they lie over one another.
pub(super) struct Marks {
    pub(super) places: Vec<Range<usize>>,
    pub(super) beside: Option<(Lane, Hsla)>,
    /// The colour in the minimap, and how many times it lies there.
    pub(super) small: Option<(Hsla, usize)>,
}

/// A place in rows and bytes of a row: where it begins and ends.
pub(super) type Spot = (DisplayPoint, DisplayPoint);

pub(super) fn spot(s: &EditorState, r: &Range<usize>) -> Spot {
    let text = s.text();
    let at = |offset: usize| {
        let line = text.offset_to_point(offset.min(text.len())).row;
        s.display_map().buffer_pos_to_display_pos(BufferPoint::new(line, offset.min(text.len()) - text.line_start_offset(line)))
    };
    (at(r.start), at(r.end))
}

/// What lasts from one frame to the next.
#[derive(Default)]
pub(super) struct Edge {
    pub(super) seen: RefCell<Option<Rc<Seen>>>,
    spots: RefCell<(u64, Rc<Vec<Vec<Spot>>>)>,
    pub(super) mini: Mini,
    pub(super) over: Cell<Over>,
    pub(super) hold: Cell<Option<Hold>>,
    pub(super) bars: Fade,
    pub(super) was: Cell<Option<(f64, f64)>>,
    pub(super) hide: RefCell<Option<Task<()>>>,
}

/// How the page draws its text: the sizes of `Frame`, the room the find bar takes above the text, the minimap's width, and all that
/// is kept free at the right.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Placed {
    pub(super) scale: f32,
    pub(super) line_h: f32,
    /// A letter's width.
    pub(super) letter: f32,
    pub(super) top: f32,
    pub(super) bar: f32,
    pub(super) mini_w: f32,
    pub(super) right: f32,
}

/// What is drawn from in this frame.
pub(super) struct Scene {
    pub(super) state: Entity<EditorState>,
    pub(super) id: EntityId,
    pub(super) edge: Rc<Edge>,
    pub(super) placed: Placed,
    pub(super) tab: usize,
    pub(super) cells: Cells,
    /// Changes with what the minimap's letters and colours are.
    pub(super) key: u64,
    /// Changes with the marks.
    pub(super) marked: u64,
    pub(super) marks: Rc<Vec<Marks>>,
    pub(super) sel: Vec<Range<usize>>,
    /// The cursors' places.
    pub(super) heads: Vec<usize>,
}

/// A frame laid out.
pub(super) struct Laid {
    pub(super) seen: Rc<Seen>,
    pub(super) layout: Layout,
    pub(super) spots: Rc<Vec<Vec<Spot>>>,
    pub(super) down: Option<Bar>,
    pub(super) side: Option<Bar>,
    pub(super) all: Hitbox,
    pub(super) parts: Vec<(Part, Hitbox)>,
}

/// Over the text.
pub(super) fn edges(scene: Scene) -> impl IntoElement {
    let scene = Rc::new(scene);
    let drawn = scene.clone();
    canvas(move |_, window, cx| scene.lay(window, cx), move |_, laid, window, cx| if let Some(laid) = laid { drawn.paint(Rc::new(laid), window, cx) }).absolute().size_full()
}

impl Scene {
    /// The editor before it in the page has just laid out its text.
    fn lay(&self, window: &mut Window, cx: &mut App) -> Option<Laid> {
        let s = self.state.read(cx);
        let seen = Rc::new(Seen::of(s, &self.placed, window)?);
        self.edge.seen.replace(Some(seen.clone()));
        let key = {
            let mut h = DefaultHasher::new();
            (self.marked, s.display_map().version()).hash(&mut h);
            h.finish()
        };
        if self.edge.spots.borrow().0 != key {
            let spots = self.marks.iter().map(|m| m.places.iter().map(|r| spot(s, r)).collect()).collect();
            self.edge.spots.replace((key, Rc::new(spots)));
        }
        let layout = self.edge.mini.layout(&seen, Grid::new(seen.dpr));
        let (down, side) = (Bar::down(&seen), Bar::side(&seen));
        let all = window.insert_hitbox(seen.bounds, HitboxBehavior::Normal);
        let mut boxes = vec![(Part::Mini, seen.place(seen.text_right() - DOWN, 0.0, seen.mini, seen.down.view))];
        boxes.extend(side.map(|b| (Part::Side, seen.place(seen.gutter, seen.down.view - SIDE, b.track, SIDE))));
        boxes.extend(down.map(|b| (Part::Down, seen.place(seen.wide - DOWN, 0.0, DOWN, b.track))));
        let parts = boxes.into_iter().map(|(part, at)| (part, window.insert_hitbox(at, HitboxBehavior::BlockMouseExceptScroll))).collect();
        self.scrolled(&seen, cx);
        let spots = self.edge.spots.borrow().1.clone();
        Some(Laid { seen, layout, spots, down, side, all, parts })
    }

    fn paint(self: &Rc<Self>, laid: Rc<Laid>, window: &mut Window, cx: &mut App) {
        window.with_content_mask(Some(ContentMask { bounds: laid.seen.bounds }), |window| {
            self.paint_mini(&laid, window, cx);
            self.paint_marks(&laid, window, cx);
            self.paint_bars(&laid, window);
        });
        self.listen(&laid, window);
    }
}

/// Lines lit from the text's left edge to its right one, and the guides, under it. Its place in the page is before the editor: it is drawn from the
/// frame that `edges` has laid out by then.
pub(super) fn lines(state: Entity<EditorState>, edge: Rc<Edge>, lit: Vec<(Range<usize>, Hsla)>, guides: Guides) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, cx| {
            let Some(s) = edge.seen.borrow().clone() else { return };
            let state = state.read(cx);
            let map = state.display_map();
            window.with_content_mask(Some(ContentMask { bounds: s.bounds }), |window| {
                for (lines, color) in lit {
                    let rows = |line: usize| map.buffer_line_to_display_row_range(line);
                    let (Some(from), Some(to)) = (rows(lines.start), rows(lines.end - 1)) else { continue };
                    let at = s.place(s.gutter, s.y(from.start) - s.down.top, s.text_right() - s.gutter, (to.end - from.start) as f64 * s.down.line);
                    window.paint_quad(fill(at, color));
                }
                for fold in map.folded_ranges() {
                    // A line that is folded away itself has no row.
                    let Some(row) = map.buffer_line_to_display_row_range(fold.start_line).filter(|r| !r.is_empty()) else { continue };
                    let y = s.y(row.start) - s.down.top;
                    if y < s.down.view && y + row.len() as f64 * s.down.line > 0.0 {
                        let at = s.place(s.gutter, y, s.text_right() - s.gutter, row.len() as f64 * s.down.line);
                        window.paint_quad(fill(at, ca("selection", 0.1)));
                    }
                }
                guides.paint(state, &s, window);
            });
        },
    )
    .absolute()
    .size_full()
}
