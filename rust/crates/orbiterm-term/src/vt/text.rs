//! The terminal's text, row by row.
use super::*;
use orbiterm_base::screen::{Behind, Look, Screen};

pub(super) const MAX_TERMINAL_ROWS: u64 = 128;

pub struct TextRows {
    pub total: u64,
    pub rows: Vec<TextRow>,
}

pub struct TextRow {
    pub cells: Vec<TextCell>,
    pub wrapped: bool,
}

pub struct TextCell {
    pub text: String,
    pub wide: bool,
}

pub(super) fn row_wraps(reference: &GhosttyGridRef) -> bool {
    let mut row: GhosttyRow = Default::default();
    let mut wrapped = false;
    unsafe {
        ghostty_grid_ref_row(reference, &mut row) == GHOSTTY_SUCCESS
            && ghostty_row_get(row, GHOSTTY_ROW_DATA_WRAP, &mut wrapped as *mut _ as *mut c_void) == GHOSTTY_SUCCESS
            && wrapped
    }
}

pub(super) fn cell_grapheme(reference: &GhosttyGridRef) -> String {
    let mut stack = [0; 16];
    let mut len = 0;
    let result = unsafe { ghostty_grid_ref_graphemes(reference, stack.as_mut_ptr(), stack.len(), &mut len) };
    match result {
        GHOSTTY_SUCCESS => stack[..len].iter().filter_map(|&cp| char::from_u32(cp)).collect(),
        GHOSTTY_OUT_OF_SPACE => {
            let mut buffer = vec![0; len];
            let result = unsafe { ghostty_grid_ref_graphemes(reference, buffer.as_mut_ptr(), buffer.len(), &mut len) };
            if result != GHOSTTY_SUCCESS {
                return String::new();
            }
            buffer.into_iter().take(len).filter_map(char::from_u32).collect()
        }
        _ => String::new(),
    }
}

fn look(at: &GhosttyGridRef) -> Look {
    let mut cell: GhosttyCell = Default::default();
    let mut style = GhosttyStyle { size: std::mem::size_of::<GhosttyStyle>(), ..Default::default() };
    let mut width = GHOSTTY_CELL_WIDE_NARROW;
    let mut content = GHOSTTY_CELL_CONTENT_CODEPOINT;
    // SAFETY: each question gets a place of the type its answer has; a colour's tag says which of its values is there.
    unsafe {
        ghostty_grid_ref_cell(at, &mut cell);
        ghostty_grid_ref_style(at, &mut style);
        ghostty_cell_get(cell, GHOSTTY_CELL_DATA_WIDE, &mut width as *mut _ as *mut c_void);
        ghostty_cell_get(cell, GHOSTTY_CELL_DATA_CONTENT_TAG, &mut content as *mut _ as *mut c_void);
        // A row erased in a colour keeps it in the cells themselves.
        let behind = match content {
            GHOSTTY_CELL_CONTENT_BG_COLOR_PALETTE => {
                let mut n: GhosttyColorPaletteIndex = 0;
                ghostty_cell_get(cell, GHOSTTY_CELL_DATA_COLOR_PALETTE, &mut n as *mut _ as *mut c_void);
                Some(Behind::Palette(n))
            }
            GHOSTTY_CELL_CONTENT_BG_COLOR_RGB => {
                let mut c = GhosttyColorRgb::default();
                ghostty_cell_get(cell, GHOSTTY_CELL_DATA_COLOR_RGB, &mut c as *mut _ as *mut c_void);
                Some(Behind::Colour(c.r, c.g, c.b))
            }
            _ => match style.bg_color.tag {
                GHOSTTY_STYLE_COLOR_PALETTE => Some(Behind::Palette(style.bg_color.value.palette)),
                GHOSTTY_STYLE_COLOR_RGB => {
                    let c = style.bg_color.value.rgb;
                    Some(Behind::Colour(c.r, c.g, c.b))
                }
                _ => None,
            },
        };
        let blank = matches!(width, GHOSTTY_CELL_WIDE_SPACER_HEAD | GHOSTTY_CELL_WIDE_SPACER_TAIL) || style.invisible;
        let fg = style.fg_color;
        Look {
            text: if blank { String::new() } else { cell_grapheme(at) },
            dim: style.faint,
            inverse: style.inverse,
            grey: fg.tag == GHOSTTY_STYLE_COLOR_PALETTE && fg.value.palette == 8,
            plain: fg.tag == GHOSTTY_STYLE_COLOR_NONE,
            behind,
        }
    }
}

impl Vt {
    pub(super) fn grid_ref(&self, tag: GhosttyPointTag, x: u16, y: u32) -> Option<GhosttyGridRef> {
        let mut r = GhosttyGridRef { size: std::mem::size_of::<GhosttyGridRef>(), ..Default::default() };
        let mut p = GhosttyPoint { tag, ..Default::default() };
        p.value.coordinate = GhosttyPointCoordinate { x, y };
        (unsafe { ghostty_terminal_grid_ref(self.term, p, &mut r) } == GHOSTTY_SUCCESS).then_some(r)
    }

