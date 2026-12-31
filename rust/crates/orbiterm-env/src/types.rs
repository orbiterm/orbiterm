//! What the API sends and what this computer remembers (mac `EnvSync.swift`, the top). A variable's value is in
//! `EnvRemote` and in memory only; the state that is saved to disk never has one (only a salted hash).

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// A field that decodes to `None` when it is null or of another type, instead of failing the whole share.
fn lenient<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(v).ok())
}

fn lenient_name<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(lenient::<_, String>(d)?.unwrap_or_else(|| "?".into()))
}

/// A person: a share's owner whose account was deleted comes with a null name, tag and picture: that must never fail a whole
/// share.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnvPerson {
    pub id: String,
    #[serde(default = "question", deserialize_with = "lenient_name")]
    pub name: String,
    #[serde(default, deserialize_with = "lenient")]
    pub tag: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub avatar: Option<String>,
}

fn question() -> String {
    "?".into()
}

/// A file of a share and who added it (None: the account is gone).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnvFile {
    pub path: String,
    #[serde(default, rename = "addedBy", deserialize_with = "lenient")]
    pub added_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnvMember {
    pub id: String,
    #[serde(default = "question", deserialize_with = "lenient_name")]
    pub name: String,
    #[serde(default, deserialize_with = "lenient")]
    pub tag: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub owner: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub invited: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub avatar: Option<String>,
    /// Optional: an API without admins leaves it out (then nobody but the owner manages).
    #[serde(default, deserialize_with = "lenient")]
    pub admin: Option<bool>,
}

impl EnvMember {
    /// The member as a person, for the avatars, faces and rows.
    pub fn person(&self) -> EnvPerson {
        EnvPerson { id: self.id.clone(), name: self.name.clone(), tag: self.tag, avatar: self.avatar.clone() }
    }
}

/// One line of a share's history (GET v1/env/shares/:id/log). Values arrive decrypted and live in memory only.
#[derive(Clone, PartialEq, Deserialize)]
pub struct EnvLogEntry {
    #[serde(deserialize_with = "string_or_number")]
    pub id: String,
    pub at: String,
    pub kind: String,
    #[serde(default, deserialize_with = "lenient")]
    pub actor: Option<EnvPerson>,
    #[serde(default, deserialize_with = "lenient")]
    pub target: Option<EnvPerson>,
    #[serde(default, deserialize_with = "lenient")]
    pub path: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub old: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub new: Option<String>,
    #[serde(default, rename = "oldEnabled", deserialize_with = "lenient")]
    pub old_enabled: Option<bool>,
    #[serde(default, rename = "newEnabled", deserialize_with = "lenient")]
    pub new_enabled: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub count: Option<i64>,
}

fn string_or_number<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => Ok(s),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        _ => Err(serde::de::Error::custom("an id")),
    }
}

/// The API's ShareView: counts and names of files only, never a value or a variable's name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnvShare {
    pub id: String,
    pub title: String,
    #[serde(default, deserialize_with = "lenient")]
    pub remotes: Option<Vec<String>>,
    pub owner: EnvPerson,
    pub members: Vec<EnvMember>,
    pub files: Vec<EnvFile>,
    pub vars: i64,
    pub seq: i64,
    #[serde(default, rename = "updatedAt", deserialize_with = "lenient")]
    pub updated_at: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub pending: Option<bool>,
    /// Who sent the invite (pending shares only; optional: older APIs leave it out).
    #[serde(default, rename = "invitedBy", deserialize_with = "lenient")]
    pub invited_by: Option<EnvPerson>,
}

impl EnvShare {
    pub fn paths(&self) -> Vec<String> {
        self.files.iter().map(|f| f.path.clone()).collect()
    }
    pub fn has_path(&self, p: &str) -> bool {
        self.files.iter().any(|f| f.path == p)
    }
    pub fn is_pending(&self) -> bool {
        self.pending == Some(true)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    pub v: i64,
}

/// One variable's state on this computer, never its value. `h`: salted hash of the value last synced.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnvVarState {
    pub v: i64,
    pub h: String,
    pub e: bool,
    pub local: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<Conflict>,
    /// The server's value can't be written into this file as it is (quotes and line breaks it has no style for): a band,
    /// never a rewrite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bad: Option<bool>,
}

impl EnvVarState {
    pub fn new(v: i64, h: String, e: bool, local: bool) -> Self {
        EnvVarState { v, h, e, local, conflict: None, bad: None }
    }
    /// Nothing known yet: version 0, nothing synced.
    pub fn blank() -> Self {
        EnvVarState::new(0, String::new(), true, false)
    }
}

