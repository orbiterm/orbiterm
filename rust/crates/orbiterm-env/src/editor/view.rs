//! What the env screen shows: the files to pick, the bands, the lines' state.
use super::*;

/// What stands for a value that isn't shown.
pub const DOTS: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Looking for files, or reading the one just chosen.
    Scanning,
    /// No env file in the folder.
    Empty,
    /// Several files: pick one.
    Picker,
    Editor,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    Saved,
    Reloaded,
    /// The file changed on disk while there were unsaved edits (a band asks: load it, or keep mine).
    ChangedOnDisk,
    Error(Msg),
}

/// A file in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerFile {
    pub file: Found,
    /// Chosen with the arrow keys.
    pub selected: bool,
    pub linked: bool,
    pub shared: bool,
    /// "Not syncing here", with "Sync here again".
    pub ignored: bool,
    /// "Not shared", with "Share too".
    pub can_share: bool,
    pub can_unshare: bool,
}

/// The files of one folder below the env view's own ("" for that folder itself).
#[derive(Clone, Debug, PartialEq)]
pub struct PickerGroup {
    pub folder: String,
    /// As the screen shows it (made up in streamer mode).
    pub shown: String,
    pub files: Vec<PickerFile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Warn,
    Danger,
}

/// What a band is about; its buttons follow from it.
#[derive(Clone, Debug, PartialEq)]
pub enum BandKind {
    /// "Add here" (`LinkModel::for_share`), "Not here" (`dismiss_offer`).
    Offer { share: Box<EnvShare>, root: String },
    /// `dismiss_ended`
    Ended,
    /// `dismiss_linked_note`
    Linked,
    /// "Stop syncing this file here" (`stop_syncing_here`).
    Missing { path: String },
    Error,
    HardLinked,
    /// "Load from disk" (`reload(true)`), "Keep mine" (`save(true)`).
    ChangedOnDisk,
    /// "Save" (`save(false)`).
    Held { people: Vec<EnvPerson> },
    FileLocked,
    LoneCr,
    /// A friend's name that makes programs run code: "Don't apply" (`skip_danger`), "Apply" (`resolve`, theirs).
    Danger { name: String },
    /// A friend's value this file can't hold: "Don't apply" (`skip_danger`).
    Unwritable { name: String },
    /// "Theirs", "Mine" (`resolve`).
    Conflict { name: String, tail: Option<String>, deleted: bool },
    OnlyMe { names: Vec<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub kind: BandKind,
    pub tone: Tone,
    pub text: Msg,
}

/// The Share button of the strip: before a share, and with its people.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShareButton {
    pub linked: bool,
    /// Everybody in it but me, by name; and the pictures on the button, me too.
    pub people: Vec<EnvPerson>,
    pub faces: Vec<EnvPerson>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncWord {
    Offline,
    Syncing,
    Synced,
}

impl SyncWord {
    pub fn key(self) -> &'static str {
        match self {
            SyncWord::Offline => "env.editor.sync.offline",
            SyncWord::Syncing => "env.share.syncing",
            SyncWord::Synced => "env.share.synced",
        }
    }
}

/// What the screen draws and which buttons work.
#[derive(Clone, Debug)]
pub struct EditorState {
    pub phase: Phase,
    /// The folder as the screen shows it, and the open file's path below it.
    pub folder: String,
    pub open: Option<Found>,
    pub open_shown: String,
    /// "Files": the folder has several.
    pub has_list: bool,
    pub groups: Vec<PickerGroup>,
    pub query: String,
    pub file_count: usize,
    pub truncated: bool,
    /// Goes up when the text is another one than the screen typed (a file opened, loaded again): the field then takes `text()`.
    pub text_rev: u64,
    pub masked: bool,
    pub editable: bool,
    /// Another name for the same file exists: it is only read and copied here.
    pub hard_linked: bool,
    pub dirty: bool,
    pub saving: bool,
    pub can_save: bool,
    pub notice: Option<Notice>,
    /// The line of the last error: the text field shows it.
    pub reveal_line: Option<usize>,
    pub bands: Vec<Band>,
    pub deleted: Vec<EnvDeleted>,
    pub show_deleted: bool,
    /// What a friend's change did a moment ago; the button undoes it (`undo_applied`).
    pub applied: Option<Msg>,
    pub sync: Option<SyncWord>,
    pub share: ShareButton,
    /// The installed Orbiterm syncs this folder: here it is a plain folder, and the Share button says so.
    pub other_app: bool,
}

