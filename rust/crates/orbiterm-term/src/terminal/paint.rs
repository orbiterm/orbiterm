//! Draws the grid: rows that didn't change are kept.
use super::*;

/// One piece of a row's drawing, in cells from the row's start.
pub(super) enum RowOp {
    Bg { from: usize, to: usize, color: Hsla, selected: bool },
    Sprite { x: usize, text: String, color: Hsla },
    Icon { x: usize, offset: Point<Pixels>, font: FontId, glyph: GlyphId, size: Pixels, color: Hsla },
    Text { x: usize, line: ShapedLine },
    /// An underline in its style and color, a strikethrough in the text's color.
    Decoration { from: usize, to: usize, underline: Option<(vt::Underline, Hsla)>, strike: Option<Hsla> },
}

/// A row's drawing as last painted, with the cells and ligature cursor column
/// it was built from.
pub(super) struct PaintedRow {
    pub(super) cells: Rc<Vec<vt::Cell>>,
    pub(super) cursor: Option<usize>,
    pub(super) ops: Vec<RowOp>,
}

/// This frame's row drawings: a row that is the same `Rc` as one painted last
/// frame (`Vt::frame` keeps a row that didn't change, even when it moved) with
/// the same cursor column keeps its drawing; only the others are `build`.
/// Drawings are in cells from the row's start, so they move with their row.
pub(super) fn keep_rows(
    last: Vec<PaintedRow>,
    rows: &[Rc<Vec<vt::Cell>>],
    cursor: Option<(u16, u16)>,
    mut build: impl FnMut(&[vt::Cell], Option<usize>) -> Vec<RowOp>,
) -> Vec<PaintedRow> {
    let mut kept: HashMap<_, _> =
        last.into_iter().map(|p| ((Rc::as_ptr(&p.cells), p.cursor), p.ops)).collect();
    rows.iter()
        .enumerate()
        .map(|(y, row)| {
            let column = cursor.filter(|(_, cy)| *cy as usize == y).map(|(x, _)| x as usize);
            let ops = kept.remove(&(Rc::as_ptr(row), column)).unwrap_or_else(|| build(row, column));
            PaintedRow { cells: row.clone(), cursor: column, ops }
        })
        .collect()
}