pub type FileStates = BTreeMap<String, BTreeMap<String, EnvVarState>>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnvLink {
    pub root: String,
    pub files: FileStates,
    /// Files of the share this folder had and lost (deleted here): paused, never recreated or emptied for the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<Vec<String>>,
    /// Files of the share this folder was told to stop syncing: never created, read or pushed here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignored: Option<Vec<String>>,
    /// The inode each linked file had when it was last synced: another one means the file was replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inodes: Option<BTreeMap<String, String>>,
}

impl EnvLink {
    pub fn new(root: &str, files: FileStates) -> Self {
        EnvLink { root: root.to_owned(), files, missing: None, ignored: None, inodes: None }
    }

    /// The folder was told to stop syncing this file.
    pub fn ignores(&self, path: &str) -> bool {
        self.ignored.iter().flatten().any(|p| p == path)
    }

    /// Whether the folder syncs this file, from now on.
    pub fn set_ignored(&mut self, path: &str, on: bool) {
        let mut list = self.ignored.take().unwrap_or_default();
        list.retain(|p| p != path);
        if on {
            list.push(path.to_owned());
        }
        self.ignored = (!list.is_empty()).then_some(list);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EnvShareState {
    #[serde(default)]
    pub cursor: i64,
    #[serde(default)]
    pub seen: i64,
    #[serde(default, rename = "notHere")]
    pub not_here: Vec<String>,
    #[serde(default)]
    pub links: Vec<EnvLink>,
    /// Accepted on this computer and not tied to a folder yet ("Later", or the window still open): never linked without asking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub later: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnvStore {
    pub v: i64,
    pub shares: BTreeMap<String, EnvShareState>,
}

impl Default for EnvStore {
    fn default() -> Self {
        EnvStore { v: 1, shares: BTreeMap::new() }
    }
}

/// A variable on the server, as a pull or a conflict answer tells it. In memory only.
#[derive(Clone)]
pub struct EnvRemote {
    pub value: Option<String>,
    pub enabled: bool,
    pub version: i64,
    pub seq: i64,
    pub deleted: bool,
    pub by: Option<String>,
    pub at: Option<String>,
    pub undo: bool,
}

/// What a link window or a first link decides about names that differ, and the dangerous ones. Keys are `path\u{1}name`.
#[derive(Clone, Debug)]
pub struct EnvInitial {
    pub auto: bool,
    /// A first link of a root (the files may be created, names only here stay here); false for one name's "Theirs".
    pub link: bool,
    pub mine: std::collections::HashSet<String>,
    pub danger: std::collections::HashSet<String>,
    /// The names the window showed as different or dangerous. One that turns out so only now (the file or the share changed
    /// after the preview) was never asked about: it becomes a conflict, nothing is written over it.
    pub seen: std::collections::HashSet<String>,
}

impl Default for EnvInitial {
    fn default() -> Self {
        EnvInitial { auto: true, link: true, mine: Default::default(), danger: Default::default(), seen: Default::default() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppliedKind {
    Added,
    Changed,
    Removed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppliedItem {
    pub name: String,
    pub kind: AppliedKind,
    pub version: i64,
}

/// What the last remote changes did to a file, for the editor's status line and its Undo.
#[derive(Clone, Debug, PartialEq)]
pub struct EnvApplied {
    pub root: String,
    pub path: String,
    pub who: String,
    pub items: Vec<AppliedItem>,
}

/// What the editor draws on a row of a shared file.
#[derive(Clone, Debug, PartialEq)]
pub struct EnvRowInfo {
    pub version: i64,
    pub local: bool,
    pub conflict: bool,
    pub conflict_deleted: bool,
    pub danger: bool,
    pub by: String,
    pub undo: bool,
    pub unwritable: bool,
    /// The last 4 characters of the value the friend set, for a conflict's "Theirs".
    pub tail: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnvDeleted {
    pub name: String,
    pub by: String,
    /// Seconds since 1970.
    pub at: Option<f64>,
    pub version: i64,
}

/// A folder this account works in, as a share root, with the remote keys its repo has.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub root: String,
    pub keys: std::collections::HashSet<String>,
    pub name: String,
}

/// The files of a share on this computer, with the names kept only here and the others the share knows.
#[derive(Clone, Debug, PartialEq)]
pub struct OnlyMeFile {
    pub path: String,
    pub mine: Vec<String>,
    pub others: Vec<String>,
}

/// A variable of the server's copy, by path then name (what an accepted invite previews).
pub type Snapshot = BTreeMap<String, BTreeMap<String, EnvRemote>>;

/// A value is a secret: Debug never shows it.
impl std::fmt::Debug for EnvRemote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvRemote").field("value", &self.value.as_ref().map(|_| "<hidden>")).field("version", &self.version).field("deleted", &self.deleted).finish()
    }
}

impl std::fmt::Debug for EnvLogEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvLogEntry").field("id", &self.id).field("kind", &self.kind).field("name", &self.name).field("old", &self.old.as_ref().map(|_| "<hidden>")).field("new", &self.new.as_ref().map(|_| "<hidden>")).finish()
    }
}
