//! A message's words: fenced code, `inline code`, quoted lines, the language of some code and its colours (messages.js
//! renderBody, guessLang, looksLikeCode; highlight.js's job is `highlight`).

mod css_names;
mod highlight;
mod langs;
mod markup;
mod parse;
mod rules;
mod words;

pub use highlight::{Tok, highlight};
pub use langs::{LANGS, lang_name, known_lang, looks_like_code, guess_lang};
pub use parse::{Piece, Block, Body, parse, quote_line, only_emoji};
use highlight::*;
use markup::*;
use orbiterm_base::t;
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

// ----- colours -----