/// A row's drawing: its backgrounds, merged into runs of one color, then its
/// text in runs of one style (wide characters, sprites and icons on their own),
/// then its underlines and strikethroughs.
pub(super) fn row_ops(row: &[vt::Cell], cell: Size<Pixels>, cursor: Option<usize>, window: &mut Window) -> Vec<RowOp> {
    // Right-to-left text is drawn in visual order; the cursor follows its cell.
    let settings = crate::settings::get();
    let visual = if settings.terminal_rtl { bidi_row(row) } else { None };
    let (row, cursor) = match &visual {
        Some(BidiRow { cells, map, .. }) => (cells.as_slice(), cursor.and_then(|c| map.iter().position(|&l| l == c))),
        None => (row, cursor),
    };
    let map = visual.as_ref().map(|visual| visual.map.as_slice());
    let ligatures = settings.font_ligatures;
    let mut ops = Vec::new();
    let mut x = 0;
    while x < row.len() {
        let Some(bg) = row[x].painted_bg() else {
            x += 1;
            continue;
        };
        let start = x;
        let selected = row[x].selection_bg.is_some();
        while x < row.len() && row[x].painted_bg() == Some(bg) && row[x].selection_bg.is_some() == selected {
            x += 1;
        }
        ops.push(RowOp::Bg { from: start, to: x, color: hsla(bg), selected });
    }
    let mut x = 0;
    while x < row.len() {
        let start = x;
        let c = &row[start];
        // Consume the first cell before dispatch: every path must make progress,
        // even when a private-use character has no bundled icon glyph.
        x += 1;
        if c.text.is_empty() && c.underline.is_none() && !c.strike {
            continue;
        }
        let color = cell_color(c);
        if crate::sprites::is_sprite(&c.text) {
            ops.push(RowOp::Sprite { x: start, text: c.text.clone(), color });
            continue;
        }
        let mut text_font = cell_font(c.bold, c.italic);
        if let Some(icon) = fallback_icon(&c.text, &text_font, window.text_system()) {
            // Fit missing icons from the bundled font by their outlines:
            // centered, as tall as fits, two cells wide when a space
            // follows (prompts, statuslines, file trees).
            let room = if row.get(x).is_none_or(|d| d.text.trim().is_empty()) { 2.0 } else { 1.0 };
            let (w, h) = (f32::from(cell.width) * room, f32::from(cell.height));
            let (gw, gh) = ((icon.x1 - icon.x0).max(1.0), (icon.y1 - icon.y0).max(1.0));
            // Up to ~1.5 cells of two, so it doesn't touch the next word.
            let scale = (w * if room > 1.0 { 0.75 } else { 0.9 } / gw).min(h * 0.72 / gh);
            // Centered in its own cell; a wider icon starts at the cell
            // and spills into the space after it.
            let cw = f32::from(cell.width);
            let left = ((cw - gw * scale) / 2.0).max(0.0) - icon.x0 * scale;
            let baseline = (h - gh * scale) / 2.0 + icon.y1 * scale;
            let font = window.text_system().resolve_font(&font(crate::settings::SYMBOLS_FONT));
            let size = px(scale * icon.units_per_em);
            ops.push(RowOp::Icon { x: start, offset: point(px(left), px(baseline)), font, glyph: GlyphId(icon.id), size, color });
            continue;
        }
        let fitted_size = fallback_size(c, &text_font, cell.width, window.text_system());
        let mut text = if c.text.is_empty() { " ".to_owned() } else { c.text.clone() };
        let mut positions = vec![(0, px(0.0))];
        // Shape the cursor cell separately, so its plain glyph doesn't cover a ligature.
        if !c.wide && fitted_size.is_none() && cursor != Some(start) {
            while x < row.len() {
                let d = &row[x];
                let same = !d.wide
                    && (!ligatures || d.painted_bg() == c.painted_bg())
                    && d.fg == c.fg
                    && d.bold == c.bold
                    && d.italic == c.italic
                    && d.faint == c.faint
                    && d.underline == c.underline
                    && d.strike == c.strike;
                // Bundled fallback icons are fitted separately from the text run.
                if !same || cursor == Some(x) || (d.text.is_empty() && d.underline.is_none() && !d.strike) || crate::sprites::is_sprite(&d.text) || fallback_icon(&d.text, &text_font, window.text_system()).is_some() || fallback_size(d, &text_font, cell.width, window.text_system()).is_some() {
                    break;
                }
                positions.push((text.len(), cell.width * (x - start) as f32));
                text.push_str(if d.text.is_empty() { " " } else { &d.text });
                x += 1;
            }
        }
        // Right-to-left letters are shaped in reading order (Arabic joining) and each
        // glyph is placed in the cell where its letter shows.
        if map.is_some() && x - start > 1 {
            let order = bidi_shaping_order(row, start..x, map);
            if order.iter().zip(start..x).any(|(a, b)| *a != b) {
                text.clear();
                positions.clear();
                for index in order {
                    positions.push((text.len(), cell.width * (index - start) as f32));
                    text.push_str(if row[index].text.is_empty() { " " } else { &row[index].text });
                }
            }
        }
        if text.trim_matches(' ').is_empty() && c.underline.is_none() && !c.strike {
            continue;
        }
        if ligatures && needs_ligatures(&text, &text_font) {
            text_font.features = ligature_features(true);
        }
        let run = TextRun {
            len: text.len(),
            font: text_font,
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let width = cell.width * if c.wide { 2.0 } else { (x - start) as f32 };
        let line = window.text_system().shape_line(text.into(), fitted_size.unwrap_or_else(|| px(crate::settings::font_size())), &[run], None)
            .with_cell_positions(&positions, width);
        ops.push(RowOp::Text { x: start, line });
    }
    row_decorations(row, &mut ops);
    ops
}

/// A cell's text color, dimmed when faint.
pub(super) fn cell_color(c: &vt::Cell) -> Hsla {
    hsla(c.fg).opacity(if c.faint { 0.6 } else { 1.0 })
}

/// A row's underlines and strikethroughs, from its cells alone, so sprites,
/// icons and blanks get them too. Neighbours that look the same share one.
pub(super) fn row_decorations(row: &[vt::Cell], ops: &mut Vec<RowOp>) {
    let mut x = 0;
    while x < row.len() {
        let c = &row[x];
        let start = x;
        x += if c.wide { 2 } else { 1 };
        if c.underline.is_none() && !c.strike {
            continue;
        }
        let color = cell_color(c);
        let underline = c.underline.map(|s| (s, c.underline_color.map_or(color, |u| hsla(u).opacity(color.a))));
        let strike = c.strike.then_some(color);
        match ops.last_mut() {
            Some(RowOp::Decoration { to, underline: u, strike: s, .. }) if *to == start && *u == underline && *s == strike => *to = x,
            _ => ops.push(RowOp::Decoration { from: start, to: x, underline, strike }),
        }
    }
}

/// Where the grid is painted: its corner, the size of a cell, and how many pixels of the screen a point has.
#[derive(Clone, Copy)]
pub(super) struct Place {
    pub(super) origin: Point<Pixels>,
    pub(super) cell: Size<Pixels>,
    pub(super) scale: f32,
}

impl Place {
    fn snap(&self, v: Pixels) -> Pixels {
        px((f32::from(v) * self.scale).round() / self.scale)
    }

    /// A cell's corner.
    pub(super) fn at(&self, x: usize, y: usize) -> Point<Pixels> {
        self.origin + point(self.cell.width * x as f32, self.cell.height * y as f32)
    }

    /// Edges round to device pixels, so cells side by side meet without seams.
    pub(super) fn snap_box(&self, b: Bounds<Pixels>) -> Bounds<Pixels> {
        let (x0, x1) = (self.snap(b.origin.x), self.snap(b.origin.x + b.size.width));
        let (y0, y1) = (self.snap(b.origin.y), self.snap(b.origin.y + b.size.height));
        Bounds::new(point(x0, y0), size(x1 - x0, y1 - y0))
    }
}

/// Where a program's picture lies.
#[derive(PartialEq)]
enum ImageLayer {
    BelowBackground,
    BelowText,
    AboveText,
}

/// The pictures on the screen now, uploaded once for as long as they show.
fn grid_images(g: &mut Grid, place: Place) -> Vec<(ImageLayer, Bounds<Pixels>, Arc<RenderImage>)> {
    let held = g.vt.render_hold_deadline().is_some();
    let placements = g.vt.placements_for_paint().to_vec();
    let mut images = Vec::new();
    let mut keep = std::collections::HashSet::new();
    for p in &placements {
        let key = (p.image, p.generation, p.source);
        keep.insert(key);
        if !held
            && !g.images.contains_key(&key)
            && let Some((w, h, bgra)) = g.vt.image_bgra(p.image, p.source)
            && let Some(buf) = image::RgbaImage::from_raw(w, h, bgra)
        {
            g.images.insert(key, Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)])));
        }
        if let Some(img) = g.images.get(&key) {
            let [x, y, width, height] = p.pixel_geometry(f32::from(place.cell.width), f32::from(place.cell.height), place.scale);
            let pos = place.origin + point(px(x), px(y));
            // Placeholder runs contain no text and keep their fixed layer.
            let layer = if p.cell_pixels.is_some() || p.z >= 0 {
                ImageLayer::AboveText
            } else if p.z < i32::MIN / 2 {
                ImageLayer::BelowBackground
            } else {
                ImageLayer::BelowText
            };
            images.push((layer, Bounds::new(pos, size(px(width), px(height))), img.clone()));
        }
    }
    g.images.retain(|k, _| keep.contains(k));
    images
}

