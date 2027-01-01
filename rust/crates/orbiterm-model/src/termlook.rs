//! How the terminals look and type: the font family (picked in Settings, else the user's iTerm2 one, else the system's) and, from
//! the user's iTerm2 profile, its font, size, cursor and what Option sends. The font rules are the same on both platforms; where a
//! family is installed is the caller's to say (the window system lists the fonts).

use orbiterm_base::prefs;

const KEY: &str = "terminalFontFamily";
/// The Mac's system monospace, which no font list names.
pub const SYSTEM_MAC: &str = "SF Mono";
/// Windows' own terminal font.
pub const USUAL_WINDOWS: &str = "Cascadia Mono";
/// What Windows' terminal pages draw while nothing is picked: the first installed family wins.
pub const STACK_WINDOWS: [&str; 3] = ["MesloLGS NF", "CaskaydiaCove Nerd Font", USUAL_WINDOWS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorStyle {
    pub shape: CursorShape,
    pub blink: bool,
}

/// The user's default iTerm2 profile: its font and size, the cursor's shape and what Option sends, so typing here feels as it does
/// there.
#[derive(Clone, Debug, PartialEq)]
pub struct ITermLook {
    /// The PostScript name ("MesloLGS-NF-Regular").
    pub font_name: Option<String>,
    pub font_size: Option<f64>,
    /// iTerm2's "Option key sends": Normal types characters, Meta / Esc+ make it Meta.
    pub option_as_meta: bool,
    pub cursor: CursorStyle,
}

impl ITermLook {
    /// Read once at launch. None without iTerm2 (and on Windows).
    pub fn current() -> Option<ITermLook> {
        static LOOK: std::sync::LazyLock<Option<ITermLook>> = std::sync::LazyLock::new(read);
        LOOK.clone()
    }

    /// From iTerm2's preferences as JSON (`New Bookmarks`, `Default Bookmark Guid`).
    pub fn from_prefs(prefs: &serde_json::Map<String, serde_json::Value>) -> Option<ITermLook> {
        let profiles = prefs.get("New Bookmarks")?.as_array().filter(|a| !a.is_empty())?;
        let guid = prefs.get("Default Bookmark Guid").and_then(|v| v.as_str());
        let p = profiles.iter().find(|p| guid.is_some() && p.get("Guid").and_then(|g| g.as_str()) == guid).unwrap_or(&profiles[0]);
        let number = |k: &str| p.get(k).and_then(|v| v.as_f64().or_else(|| v.as_bool().map(|b| f64::from(u8::from(b)))));
        // "MesloLGS-NF-Regular 13": the PostScript name, then the size.
        let parts: Option<Vec<&str>> = p.get("Normal Font").and_then(|v| v.as_str()).map(|s| s.split(' ').filter(|x| !x.is_empty()).collect());
        let blink = p.get("Blinking Cursor").is_some_and(|v| v.as_bool() == Some(true) || v.as_i64().is_some_and(|n| n != 0));
        // "Cursor Type": 0 underline, 1 vertical bar, 2 box (iTerm2's default).
        let shape = match number("Cursor Type").map_or(2, |n| n as i64) {
            0 => CursorShape::Underline,
            1 => CursorShape::Bar,
            _ => CursorShape::Block,
        };
        Some(ITermLook {
            font_name: parts.as_ref().filter(|x| !x.is_empty()).map(|x| x[..x.len() - 1].join(" ")),
            font_size: parts.as_ref().and_then(|x| x.last()).and_then(|s| s.parse().ok()),
            option_as_meta: number("Option Key Sends").map_or(0, |n| n as i64) != 0,
            cursor: CursorStyle { shape, blink },
        })
    }
}

#[cfg(target_os = "macos")]
fn read() -> Option<ITermLook> {
    // `defaults export` also sees what iTerm2 holds in the preferences cache and has not written yet.
    match crate::plist::domain("com.googlecode.iterm2") {
        Ok(p) => ITermLook::from_prefs(&p),
        Err(e) => {
            tracing::debug!("no iTerm2 settings: {e}");
            None
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn read() -> Option<ITermLook> {
    None
}

/// The size of the terminals' text, in points: the same in all of them.
pub struct TerminalSize;

impl TerminalSize {
    const KEY: &str = "terminalFontSize";
    pub const RANGE: std::ops::RangeInclusive<f64> = 9.0..=24.0;

    /// Until one is picked: iTerm2's, else the one each system's terminals have always had.
    pub fn usual() -> f64 {
        ITermLook::current().and_then(|l| l.font_size).unwrap_or(if cfg!(windows) { 14.0 } else { 13.0 })
    }

    pub fn current() -> f64 {
        let picked = prefs::number(Self::KEY).filter(|s| *s >= *Self::RANGE.start());
        // One that is too large counts as none on Windows, and as the largest on the Mac.
        let picked = picked.map(|s| s.min(if cfg!(windows) { s } else { *Self::RANGE.end() })).filter(|s| Self::RANGE.contains(s));
        picked.unwrap_or_else(Self::usual)
    }

    pub fn set(size: f64) {
        prefs::set(Self::KEY, size.clamp(*Self::RANGE.start(), *Self::RANGE.end()));
    }
}

/// The terminals' font family: the pick, else the usual one.
pub struct TerminalFont;

impl TerminalFont {
    /// The family picked in Settings or on another computer, "" for none.
    pub fn picked() -> String {
        prefs::string(KEY).unwrap_or_default()
    }

    /// The family picked, if the terminals can draw in it here (it may have been uninstalled since). `installed` says whether a
    /// family is on this computer.
    pub fn chosen(installed: &dyn Fn(&str) -> bool) -> Option<String> {
        let f = Self::picked();
        (!f.is_empty() && installed(&f)).then_some(f)
    }

    /// What the terminals use when nothing is picked. Mac: the iTerm2 family, else SF Mono (`iterm_family`: the family of the iTerm2
    /// font, found by the caller from its PostScript name). Windows: the first installed family of the stack.
    pub fn usual(iterm_family: Option<String>, installed: &dyn Fn(&str) -> bool) -> String {
        if cfg!(windows) {
            return STACK_WINDOWS.iter().find(|f| installed(f)).map_or(USUAL_WINDOWS, |f| f).to_owned();
        }
        iterm_family.unwrap_or_else(|| SYSTEM_MAC.to_owned())
    }

    pub fn current(iterm_family: Option<String>, installed: &dyn Fn(&str) -> bool) -> String {
        Self::chosen(installed).unwrap_or_else(|| Self::usual(iterm_family, installed))
    }

    /// Nil or "": back to the usual one. A name that's too long, has control characters or isn't a font on this computer is refused,
    /// and the pick stays as it was. True when it was kept.
    pub fn set(family: Option<&str>, installed: &dyn Fn(&str) -> bool) -> bool {
        let f = family.map_or("", str::trim);
        if f.is_empty() {
            prefs::remove(KEY);
            return true;
        }
        if f.chars().count() > 100 || f.chars().any(char::is_control) || !installed(f) {
            return false;
        }
        prefs::set(KEY, f);
        true
    }
}