    /// The text and width of the cells of viewport row `row`, as the screen holds
    /// them now (not as last painted): enough to find where right-to-left text
    /// shows. A wide character's tail cell is empty.
    pub fn viewport_row(&self, row: u16) -> Option<Vec<Cell>> {
        if row >= self.rows {
            return None;
        }
        let mut r = self.grid_ref(GHOSTTY_POINT_TAG_VIEWPORT, 0, row as u32)?;
        let mut cells = Vec::with_capacity(self.cols as usize);
        for x in 0..self.cols {
            r.x = x;
            let mut cell = Cell::default();
            unsafe {
                let mut raw: GhosttyCell = Default::default();
                ghostty_grid_ref_cell(&r, &mut raw);
                let mut wide: GhosttyCellWide = GHOSTTY_CELL_WIDE_NARROW;
                ghostty_cell_get(raw, GHOSTTY_CELL_DATA_WIDE, &mut wide as *mut _ as *mut c_void);
                cell.wide = wide == GHOSTTY_CELL_WIDE_WIDE;
                if wide != GHOSTTY_CELL_WIDE_SPACER_TAIL && wide != GHOSTTY_CELL_WIDE_SPACER_HEAD {
                    let text = cell_grapheme(&r);
                    if !text.is_empty() && !text.starts_with('\u{10eeee}') {
                        let mut style = GhosttyStyle { size: std::mem::size_of::<GhosttyStyle>(), ..Default::default() };
                        if ghostty_grid_ref_style(&r, &mut style) == GHOSTTY_SUCCESS && !style.invisible {
                            cell.text = text;
                        }
                    }
                }
            }
            cells.push(cell);
        }
        Some(cells)
    }

    pub fn text_rows(&self, from: u64, count: u64) -> TextRows {
        let total = self.scrollbar().total;
        let end = total.min(from.saturating_add(count.min(MAX_TERMINAL_ROWS)));
        let rows = (from..end).map_while(|y| self.text_row(u32::try_from(y).ok()?)).collect();
        TextRows { total, rows }
    }

    /// Everything it holds, its history too, as text: a wrapped line is one line.
    pub fn text(&self) -> String {
        let (mut text, mut from) = (String::new(), 0);
        loop {
            let part = self.text_rows(from, u64::MAX);
            if part.rows.is_empty() {
                break;
            }
            from += part.rows.len() as u64;
            for row in part.rows {
                let line: String = row.cells.iter().map(|c| if c.text.is_empty() { " " } else { c.text.as_str() }).collect();
                if row.wrapped {
                    text.push_str(&line);
                } else {
                    text.push_str(line.trim_end());
                    text.push('\n');
                }
            }
        }
        text
    }

    /// The screen as the program drew it, wherever the user has scrolled.
    pub fn screen(&self) -> Screen {
        let rows = (0..u32::from(self.rows)).map(|y| self.look_row(y)).collect();
        let (x, y) = self.cursor_cell();
        Screen { rows, cols: usize::from(self.cols), cursor: (usize::from(x), usize::from(y)), takes_paste: self.mode(BRACKETED_PASTE) }
    }

    fn look_row(&self, y: u32) -> Vec<Look> {
        let Some(mut at) = self.grid_ref(GHOSTTY_POINT_TAG_ACTIVE, 0, y) else { return Vec::new() };
        (0..self.cols)
            .map(|x| {
                at.x = x;
                look(&at)
            })
            .collect()
    }

    pub(super) fn text_row(&self, y: u32) -> Option<TextRow> {
        let mut reference = self.grid_ref(GHOSTTY_POINT_TAG_SCREEN, 0, y)?;
        let wrapped = row_wraps(&reference);
        let mut cells = Vec::with_capacity(self.cols as usize);
        for x in 0..self.cols {
            reference.x = x;
            let mut cell: GhosttyCell = Default::default();
            let mut width = GHOSTTY_CELL_WIDE_NARROW;
            unsafe {
                ghostty_grid_ref_cell(&reference, &mut cell);
                ghostty_cell_get(cell, GHOSTTY_CELL_DATA_WIDE, &mut width as *mut _ as *mut c_void);
            }
            if matches!(width, GHOSTTY_CELL_WIDE_SPACER_HEAD | GHOSTTY_CELL_WIDE_SPACER_TAIL) {
                continue;
            }
            cells.push(TextCell {
                text: cell_grapheme(&reference),
                wide: width == GHOSTTY_CELL_WIDE_WIDE,
            });
        }
        Some(TextRow { cells, wrapped })
    }
}