/// Cells and columns in the frame are logical; a right-to-left row shows them reordered.
pub(super) fn visual_row(frame: &vt::Frame, y: usize) -> Option<BidiRow> {
    if crate::settings::get().terminal_rtl { frame.rows.get(y).and_then(|row| bidi_row(row)) } else { None }
}

fn visual_column(frame: &vt::Frame, x: u16, y: u16) -> usize {
    visual_row(frame, y as usize).and_then(|visual| visual.map.iter().position(|&l| l == x as usize)).unwrap_or(x as usize)
}

pub(super) fn paint_grid(bounds: Bounds<Pixels>, grid: &Rc<RefCell<Grid>>, focused: bool, window: &mut Window, cx: &mut App) {
    let mut g = grid.borrow_mut();
    let cell = g.cell;
    let metrics = cell_metrics(window);
    let (pad_x, pad_y) = pad();
    // Rows rarely fill the height exactly: split what's left above and below.
    let spare = (f32::from(bounds.size.height) - 2.0 * pad_y - f32::from(cell.height) * g.vt.rows as f32).max(0.0);
    let scale = window.scale_factor();
    let frame = g.vt.frame();
    let origin = bounds.origin + point(px(pad_x), px(pad_y + (spare / 2.0).floor()));
    let place = Place { origin, cell, scale };
    let origin = point(place.snap(origin.x), place.snap(origin.y));
    let place = Place { origin, ..place };
    g.origin = origin;
    let images = grid_images(&mut g, place);
    let link_spans = g.link_spans.clone();
    let marked = g.marked.clone();
    drop(g);

    // (A background the program chose is painted in a see-through window too.)
    if frame.bg != vt::theme().bg || !see_through(window, cx) {
        window.paint_quad(fill(bounds, hsla(frame.bg)));
    }
    let paint_images = |layer: ImageLayer, window: &mut Window| {
        for (image_layer, b, img) in &images {
            if *image_layer == layer {
                let _ = window.paint_image(*b, *b, Corners::default(), img.clone(), 0, false);
            }
        }
    };
    paint_images(ImageLayer::BelowBackground, window);

    // Each row's drawing is built once and painted again while the row is the
    // same: an agent's spinner line, or a line of output scrolling the screen,
    // rebuilds the rows that changed, not the whole screen.
    let settings = crate::settings::get();
    let ligatures = settings.font_ligatures;
    let cursor = frame.cursor_cell.filter(|_| ligatures);
    // The whole cell font and the bold weight, so a weight change redraws kept rows too.
    let with = (crate::settings::font_size().to_bits(), cell, cell_font(false, false), settings.font_weight_bold, crate::settings::fonts_added(), ligatures, settings.terminal_rtl);
    let mut last = std::mem::take(&mut grid.borrow_mut().painted);
    if grid.borrow().painted_with != with {
        last.clear();
    }
    let painted = keep_rows(last, &frame.rows, cursor, |row, column| row_ops(row, cell, column, window));

    let selection = paint_backgrounds(&painted, place, window);
    paint_images(ImageLayer::BelowText, window);

    // Keep selection and search highlights visible over negative-z images.
    for quad in selection {
        window.paint_quad(quad);
    }
    paint_found(&frame, place, window);
    paint_rows(&painted, place, metrics, window, cx);
    {
        let mut g = grid.borrow_mut();
        (g.painted, g.painted_with) = (painted, with);
    }

    paint_links(&link_spans, &frame, place, metrics, window);

    paint_images(ImageLayer::AboveText, window);

    let dark = {
        let mut g = grid.borrow_mut();
        g.blinks = frame.cursor.is_some_and(|c| c.blink);
        focused && g.blinks && g.dark
    };
    if let Some(cur) = frame.cursor.filter(|_| !dark) {
        paint_cursor(cur, &frame, place, focused, metrics, window, cx);
    }
    // What an input method is composing, at the cursor (hidden or not).
    if let (Some((cx_, cy_)), Some(text)) = (frame.cursor_cell, marked.filter(|t| !t.is_empty())) {
        paint_composed(&text, place.at(visual_column(&frame, cx_, cy_), cy_ as usize), hsla(frame.bg), place, metrics, window, cx);
    }
    {
        let mut g = grid.borrow_mut();
        g.cursor_at = frame.cursor_cell.map(|(x, y)| Bounds::new(place.at(visual_column(&frame, x, y), y as usize), cell));
        paint_scrollbar(&mut g, bounds, place, window);
    }
}

