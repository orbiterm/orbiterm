//! A message's words: fenced code, `inline code`, quoted lines, the language of some code and its colours (messages.js
//! renderBody, guessLang, looksLikeCode; highlight.js's part is `highlight` by the `rules`).

mod highlight;
mod langs;
mod parse;
mod rules;

pub use highlight::{Tok, highlight};
pub use langs::{LANGS, lang_name, known_lang, looks_like_code, guess_lang, guess_ready, guess_store, is_warm, prepare};
pub use parse::{Piece, Block, Body, parse, quote_line, only_emoji};
use orbiterm_base::t;
use regex::Regex;
use std::sync::LazyLock;
