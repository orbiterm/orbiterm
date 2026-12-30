//! View models for the screens: typed state the board, the strip and the pickers draw from, plus the filters that make them.

use crate::library::{Library, NoteRow, ProjectRow};

/// What the board shows: the notes that pass the project filter and the search words, pinned first as the library orders them.
#[derive(Debug, Clone, Default)]
pub struct BoardQuery {
    /// Only notes of this project folder (None: all).
    pub project: Option<String>,
    pub search: String,
}

#[derive(Debug, Clone)]
pub struct Board {
    pub tiles: Vec<NoteRow>,
    pub projects: Vec<ProjectRow>,
    pub total: usize,
    pub hidden_from_ai: usize,
}

pub fn board(lib: &Library, q: &BoardQuery) -> Board {
    let rows = lib.rows();
    let total = rows.len();
    let words: Vec<String> = q.search.split_whitespace().map(str::to_lowercase).collect();
    let tiles = rows
        .into_iter()
        .filter(|r| q.project.as_ref().is_none_or(|p| r.project.as_ref().is_some_and(|(d, _)| d == p)))
        .filter(|r| {
            let hay = format!("{} {}", r.name, r.preview).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect();
    Board { tiles, projects: lib.projects(), total, hidden_from_ai: lib.hidden_count() }
}
