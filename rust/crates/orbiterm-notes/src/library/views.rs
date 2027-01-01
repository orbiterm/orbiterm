//! What the screens show of the notes: the list, the cards, the projects, a search.
use super::*;

/// What the board draws for a note.
#[derive(Debug, Clone)]
pub struct NoteRow {
    pub id: String,
    pub name: String,
    pub title: String,
    pub created: f64,
    pub changed: f64,
    pub pinned: bool,
    pub in_window: bool,
    pub session: Option<(String, String)>,
    pub project: Option<(String, String)>,
    pub shared: bool,
    pub ai_hidden: bool,
    pub chars: usize,
    pub version: String,
    pub preview: String,
}

/// A note on the board.
#[derive(Debug, Clone)]
pub struct Card {
    pub id: String,
    /// Its first line, else `name`.
    pub title: String,
    pub name: String,
    pub changed: f64,
    pub pinned: bool,
    pub in_window: bool,
    /// (folder, name)
    pub project: Option<(String, String)>,
    pub shared: Option<Value>,
    pub ai_hidden: bool,
    /// Its first forty blocks.
    pub lines: Vec<Block>,
}

#[derive(Debug, Clone)]
pub struct Brief {
    /// Its first line with words in it, else `given`.
    pub name: String,
    /// The name it was made with ("note3").
    pub given: String,
    pub changed: f64,
    pub pinned: bool,
    pub in_window: bool,
    pub project: Option<String>,
    /// The sharing fields (`id`, `me`, `owner`, `members`).
    pub shared: Option<Value>,
    pub ai_hidden: bool,
}

#[derive(Debug, Clone)]
pub struct ProjectRow {
    pub dir: String,
    pub name: String,
    pub label: String,
    pub count: usize,
    pub last: f64,
}

pub(super) fn labelled(mut list: Vec<ProjectRow>) -> Vec<ProjectRow> {
    let names: Vec<String> = list.iter().map(|p| p.name.clone()).collect();
    for p in &mut list {
        p.label = if names.iter().filter(|n| **n == p.name).count() > 1 {
            let parts: Vec<&str> = p.dir.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
            let up = if parts.len() >= 2 { parts[parts.len() - 2] } else { p.dir.as_str() };
            format!("{} ({up})", p.name)
        } else {
            p.name.clone()
        };
    }
    list
}

impl Library {
    /// The notes in the board's order, each as the board draws it.
    pub fn rows(&self) -> Vec<NoteRow> {
        let st = self.st.lock();
        st.notes
            .iter()
            .map(|n| {
                let blocks = Self::blocks_of_in(&st, n);
                let md = note::markdown_of(&blocks);
                let id = id_of(n).to_owned();
                NoteRow {
                    name: n.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
                    title: note::name_of(n, &blocks),
                    created: note::created_of(n),
                    changed: note::at_of(n),
                    pinned: id == st.pinned,
                    in_window: st.out.contains(&id),
                    session: note::session_of(n),
                    project: note::project_of(n.get("project")).map(|p| (p["dir"].as_str().unwrap_or("").to_owned(), p["name"].as_str().unwrap_or("").to_owned())),
                    shared: n.get("shared").is_some(),
                    ai_hidden: ai_off(n),
                    chars: len16(&md),
                    version: hash_of(&md),
                    preview: crate::util::cut16(&crate::secrets::veil(&md), 160),
                    id,
                }
            })
            .collect()
    }

    /// What the board's tiles show, in its order: every note as it was last taken from its document (that is never older than a
    /// save), so a long note being written isn't read out for it.
    pub fn cards(&self) -> Vec<Card> {
        const LINES: usize = 40;
        let st = self.st.lock();
        st.notes
            .iter()
            .map(|n| {
                let id = id_of(n).to_owned();
                let blocks = Self::last_taken(&st, n);
                let some = blocks.iter().filter_map(|b| crate::document::spec_of(b, "")).filter(|b| crate::document::is_known(&b.kind));
                Card {
                    title: note::name_of(n, &blocks[..blocks.len().min(LINES)]),
                    name: n.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
                    changed: note::at_of(n),
                    pinned: id == st.pinned,
                    in_window: st.out.contains(&id),
                    project: note::project_of(n.get("project")).map(|p| (p["dir"].as_str().unwrap_or("").to_owned(), p["name"].as_str().unwrap_or("").to_owned())),
                    shared: n.get("shared").cloned(),
                    ai_hidden: ai_off(n),
                    lines: some.take(LINES).collect(),
                    id,
                }
            })
            .collect()
    }

    pub(super) fn last_taken<'a>(st: &'a State, n: &'a Note) -> &'a [Value] {
        match st.docs.get(id_of(n)).filter(|o| !o.doc.waiting()) {
            Some(o) => &o.bound,
            None => n.get("blocks").and_then(Value::as_array).map_or(&[], Vec::as_slice),
        }
    }

    /// The notes with `query` in their name or text.
    pub fn search(&self, query: &str) -> HashSet<String> {
        let q = query.trim().to_lowercase();
        let st = self.st.lock();
        let text = |b: &Value| b.get("text").and_then(Value::as_str).map(str::to_lowercase).unwrap_or_default();
        let has = |n: &Note| {
            let list = Self::last_taken(&st, n);
            note::name_of(n, list).to_lowercase().contains(&q) || list.iter().any(|b| text(b).contains(&q)) || (q.contains('\n') && list.iter().map(text).collect::<Vec<_>>().join("\n").contains(&q))
        };
        st.notes.iter().filter(|n| has(n)).map(|n| id_of(n).to_owned()).collect()
    }

    /// What a note's own strip shows of it besides its text: cheap, asked on every draw.
    pub fn brief(&self, id: &str) -> Option<Brief> {
        let st = self.st.lock();
        let n = st.notes.iter().find(|n| id_of(n) == id)?;
        Some(Brief {
            name: note::name_of(n, Self::last_taken(&st, n)),
            given: n.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
            changed: note::at_of(n),
            pinned: st.pinned == id,
            in_window: st.out.contains(id),
            project: note::project_of(n.get("project")).and_then(|p| p["name"].as_str().map(str::to_owned)),
            shared: n.get("shared").cloned(),
            ai_hidden: ai_off(n),
        })
    }

    /// The projects notes are in, the one used last first.
    pub fn projects(&self) -> Vec<ProjectRow> {
        let st = self.st.lock();
        let mut by: Vec<ProjectRow> = vec![];
        for n in &st.notes {
            let Some(p) = note::project_of(n.get("project")) else { continue };
            let (dir, name) = (p["dir"].as_str().unwrap_or("").to_owned(), p["name"].as_str().unwrap_or("").to_owned());
            let seen = note::at_of(n).max(note::created_of(n));
            match by.iter_mut().find(|r| r.dir == dir) {
                Some(r) => {
                    r.count += 1;
                    r.last = r.last.max(seen);
                }
                None => by.push(ProjectRow { dir, label: name.clone(), name, count: 1, last: seen }),
            }
        }
        by.sort_by(|a, b| b.last.partial_cmp(&a.last).unwrap_or(std::cmp::Ordering::Equal));
        labelled(by)
    }
}