/// The rows' backgrounds. What is selected is handed back: it goes over the pictures behind the text.
fn paint_backgrounds(painted: &[PaintedRow], place: Place, window: &mut Window) -> Vec<PaintQuad> {
    let mut selection = Vec::new();
    for (y, row) in painted.iter().enumerate() {
        for op in row.ops.iter() {
            if let RowOp::Bg { from, to, color, selected } = op {
                let b = Bounds::new(place.at(*from, y), size(place.cell.width * (to - from) as f32, place.cell.height));
                let quad = fill(place.snap_box(b), *color);
                if *selected {
                    selection.push(quad);
                } else {
                    window.paint_quad(quad);
                }
            }
        }
    }
    selection
}

/// What the search found, the one it stands on stronger.
fn paint_found(frame: &vt::Frame, place: Place, window: &mut Window) {
    for selected in [false, true] {
        for span in frame.search_spans.iter().filter(|span| span.selected == selected) {
            let y = span.row as usize;
            let Some(row) = frame.rows.get(y) else { continue };
            let start = span.start as usize;
            let end = (span.end as usize + 1).min(row.len());
            if start >= end {
                continue;
            }
            let opacity = if selected { 0.55 } else { 0.28 };
            let highlight = crate::settings::color("accent").opacity(opacity);
            let runs = visual_row(frame, y).map(|visual| bidi_visual_runs(&visual.map, start, end - 1));
            for &(from, to) in runs.as_deref().unwrap_or(&[(start, end - 1)]) {
                let b = Bounds::new(place.at(from, y), size(place.cell.width * (to + 1 - from) as f32, place.cell.height));
                window.paint_quad(fill(place.snap_box(b), highlight));
            }
        }
    }
}

