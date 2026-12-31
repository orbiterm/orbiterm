//! What an AI is doing, the same for every AI: by its own word when it gives one, else as the engine reads it from its records.

use crate::mcp::Brief;
use orbiterm_base::report::{Said, Word};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Working,
    Blocked,
    Failed,
}

#[derive(Clone, Debug)]
pub struct Work {
    pub state: State,
    /// How many turns it has ended by its own count; None when it doesn't say.
    pub ends: Option<u32>,
    /// Idle this many seconds after work, without a word that its turn is over, it is taken to be over.
    pub settle: f64,
    /// The engine only guesses, from the CPU.
    pub guessed: bool,
    /// What it needs the user for.
    pub note: Option<String>,
}

impl Work {
    pub fn new(b: &Brief, said: Option<Said>) -> Self {
        if let Some(said) = said {
            let state = match said.word {
                Word::Idle | Word::Done => State::Idle,
                Word::Working => State::Working,
                Word::Blocked => State::Blocked,
                Word::Error => State::Failed,
            };
            return Self { state, ends: Some(said.ends), settle: 3.0, guessed: false, note: said.note };
        }
        let state = match b.status.as_str() {
            "waiting" => State::Blocked,
            "busy" => State::Working,
            _ => State::Idle,
        };
        let note = Some(b.action_label.clone()).filter(|a| !a.is_empty()).or_else(|| b.waiting_for.clone());
        Self { state, ends: None, settle: if b.guessed { 20.0 } else { 0.0 }, guessed: b.guessed, note }
    }

    /// As the tools say it.
    pub fn word(&self) -> &'static str {
        match self.state {
            State::Idle => "idle",
            State::Working => "working",
            State::Blocked => "needs_you",
            State::Failed => "error",
        }
    }
}
