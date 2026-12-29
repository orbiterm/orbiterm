//! The env panel's file side (mac `EnvFiles.swift`, windows `envfiles.js`): finds the env-style files under a folder, reads
//! and writes them, and parses them into lines. Nothing here logs, sends or stores what a file holds, and no error text
//! carries it. Every read and write checks the path again (`check`): inside the folder, no `..`, no link out, a regular
//! file, an env name, at most 1 MB.

mod disk;
mod find;
mod lines;
mod names;

pub use disk::{Bom, Content, Written, can_share, create, modified, read, signature, watch_paths, write};
pub use find::{Found, Info, Listing, SKIPPED, check, discover, order};
pub use lines::{Line, LineKind, canonical, parse, serialize, set_value, text_of, valid_key};
pub use names::{kind_of, real};
pub(crate) use names::{below, fold};
use disk::*;
use find::*;
use names::*;

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The largest file read or written.
pub const MAX_SIZE: usize = 1 << 20;
pub const MAX_FILES: usize = 100;
pub const MAX_DEPTH: usize = 4;
/// A quoted value may run over as many lines as it needs, up to this many characters; past that the line stands alone.
pub const MAX_VALUE_CHARS: usize = 64 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Env,
    Template,
    Envrc,
}

/// Why a file could not be read or written. Never carries a path or a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    NotAllowed,
    NotText,
    Conflict,
    TooBig,
    ReadOnly,
    HardLinked,
    Failed,
    /// Windows: another program holds the file open without sharing.
    Busy,
    /// Windows: the account's permissions don't let it change the file.
    Denied,
}

impl Failure {
    /// The i18n key (env.json) of the words for it.
    pub fn key(self) -> &'static str {
        match self {
            Failure::NotAllowed => "notAllowed",
            Failure::NotText => "notText",
            Failure::Conflict => "conflict",
            Failure::TooBig => "tooBig",
            Failure::ReadOnly => "readOnly",
            Failure::HardLinked => "hardLinked",
            Failure::Failed => "failed",
            Failure::Busy => "busy",
            Failure::Denied => "denied",
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl std::error::Error for Failure {}
