//! What is on the screen now, as the view draws it, and whether that changed.
use super::*;

#[derive(Clone, Default, PartialEq)]
pub struct Cell {
    /// Empty for blank cells and for the tail half of a wide character.
    pub text: String,
    pub fg: Rgb,
    pub bg: Option<Rgb>,
    pub selection_bg: Option<Rgb>,
    pub bold: bool,
    pub italic: bool,
    pub underline: Option<Underline>,
    /// The underline's own color (SGR 58); `None` draws it in the text's color.
    pub underline_color: Option<Rgb>,
    pub strike: bool,
    pub wide: bool,
}

impl Cell {
    pub fn painted_bg(&self) -> Option<Rgb> {
        self.selection_bg.or(self.bg)
    }
}

/// How a cell is underlined (SGR 4, 4:1 to 4:5, 21).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Underline {
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Bar,
    Underline,
    Hollow,
}

#[derive(Clone, Copy)]
pub struct Cursor {
    pub x: u16,
    pub y: u16,
    pub shape: CursorShape,
    pub blink: bool,
    pub color: Rgb,
}

pub struct Frame {
    /// A row that didn't change since the last frame is the same `Rc`, even
    /// when it moved (output scrolled).
    pub rows: Vec<Rc<Vec<Cell>>>,
    pub cursor: Option<Cursor>,
    /// The cursor's cell even when the program hides it (agents draw their
    /// own): where input methods put their candidate window.
    pub cursor_cell: Option<(u16, u16)>,
    pub bg: Rgb,
    pub alt_screen: bool,
    /// What the search found, lit already: for the lines round them.
    pub search_spans: Vec<SearchSpan>,
}

/// What of the cursor a frame shows: (on screen, x, y, visible, style).
pub(super) type CursorKey = (bool, u16, u16, bool, i32);

impl Vt {
    /// Whether output since the last frame changed what's on screen: a title,
    /// or a cursor parked where it was, needs no frame.
    pub fn shows_change(&mut self) -> bool {
        if self.shared.held_since.is_some() {
            return true;
        }
        unsafe {
            let state = self.shared.state;
            self.shared.capture(self.term);
            let mut dirty: GhosttyRenderStateDirty = GHOSTTY_RENDER_STATE_DIRTY_FULL;
            ghostty_render_state_get(state, GHOSTTY_RENDER_STATE_DATA_DIRTY, &mut dirty as *mut _ as *mut c_void);
            dirty != GHOSTTY_RENDER_STATE_DIRTY_FALSE || self.drawable() != self.drawn
        }
    }

    /// The cursor and the colors (from the updated render state), and the kitty
    /// images' generation.
    pub(super) unsafe fn drawable(&self) -> (CursorKey, u64, u64) {
        unsafe {
            let mut cur = GhosttyRenderStateCursor { size: std::mem::size_of::<GhosttyRenderStateCursor>(), ..Default::default() };
            ghostty_render_state_get(self.shared.state, GHOSTTY_RENDER_STATE_DATA_CURSOR, &mut cur as *mut _ as *mut c_void);
            let cursor = (cur.viewport_has_value, cur.viewport_x, cur.viewport_y, cur.visible, cur.visual_style as i32);
            let mut c = GhosttyRenderStateColors { size: std::mem::size_of::<GhosttyRenderStateColors>(), ..Default::default() };
            ghostty_render_state_get(self.shared.state, GHOSTTY_RENDER_STATE_DATA_COLORS, &mut c as *mut _ as *mut c_void);
            let mut h = std::hash::DefaultHasher::new();
            let rgb = |h: &mut std::hash::DefaultHasher, x: GhosttyColorRgb| std::hash::Hash::hash(&(x.r, x.g, x.b), h);
            for x in [c.background, c.foreground].into_iter().chain(c.palette).chain(c.cursor_has_value.then_some(c.cursor)) {
                rgb(&mut h, x);
            }
            let colors = std::hash::Hasher::finish(&h);
            let mut generation = 0u64;
            let mut g: GhosttyKittyGraphics = std::ptr::null_mut();
            if ghostty_terminal_get(self.term, GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS, &mut g as *mut _ as *mut c_void) == GHOSTTY_SUCCESS && !g.is_null() {
                ghostty_kitty_graphics_get(g, GHOSTTY_KITTY_GRAPHICS_DATA_GENERATION, &mut generation as *mut _ as *mut c_void);
            }
            (cursor, generation, colors)
        }
    }