/// The text for the field. It is a secret: no Debug.
pub struct Text {
    pub rev: u64,
    /// The `rev` this document began at: another one is another file, or the streamer mode's masked text. The field then starts
    /// afresh, so an undo never brings one's text into the other. The same one (loaded again) is one step to undo.
    pub doc: u64,
    /// What is typed, or its masked form while the streamer mode hides values.
    pub text: String,
}

/// The words for a failure (`env.err.*`).
pub fn words(f: Failure) -> Msg {
    Msg::new(&format!("env.err.{}", f.key()))
}

/// The text with every value hidden, as the streamer mode draws it: only names, `=`, `export` and blank lines show; a value, a
/// comment and any other line are dots. Never the file.
pub fn masked_display(text: &str) -> String {
    let lines: Vec<String> = files::parse(text)
        .iter()
        .map(|l| match l.kind {
            LineKind::Blank => l.raw.clone(),
            LineKind::Pair => format!("{}{}{}{}{DOTS}", if l.enabled { "" } else { "# " }, if l.export { "export " } else { "" }, l.key, l.sep),
            LineKind::Comment | LineKind::Other => DOTS.to_owned(),
        })
        .collect();
    lines.join("\n") + if text.ends_with('\n') { "\n" } else { "" }
}

impl EditorModel {
    pub fn state(&self) -> EditorState {
        let masked = streamer::is_on();
        let link = self.sync.link_for(&self.folder);
        let s = self.st.lock();
        let mut out = EditorState {
            phase: s.phase,
            folder: streamer::folder_text(&self.folder),
            open: s.open.clone(),
            open_shown: s.open.as_ref().map(|o| streamer::alias_path(&o.rel)).unwrap_or_default(),
            has_list: s.has_list,
            groups: Vec::new(),
            query: s.query.clone(),
            file_count: s.files.len(),
            truncated: s.truncated,
            text_rev: s.text_rev,
            masked,
            editable: s.phase == Phase::Editor && !masked && !s.lone_cr && s.open.as_ref().is_some_and(|o| !o.hard_linked),
            hard_linked: s.open.as_ref().is_some_and(|o| o.hard_linked),
            dirty: s.dirty,
            saving: s.saving,
            can_save: s.dirty && !s.saving && s.phase == Phase::Editor && s.open.as_ref().is_some_and(|o| !o.hard_linked),
            notice: s.notice.clone(),
            reveal_line: s.reveal_line,
            bands: Vec::new(),
            deleted: Vec::new(),
            show_deleted: s.show_deleted,
            applied: None,
            sync: None,
            share: ShareButton::default(),
            other_app: self.sync.other_app(&self.folder),
        };
        let listed = if s.phase == Phase::Picker { Self::listed(&s) } else { Vec::new() };
        let (selection, keys, lone_cr) = (s.selection, s.keys.clone(), s.lone_cr);
        drop(s);

        out.groups = self.groups(listed, selection);
        if let Some(l) = &link {
            out.share = ShareButton {
                linked: true,
                people: self.sync.shared_with(&l.share),
                faces: std::iter::once(l.share.owner.clone()).chain(l.share.members.iter().filter(|m| m.owner != Some(true)).map(|m| m.person())).collect(),
            };
            out.sync = Some(if !self.sync.online() {
                SyncWord::Offline
            } else if self.sync.syncing() {
                SyncWord::Syncing
            } else {
                SyncWord::Synced
            });
        }
        let view = out.open.as_ref().map(|o| self.sync.file_view(&self.folder, &o.rel, o.kind, &keys)).unwrap_or_default();
        out.bands = self.bands(&out, &view, link.as_ref().map(|l| l.share.id.as_str()), &keys, lone_cr);
        out.deleted = view.deleted;
        out.applied = view.applied;
        out
    }

    pub(super) fn groups(&self, listed: Vec<Found>, selection: usize) -> Vec<PickerGroup> {
        let mut groups: Vec<PickerGroup> = Vec::new();
        for (i, f) in listed.into_iter().enumerate() {
            let v = self.sync.file_view(&self.folder, &f.rel, f.kind, &[]);
            let file = PickerFile { selected: i == selection, linked: v.linked, shared: v.shared, ignored: v.ignored, can_share: v.can_share, can_unshare: v.shared && v.can_unshare, file: f };
            match groups.last_mut().filter(|g| g.folder == file.file.folder) {
                Some(g) => g.files.push(file),
                None => groups.push(PickerGroup { shown: streamer::alias_dir(&file.file.folder), folder: file.file.folder.clone(), files: vec![file] }),
            }
        }
        groups
    }