/// The lines under the link the pointer is on.
fn paint_links(spans: &[(u16, u16, u16)], frame: &vt::Frame, place: Place, metrics: CellMetrics, window: &mut Window) {
    for &(y, x0, x1) in spans {
        let Some(row) = frame.rows.get(y as usize) else { continue };
        let color = row.get(x0 as usize).map_or(hsla(vt::theme().fg), |c| hsla(c.fg));
        let (x0, x1) = (x0 as usize, (x1 as usize + 1).min(row.len()));
        if x0 >= x1 {
            continue;
        }
        let runs = visual_row(frame, y as usize).map(|visual| bidi_visual_runs(&visual.map, x0, x1 - 1));
        for &(from, to) in runs.as_deref().unwrap_or(&[(x0, x1 - 1)]) {
            let line = Bounds::new(place.at(from, y as usize) + point(px(0.0), metrics.underline), size(place.cell.width * (to + 1 - from) as f32, metrics.underline_thickness));
            window.paint_quad(fill(place.snap_box(line), color));
        }
    }
}

/// The rows' text, icons and lines, over their backgrounds.
fn paint_rows(painted: &[PaintedRow], place: Place, metrics: CellMetrics, window: &mut Window, cx: &mut App) {
    for (y, row) in painted.iter().enumerate() {
        for op in row.ops.iter() {
            match op {
                RowOp::Bg { .. } => {}
                RowOp::Sprite { x, text, color } => crate::sprites::paint(text, Bounds::new(place.at(*x, y), place.cell), *color, window),
                RowOp::Icon { x, offset, font, glyph, size, color } => {
                    let _ = window.paint_glyph(place.at(*x, y) + *offset, *font, *glyph, *size, *color);
                }
                RowOp::Text { x, line } => {
                    paint_cell_text(line, place.at(*x, y), metrics, window, cx);
                }
                RowOp::Decoration { from, to, underline, strike } => {
                    underline::paint((*from, *to), y, *underline, *strike, place, metrics, window);
                }
            }
        }
    }
}