    pub fn render_hold_deadline(&self) -> Option<Instant> {
        self.shared.held_since.map(|since| since + MAX_HOLD)
    }

    /// Updates the render state (respecting synchronized output) and reads one frame.
    pub fn frame(&mut self) -> Frame {
        unsafe {
            if let Some(since) = self.shared.held_since
                && since.elapsed() >= MAX_HOLD
            {
                let cfg = GhosttyTerminalModeConfig { mode: SYNC_OUTPUT, value: false };
                ghostty_terminal_set(self.term, GHOSTTY_TERMINAL_OPT_MODE, &cfg as *const _ as *const c_void);
                self.shared.held_since = None;
            }
            let state = self.shared.state;
            if self.shared.held_since.is_none() {
                self.shared.capture(self.term);
            }

            let mut colors = GhosttyRenderStateColors { size: std::mem::size_of::<GhosttyRenderStateColors>(), ..Default::default() };
            ghostty_render_state_get(state, GHOSTTY_RENDER_STATE_DATA_COLORS, &mut colors as *mut _ as *mut c_void);
            let fg_default = Rgb::from(colors.foreground);
            let bg_default = Rgb::from(colors.background);

            // Rows libghostty keeps clean are taken as read last frame (see
            // "Row Identity" in its render.h); a resize or new colors (which
            // don't mark rows dirty) read them all.
            let with = (self.cols, self.drawable().2);
            let mut dirty: GhosttyRenderStateDirty = GHOSTTY_RENDER_STATE_DIRTY_FULL;
            ghostty_render_state_get(state, GHOSTTY_RENDER_STATE_DATA_DIRTY, &mut dirty as *mut _ as *mut c_void);
            let all = dirty == GHOSTTY_RENDER_STATE_DIRTY_FULL || with != self.seen_with;
            let mut seen = HashMap::with_capacity(self.rows as usize);
            let mut rows = Vec::with_capacity(self.rows as usize);
            ghostty_render_state_get(state, GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR, &mut self.rows_it as *mut _ as *mut c_void);
            while ghostty_render_state_row_iterator_next(self.rows_it) {
                let mut sel = GhosttyRenderStateRowSelection { size: std::mem::size_of::<GhosttyRenderStateRowSelection>(), ..Default::default() };
                let selected = ghostty_render_state_row_get(self.rows_it, GHOSTTY_RENDER_STATE_ROW_DATA_SELECTION, &mut sel as *mut _ as *mut c_void)
                    == GHOSTTY_SUCCESS;
                let selection = selected.then_some((sel.start_x, sel.end_x));
                let mut id = GhosttyRenderStateRowId::default();
                let known = ghostty_render_state_row_get(self.rows_it, GHOSTTY_RENDER_STATE_ROW_DATA_ID, &mut id as *mut _ as *mut c_void) == GHOSTTY_SUCCESS;
                // Everything changed: every row is read again.
                let mut row_dirty = true;
                if !all {
                    ghostty_render_state_row_get(self.rows_it, GHOSTTY_RENDER_STATE_ROW_DATA_DIRTY, &mut row_dirty as *mut _ as *mut c_void);
                }
                let last = known.then(|| self.seen.get(&id.bits).cloned()).flatten();
                let row = match last {
                    Some((row, s)) if !row_dirty && s == selection => row,
                    _ => {
                        ghostty_render_state_row_get(self.rows_it, GHOSTTY_RENDER_STATE_ROW_DATA_CELLS, &mut self.cells as *mut _ as *mut c_void);
                        let mut row = Vec::with_capacity(self.cols as usize);
                        let mut x: u16 = 0;
                        while ghostty_render_state_row_cells_next(self.cells) {
                            row.push(self.read_cell(fg_default, &colors.palette, selected && x >= sel.start_x && x <= sel.end_x));
                            x += 1;
                        }
                        // libghostty marks every row dirty when the screen
                        // scrolls: a row that only moved stays the same `Rc`.
                        match last {
                            Some((last, _)) if *last == row => last,
                            _ => Rc::new(row),
                        }
                    }
                };
                if known {
                    seen.insert(id.bits, (row.clone(), selection));
                }
                rows.push(row);
            }
            (self.seen, self.seen_with) = (seen, with);

            let mut cur = GhosttyRenderStateCursor { size: std::mem::size_of::<GhosttyRenderStateCursor>(), ..Default::default() };
            ghostty_render_state_get(state, GHOSTTY_RENDER_STATE_DATA_CURSOR, &mut cur as *mut _ as *mut c_void);
            let cursor = (cur.visible && cur.viewport_has_value).then(|| Cursor {
                x: if cur.wide_tail { cur.viewport_x.saturating_sub(1) } else { cur.viewport_x },
                y: cur.viewport_y,
                shape: match cur.visual_style {
                    GHOSTTY_RENDER_STATE_CURSOR_VISUAL_STYLE_BAR => CursorShape::Bar,
                    GHOSTTY_RENDER_STATE_CURSOR_VISUAL_STYLE_UNDERLINE => CursorShape::Underline,
                    GHOSTTY_RENDER_STATE_CURSOR_VISUAL_STYLE_BLOCK_HOLLOW => CursorShape::Hollow,
                    _ => CursorShape::Block,
                },
                blink: cur.blinking,
                color: if colors.cursor_has_value { colors.cursor.into() } else { fg_default },
            });

            let mut drawn = self.drawable();
            if self.shared.held_since.is_some() {
                // Kitty images still show the last painted generation.
                drawn.1 = self.drawn.1;
            }
            self.drawn = drawn;
            self.rendered_alt = self.shared.captured_alt;
            ghostty_render_state_clean(state);
            let cursor_cell = cur.viewport_has_value.then_some((cur.viewport_x, cur.viewport_y));
            let search_spans = self.search_spans();
            self.light_rows(&mut rows, &search_spans);
            Frame { rows, cursor, cursor_cell, bg: bg_default, alt_screen: self.shared.captured_alt, search_spans }
        }
    }

