//! What the file editor shows: its tabs, the menu, the banner, where a link leads.
use super::*;

/// One tab as the tab strip shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: u64,
    pub name: String,
    pub tip: String,
    /// The folder's name, when another tab has the same name.
    pub twin: String,
    pub dirty: bool,
    pub gone: bool,
    pub untitled: bool,
}

/// A button over the editor.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub act: Act,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// The Markdown preview, or back (`toggle_mode`).
    Mode,
    /// Where a new file goes (`save_key`).
    SaveAs,
    /// In its app, once saved (`save`).
    External,
    /// In the file manager.
    Reveal,
}

/// The line over the text when something needs the user.
#[derive(Debug, Clone, PartialEq)]
pub enum Banner {
    /// `editor.useDisk` and `editor.keepMine`.
    Conflict(String),
    /// `common.retry`.
    Failed(String),
}

/// Where a link in a Markdown preview goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Href {
    Anchor(String),
    Web(String),
    File { path: String, line: Option<u32> },
    Nothing,
}

impl Editor {
    pub fn list(&self) -> Vec<Row> {
        let row = |tab: &Tab| {
            let twin = self.tabs.iter().filter(|x| x.name == tab.name).count() > 1;
            Row {
                id: tab.id,
                name: tab.name.clone(),
                tip: tab.path.as_ref().map_or(tab.name.clone(), |p| format!("{}{}", tildify(p), if tab.gone { " \u{2022} Deleted" } else { "" })),
                twin: tab.path.as_ref().filter(|_| twin).map(|p| fsx::leaf(&fsx::parent(p))).unwrap_or_default(),
                dirty: tab.dirty(),
                gone: tab.gone,
                untitled: tab.untitled(),
            }
        };
        self.tabs.iter().map(row).collect()
    }

    pub fn actions(&self, id: u64) -> Vec<Action> {
        let Some(tab) = self.tab(id) else { return vec![] };
        let (save, preview) = if WIN { ("Ctrl+S", "Ctrl+Shift+V") } else { ("\u{2318}S", "\u{21E7}\u{2318}V") };
        let mut out = vec![];
        if tab.markdown {
            let key = if tab.mode == Mode::Preview { "editor.edit.title" } else { "editor.preview.title" };
            out.push(Action { act: Act::Mode, title: tp(key, &[("key", preview)]) });
        }
        if tab.untitled() {
            out.push(Action { act: Act::SaveAs, title: tp("editor.saveAs.title", &[("key", save)]) });
        } else {
            let app = tab.app.clone().unwrap_or_else(|| t("editor.itsApp"));
            out.push(Action { act: Act::External, title: tp("editor.openIn", &[("app", &app)]) });
            out.push(Action { act: Act::Reveal, title: t(if WIN { "editor.reveal.win" } else { "editor.reveal.mac" }) });
        }
        out
    }

    pub fn banner(&self, id: u64) -> Option<Banner> {
        let tab = self.tab(id)?;
        if tab.conflict {
            return Some(Banner::Conflict(tp("editor.conflict", &[("name", &tab.name)])));
        }
        tab.error.as_ref().map(|e| Banner::Failed(tp("editor.saveFailed", &[("name", &tab.name), ("error", &e.message())])))
    }

    /// The path over the text: inside the folder it was opened from, else from "~".
    pub fn crumbs(&self, id: u64) -> Vec<String> {
        let Some(tab) = self.tab(id) else { return vec![] };
        let Some(path) = &tab.path else { return vec![tab.name.clone()] };
        let inside = !tab.cwd.is_empty() && fsx::within(path, &tab.cwd) && fsx::key(path) != fsx::key(&tab.cwd);
        let cwd = fsx::standard(&tab.cwd);
        let shown = if inside { fsx::standard(path).get(cwd.len()..).unwrap_or(path).to_string() } else { tildify(path) };
        shown.split(|c| c == '/' || (WIN && c == '\\')).filter(|p| !p.is_empty()).map(String::from).collect()
    }

    /// "UTF-8" and "LF", as the status bar has them.
    pub fn encoding(&self, id: u64) -> Option<(&'static str, &'static str)> {
        let tab = self.tab(id)?;
        Some((if tab.bom { "UTF-8 with BOM" } else { "UTF-8" }, if tab.crlf { "CRLF" } else { "LF" }))
    }

    /// Where a link in the preview of `id` goes: a file is then asked for with `ask`.
    pub fn href(&self, id: u64, href: &str) -> Href {
        if let Some(a) = href.strip_prefix('#') {
            return Href::Anchor(percent_decode(a));
        }
        let scheme = href.split_once(':').map(|(s, _)| s.to_lowercase()).filter(|s| s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)));
        match scheme.as_deref() {
            Some("http" | "https" | "mailto") => return Href::Web(href.into()),
            Some("file") | None => {}
            // "C:\x" is a file, not a scheme.
            Some(s) if WIN && s.len() == 1 => {}
            Some(_) => return Href::Nothing,
        }
        let Some(dir) = self.tab(id).and_then(|t| t.path.as_ref()).map(|p| fsx::parent(p)) else { return Href::Nothing };
        let rest = if scheme.as_deref() == Some("file") { href.get(5..).map(|r| r.strip_prefix("//").unwrap_or(r)).unwrap_or("") } else { href };
        let (rel, frag) = rest.split_once('#').unwrap_or((rest, ""));
        let rel = percent_decode(rel);
        if rel.is_empty() || files::is_unc(&rel) {
            return Href::Nothing;
        }
        let rel = if WIN && matches!(rel.as_bytes(), [b'/', d, b':', ..] if d.is_ascii_alphabetic()) { rel[1..].to_string() } else { rel };
        let path = if std::path::Path::new(&rel).is_absolute() { rel } else { format!("{dir}/{rel}") };
        let line = frag.strip_prefix('L').map(|l| l.chars().take_while(|c| c.is_ascii_digit()).collect::<String>()).and_then(|l| l.parse().ok());
        Href::File { path: files::tidy(&path), line }
    }
}