    pub(super) fn bands(&self, st: &EditorState, view: &FileView, share: Option<&str>, keys: &[String], lone_cr: bool) -> Vec<Band> {
        let mut out = Vec::new();
        let mut add = |kind, tone, text| out.push(Band { kind, tone, text });
        let sync = &self.sync;
        let last = |p: &str| p.rsplit('/').next().unwrap_or(p).to_owned();
        if let Some(s) = sync.offer_for(&self.folder)
            && let Some(root) = sync.share_root(&self.folder) {
                let text = Msg::with("env.share.offer", &[("name", s.owner.name.clone())]);
                add(BandKind::Offer { share: Box::new(s), root }, Tone::Warn, text);
            }
        if let Some(m) = sync.ended() {
            add(BandKind::Ended, Tone::Warn, m);
        }
        if let Some((root, name)) = sync.linked_note()
            && sync.share_root(&self.folder).as_deref() == Some(root.as_str()) {
                let folder = if st.masked { streamer::project(&root) } else { name };
                add(BandKind::Linked, Tone::Warn, Msg::with("env.share.linked", &[("folder", folder)]));
            }
        for path in sync.missing_files(&self.folder) {
            let text = Msg::with("env.share.err.fileMissing", &[("file", last(&path))]);
            add(BandKind::Missing { path }, Tone::Warn, text);
        }
        if let Some(m) = share.and_then(|id| sync.error_text(id)) {
            add(BandKind::Error, Tone::Danger, m);
        }
        let Some(open) = st.open.as_ref().filter(|_| st.phase == Phase::Editor) else { return out };
        if st.hard_linked {
            add(BandKind::HardLinked, Tone::Warn, Msg::new("env.locked.banner"));
        }
        if st.notice == Some(Notice::ChangedOnDisk) {
            add(BandKind::ChangedOnDisk, Tone::Warn, Msg::new("env.changed.banner"));
        }
        if view.held > 0 {
            add(BandKind::Held { people: st.share.people.clone() }, Tone::Info, Msg::with("env.share.held", &[("count", view.held.to_string())]));
        }
        if view.locked {
            add(BandKind::FileLocked, Tone::Info, Msg::with("env.share.err.fileLocked", &[("file", last(&open.rel))]));
        }
        let danger = |name: &str, by: &str| Msg::with("env.share.danger", &[("name", by.to_owned()), ("key", name.to_owned())]);
        let unwritable = |name: &str, by: &str| Msg::with("env.share.unwritable", &[("by", by.to_owned()), ("key", name.to_owned())]);
        for (name, by, bad) in sync.held_names(&self.folder, &open.rel, keys) {
            if bad {
                add(BandKind::Unwritable { name: name.clone() }, Tone::Danger, unwritable(&name, &by));
            } else {
                add(BandKind::Danger { name: name.clone() }, Tone::Danger, danger(&name, &by));
            }
        }
        if lone_cr {
            add(BandKind::LoneCr, Tone::Info, Msg::new("env.text.loneCR"));
        }
        let mut mine = Vec::new();
        for name in keys {
            let Some(i) = view.rows.get(name) else { continue };
            if i.conflict && i.unwritable {
                add(BandKind::Unwritable { name: name.clone() }, Tone::Danger, unwritable(name, &i.by));
            } else if i.conflict && i.danger {
                add(BandKind::Danger { name: name.clone() }, Tone::Danger, danger(name, &i.by));
            } else if i.conflict {
                let key = if i.conflict_deleted { "env.share.conflict.deleted" } else { "env.share.conflict" };
                add(BandKind::Conflict { name: name.clone(), tail: i.tail.clone(), deleted: i.conflict_deleted }, Tone::Warn, Msg::with(key, &[("name", i.by.clone())]));
            } else if i.local {
                mine.push(name.clone());
            }
        }
        if !mine.is_empty() {
            let text = Msg::with(&kit::os_key("env.text.onlyMe"), &[("names", mine.join(", "))]);
            add(BandKind::OnlyMe { names: mine }, Tone::Info, text);
        }
        out
    }
}