    pub(super) unsafe fn read_cell(&mut self, fg_default: Rgb, palette: &[GhosttyColorRgb; 256], selected: bool) -> Cell {
        unsafe {
            let c = self.cells;
            let mut raw: GhosttyCell = Default::default();
            ghostty_render_state_row_cells_get(c, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW, &mut raw as *mut _ as *mut c_void);
            let mut wide: GhosttyCellWide = GHOSTTY_CELL_WIDE_NARROW;
            ghostty_cell_get(raw, GHOSTTY_CELL_DATA_WIDE, &mut wide as *mut _ as *mut c_void);

            let mut style = GhosttyStyle { size: std::mem::size_of::<GhosttyStyle>(), ..Default::default() };
            ghostty_render_state_row_cells_get(c, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE, &mut style as *mut _ as *mut c_void);

            let mut fg = GhosttyColorRgb::default();
            let fg = if ghostty_render_state_row_cells_get(c, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_FG_COLOR, &mut fg as *mut _ as *mut c_void)
                == GHOSTTY_SUCCESS
            {
                Rgb::from(fg)
            } else {
                fg_default
            };
            let mut bg = GhosttyColorRgb::default();
            let bg = (ghostty_render_state_row_cells_get(c, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_BG_COLOR, &mut bg as *mut _ as *mut c_void)
                == GHOSTTY_SUCCESS)
                .then(|| Rgb::from(bg));

            // Windows shows the links a program marked at all times, the Mac the one under the pointer.
            let mut linked = false;
            if cfg!(windows) {
                ghostty_cell_get(raw, GHOSTTY_CELL_DATA_HAS_HYPERLINK, &mut linked as *mut _ as *mut c_void);
            }
            let mut text = String::new();
            if wide != GHOSTTY_CELL_WIDE_SPACER_TAIL && wide != GHOSTTY_CELL_WIDE_SPACER_HEAD && !style.invisible {
                let mut len: u32 = 0;
                ghostty_render_state_row_cells_get(c, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_LEN, &mut len as *mut _ as *mut c_void);
                if len > 0 {
                    let mut cps = vec![0u32; len as usize];
                    ghostty_render_state_row_cells_get(c, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_BUF, cps.as_mut_ptr() as *mut c_void);
                    text = cps.into_iter().filter_map(char::from_u32).collect();
                }
            }

            if text.starts_with('\u{10eeee}') {
                text.clear();
                style.underline = 0;
                style.strikethrough = false;
            }

            let (fg, bg, selection_bg) = self.colours(&style, (fg, bg), palette, preserves_graphics_color(&text), selected);

            let underline = match style.underline as GhosttySgrUnderline {
                _ if linked => Some(Underline::Dashed),
                GHOSTTY_SGR_UNDERLINE_NONE => None,
                GHOSTTY_SGR_UNDERLINE_DOUBLE => Some(Underline::Double),
                GHOSTTY_SGR_UNDERLINE_CURLY => Some(Underline::Curly),
                GHOSTTY_SGR_UNDERLINE_DOTTED => Some(Underline::Dotted),
                GHOSTTY_SGR_UNDERLINE_DASHED => Some(Underline::Dashed),
                _ => Some(Underline::Single),
            };
            // Reverse video swaps the text's colors, not the underline's own.
            // Lazy, so cells without an underline skip the decode.
            let underline_color = underline.filter(|_| !(cfg!(target_os = "macos") && selected)).and_then(|_| match style.underline_color.tag {
                GHOSTTY_STYLE_COLOR_PALETTE => Some(Rgb::from(palette[style.underline_color.value.palette as usize])),
                GHOSTTY_STYLE_COLOR_RGB => Some(Rgb::from(style.underline_color.value.rgb)),
                _ => None,
            });

            Cell {
                text,
                fg,
                bg,
                selection_bg,
                bold: style.bold,
                italic: style.italic,
                underline,
                underline_color,
                strike: style.strikethrough,
                wide: wide == GHOSTTY_CELL_WIDE_WIDE,
            }
        }
    }

