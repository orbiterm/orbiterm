//! A terminal's screen as it stands, cell by cell, for the ones that read what an AI shows there.

/// What is behind a cell when it isn't the terminal's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behind {
    Palette(u8),
    Colour(u8, u8, u8),
}

#[derive(Clone, Debug, Default)]
pub struct Look {
    /// Empty for a blank cell and for the second half of a wide letter.
    pub text: String,
    pub dim: bool,
    pub inverse: bool,
    /// In the terminal's bright black, as some draw what is only a hint.
    pub grey: bool,
    /// In the terminal's own colour for text.
    pub plain: bool,
    pub behind: Option<Behind>,
}

#[derive(Clone, Debug, Default)]
pub struct Screen {
    pub rows: Vec<Vec<Look>>,
    pub cols: usize,
    /// The cursor's cell: column, row.
    pub cursor: (usize, usize),
    /// The program takes a paste in one piece (it switched mode 2004 on).
    pub takes_paste: bool,
}
