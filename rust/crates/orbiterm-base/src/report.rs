//! What the program in a terminal says it is doing, in its own words (OSC 7501, read by the terminal). Claude Code, Codex and
//! Antigravity all speak it, so this one reader serves every AI, and one that learns it later is covered without a change here.

/// The words: idle (ready, or stopped by the user), working, done (its turn is over), blocked (it needs the user: an
/// approval, a question, a folder to trust), error (its turn ended on one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
}

#[derive(Clone, Debug)]
struct Record {
    /// Empty: the program itself; else a part of it (a subagent, a dialog at its start), "a/b" being one of "a"'s.
    id: String,
    word: Word,
    note: Option<String>,
    /// When it was said (ms since 1970).
    at: f64,
}

/// A program doesn't hold more records than this: the oldest one goes.
const MOST: usize = 256;

/// Everything a terminal's programs have said, as it stands.
#[derive(Clone, Debug, Default)]
pub struct Report {
    records: Vec<Record>,
    own: Option<Word>,
    ends: u32,
}

/// What the program in front says.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub word: Word,
    /// How many turns were ended in this terminal since it opened.
    pub ends: u32,
    /// What it needs the user for, when it said so.
    pub note: Option<String>,
    /// Parts of it (subagents) are still at work.
    pub parts: bool,
}

impl Report {
    /// One report: it takes its record's place completely. No word: the record goes, with all beneath it.
    pub fn hear(&mut self, id: &str, word: Option<Word>, note: Option<String>) {
        match word {
            None => self.records.retain(|r| !(id.is_empty() || r.id == id || r.id.strip_prefix(id).is_some_and(|rest| rest.starts_with('/')))),
            Some(word) => {
                self.records.retain(|r| r.id != id);
                if self.records.len() >= MOST {
                    self.records.remove(0);
                }
                self.records.push(Record { id: id.to_owned(), word, note, at: crate::now_ms() });
            }
        }
        let own = self.records.iter().find(|r| r.id.is_empty()).map(|r| r.word);
        // Its turn is over: it says so, or it stands idle right after working (stopped by the user).
        let over = matches!(own, Some(Word::Done | Word::Error)) || (own == Some(Word::Idle) && self.own == Some(Word::Working));
        if own != self.own && over {
            self.ends += 1;
        }
        self.own = own;
    }

    /// What the program that started at `since` (ms since 1970) says: not the words of one before it in the same terminal.
    pub fn said(&self, since: f64) -> Option<Said> {
        let mine = || self.records.iter().filter(|r| r.at >= since);
        let blocked = mine().rfind(|r| r.word == Word::Blocked);
        let word = blocked.or_else(|| mine().find(|r| r.id.is_empty()))?.word;
        Some(Said { word, ends: self.ends, note: blocked.and_then(|r| r.note.clone()), parts: mine().any(|r| !r.id.is_empty() && r.word == Word::Working) })
    }
}