    /// The colours a cell is drawn in, from its own: of its letter, of what is behind it, and of that when it is selected.
    fn colours(&self, style: &GhosttyStyle, (fg, bg): (Rgb, Option<Rgb>), palette: &[GhosttyColorRgb; 256], graphics: bool, selected: bool) -> (Rgb, Option<Rgb>, Option<Rgb>) {
        let theme = &self.theme;
        let (mut fg, bg, own) = if style.inverse { (bg.unwrap_or(theme.bg), Some(fg), &style.bg_color) } else { (fg, bg, &style.fg_color) };
        // Bold text takes the bright one of the theme's first colours; white stays as it is on the Mac.
        const BRIGHT: u8 = if cfg!(windows) { 8 } else { 7 };
        // SAFETY: the tag says which of them it holds.
        if let Some(n) = (own.tag == GHOSTTY_STYLE_COLOR_PALETTE).then(|| unsafe { own.value.palette }).filter(|n| style.bold && *n < BRIGHT) {
            fg = palette[usize::from(n) + 8].into();
        }
        let behind = bg.unwrap_or(theme.bg);
        if selected {
            if cfg!(target_os = "macos") {
                return (theme.selection_fg, bg, Some(theme.selection_bg));
            }
            let selection = bg.map_or(theme.selection_bg, |bg| mix(bg, theme.selection_bg, 0.5));
            return (if graphics { mix(fg, theme.selection_bg, 0.5) } else { readable(theme.selection_fg, selection, LEAST_CONTRAST) }, bg, Some(selection));
        }
        if cfg!(windows) {
            // What is dim needs half of the contrast, or nothing would be left of its dimness.
            let seen = if graphics { fg } else { readable(fg, behind, if style.faint { LEAST_CONTRAST / 2.0 } else { LEAST_CONTRAST }) };
            return (if style.faint && seen == fg { mix(fg, behind, 0.5) } else { seen }, bg, None);
        }
        if style.faint {
            fg = mix(fg, behind, 0.5);
        }
        (if graphics { fg } else { readable(fg, behind, LEAST_CONTRAST) }, bg, None)
    }
}

/// The link under the pointer, on the Mac: in the theme's colour for one, over dashes.
pub fn show_link(rows: &mut [Rc<Vec<Cell>>], spans: &[(u16, u16, u16)]) {
    let theme = theme();
    for (y, from, to) in spans {
        let Some(row) = rows.get_mut(usize::from(*y)) else { continue };
        for cell in Rc::make_mut(row).iter_mut().take(usize::from(*to) + 1).skip(usize::from(*from)) {
            if cell.selection_bg.is_none() {
                cell.fg = readable(theme.link, cell.bg.unwrap_or(theme.bg), LEAST_CONTRAST);
            }
            (cell.underline, cell.underline_color) = (Some(Underline::Dashed), None);
        }
    }
}
