//! Links in terminal text: Ghostty's URL and file path pattern, what a match
//! points to, and handing it to the system to open.

// Taken from Herdr (https://github.com/herdrdev/herdr-app, Apache-2.0, see vendor/LICENSE-HERDR) and changed for Orbiterm.

use fancy_regex::Regex;
use std::num::NonZeroU32;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Ghostty's default link pattern (`src/config/url.zig`), plus the editor
/// remote schemes (`cursor://vscode-remote/...`, `vscode://vscode-remote/...`).
static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    let schemes = r"https?://|mailto:|ftp://|file:|ssh:|git://|ssh://|tel:|magnet:|ipfs://|ipns://|gemini://|gopher://|news:|cursor://|vscode://";
    let ipv6 = r"(?:\[[:0-9a-fA-F]+(?:[:0-9a-fA-F]*)+\](?::[0-9]+)?)";
    let scheme_chars = r"[\w\-.~:/?#@!$&*+,;=%]";
    let path_chars = r"[\w\-.~:\/?#@!$&*+;=%]";
    let bracketed = r"(?:[\(\[]\w*[\)\]])?";
    let no_trailing_punctuation = r"(?<![,.])";
    let no_trailing_colon = r"(?<!:)";
    let dotted = r"(?=[\w\-.~:\/?#@!$&*+;=%]*\.)";
    let undotted = r"(?![\w\-.~:\/?#@!$&*+;=%]*\.)";
    let dotted_spaces = r"(?:(?<!:) (?!\w+:\/\/)(?!\.{0,2}\/)(?!~\/)[\w\-.~:\/?#@!$&*+;=%]*[\/.])*";
    let any_spaces = r"(?:(?<!:) (?!\w+:\/\/)(?!\.{0,2}\/)(?!~\/)[\w\-.~:\/?#@!$&*+;=%]+)*";
    let rooted = r"(?:\.\.\/|\.\/|(?<!\w)~\/|(?:(?<!\w)(?:[\w][\w\-.]*\/)+)?(?<!\w)\$[A-Za-z_]\w*\/|\.[\w][\w\-.]*\/|(?<![\w~\/])\/(?!\/))";
    let scheme_url = format!("(?:{schemes})(?:{ipv6}|{scheme_chars}+{bracketed})+{no_trailing_punctuation}");
    let rooted_path = format!(
        "{rooted}(?:{dotted}{path_chars}+{dotted_spaces}{no_trailing_colon}|{undotted}{path_chars}+{any_spaces}{no_trailing_colon})"
    );
    // The quick looks come first: most places of a long line without a break end there.
    let bare_path = format!(r"(?<!\w)(?<!\$\d*){dotted}[\w][\w\-.]*\/{path_chars}+{no_trailing_colon}");
    Regex::new(&format!("{scheme_url}|{rooted_path}|{bare_path}")).expect("link pattern")
});

/// The link in `text` that covers byte `at`.
pub fn find(text: &str, at: usize) -> Option<Range<usize>> {
    if cfg!(windows)
        && let Some(path) = windows_path(text, at)
    {
        return Some(path);
    }
    let near = around(text, at)?;
    let (from, at) = (near.start, at - near.start);
    for m in PATTERN.find_iter(&text[near]) {
        let m = m.ok()?;
        if m.start() > at {
            return None;
        }
        if at < m.end() {
            return Some(from + m.start()..from + m.end());
        }
    }
    None
}

/// The part of `text` round `at` that a link there could take: none goes over a sign no address has, or over two spaces. The
/// pattern's time grows with the square of the text, and a program may have printed a whole file as one line: so no path longer
/// than the system takes is looked for either, only an address.
fn around(text: &str, at: usize) -> Option<Range<usize>> {
    let bytes = text.as_bytes();
    let stop = |b: u8| b.is_ascii() && !b.is_ascii_alphanumeric() && !b" _-.~:/?#@!$&*+,;=%()[]".contains(&b);
    if bytes.get(at).is_none_or(|b| stop(*b)) {
        return None;
    }
    let apart = |i: &usize| stop(bytes[*i]) || (bytes[*i] == b' ' && bytes[*i - 1] == b' ');
    let mut start = (1..=at).rev().find(apart).map_or(usize::from(stop(bytes[0])), |i| i + usize::from(stop(bytes[i])));
    let mut end = (at + 1..bytes.len()).find(apart).unwrap_or(bytes.len());
    const LONGEST: usize = 1024;
    let word = text[start..at].rfind(' ').map_or(start, |i| start + i + 1);
    // Its scheme may be what the mouse is on.
    match text[word..end.min(text.floor_char_boundary(at + 11))].rfind("://") {
        Some(i) if at - start > LONGEST => start = text.floor_char_boundary(word + i.saturating_sub(10)),
        Some(_) => {}
        None => {
            start = start.max(text.floor_char_boundary(at.saturating_sub(LONGEST)));
            end = end.min(text.floor_char_boundary(at + LONGEST));
        }
    }
    text[start..end].contains(['/', ':']).then_some(start..end)
}

/// Windows' own way of writing a path, which Ghostty's pattern doesn't know: the word at `at` when it has a backslash or a drive in
/// it, without the brackets and quotes around it.
fn windows_path(text: &str, at: usize) -> Option<Range<usize>> {
    let start = text[..at].rfind(char::is_whitespace).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    let end = text[at..].find(char::is_whitespace).map_or(text.len(), |i| at + i);
    let word = text[start..end].trim_start_matches(['(', '[', '{', '<', '\'', '"', '`']);
    let start = end - word.len();
    let word = word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '>', '\'', '"', '`']);
    let drive = matches!(word.as_bytes(), [d, b':', b'/', ..] if d.is_ascii_alphabetic());
    ((drive || word.contains('\\')) && !word.contains("://") && (start..start + word.len()).contains(&at)).then(|| start..start + word.len())
}

/// Another computer's file (`\\host\share`): Windows would sign in there only to look whether it exists.
fn elsewhere(path: &str) -> bool {
    cfg!(windows) && path.len() > 1 && path.bytes().take(2).all(|b| b == b'/' || b == b'\\')
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Url(String),
    File(PathBuf),
}

fn has_scheme(link: &str) -> bool {
    link.split_once(':').is_some_and(|(s, _)| {
        s.len() > 1 && s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

/// What a link opens. File paths count only when they exist here; relative ones need the terminal's folder.
pub fn resolve(link: &str, cwd: Option<&Path>) -> Option<Target> {
    if has_scheme(link) {
        return Some(existing_file_url(link).map_or_else(|| Target::Url(link.to_owned()), Target::File));
    }
    if elsewhere(link) {
        return None;
    }
    let full = expand_file(link, cwd)?;
    // `~/\\host\share`, joined, is `\\host\share` alone.
    if elsewhere(&full.to_string_lossy()) && !cwd.is_some_and(|c| full.starts_with(c)) && !full.starts_with(orbiterm_base::paths::home()) {
        return None;
    }
    // Windows ignores a trailing period when checking whether a path exists.
    if !(cfg!(windows) && full.extension().is_some_and(|ext| ext.is_empty())) && full.exists() {
        return Some(Target::File(full));
    }
    let full = full.to_str()?;
    let bare = without_suffix(full);
    (bare != full && Path::new(bare).exists()).then(|| Target::File(PathBuf::from(bare)))
}

/// The line and column a path link names ("file.rs:12", "file.rs:12:4", "file.rs#L12", "file.rs:5-12"), when `path`, the file it
/// resolved to, doesn't itself end that way.
pub fn position(link: &str, path: &Path) -> (Option<u32>, Option<u32>) {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if has_scheme(link) || link.ends_with(name) {
        return (None, None);
    }
    let bare = link.strip_suffix('.').unwrap_or(link);
    let first = |lines: &str| line_range(lines).filter(|l| *l > 0);
    if let Some((_, lines)) = bare.rsplit_once("#L").filter(|(_, l)| first(l).is_some()).or_else(|| bare.rsplit_once(':').filter(|(_, l)| l.contains('-'))) {
        return (first(lines), None);
    }
    let (mut rest, mut numbers) = (bare, Vec::new());
    for _ in 0..2 {
        match rest.rsplit_once(':') {
            Some((head, n)) if is_number(n) => {
                numbers.push(n.parse::<u32>().ok().filter(|n| *n > 0));
                rest = head;
            }
            _ => break,
        }
    }
    numbers.reverse();
    (numbers.first().copied().flatten(), numbers.get(1).copied().flatten())
}

fn expand_file(link: &str, cwd: Option<&Path>) -> Option<PathBuf> {
    let home = orbiterm_base::paths::home();
    let expanded = if let Some(rest) = link.strip_prefix("~/").or_else(|| link.strip_prefix("~\\").filter(|_| cfg!(windows))) {
        home.join(rest)
    } else if cfg!(windows)
        && let [b'/', drive, b'/', ..] = link.as_bytes()
        && drive.is_ascii_alphabetic()
    {
        // Git Bash's way of writing C:\...
        PathBuf::from(format!("{}:{}", char::from(*drive), &link[2..]))
    } else if let Some(var) = link.strip_prefix('$') {
        let (name, rest) = var.split_once('/').unwrap_or((var, ""));
        let base = match name {
            "PWD" => cwd?.to_path_buf(),
            "HOME" => home.to_path_buf(),
            _ => PathBuf::from(std::env::var_os(name)?),
        };
        base.join(rest)
    } else {
        PathBuf::from(link)
    };
    Some(if expanded.is_absolute() { expanded } else { cwd?.join(expanded) })
}

// Plain paths may end in a period, diagnostic coordinates or a line range.
fn without_suffix(path: &str) -> &str {
    let bare = path.strip_suffix('.').unwrap_or(path);
    if let Some((head, lines)) = bare.rsplit_once("#L")
        && line_range(lines).is_some()
    {
        return head;
    }
    without_colon_suffix(bare)
}

fn without_colon_suffix(path: &str) -> &str {
    if let Some((head, lines)) = path.rsplit_once(':')
        && lines.contains('-')
        && line_range(lines).is_some()
    {
        return head;
    }
    without_coordinates(path)
}

fn without_coordinates(mut bare: &str) -> &str {
    for _ in 0..2 {
        match bare.rsplit_once(':') {
            Some((head, n)) if is_number(n) => bare = head,
            _ => break,
        }
    }
    bare
}

/// `5`, `5-12` or `5-L12`: the first line of a range.
fn line_range(text: &str) -> Option<u32> {
    let (start, end) = text.split_once('-').unwrap_or((text, "1"));
    let end = end.strip_prefix('L').unwrap_or(end);
    is_number(end).then_some(())?;
    start.parse::<NonZeroU32>().ok().map(NonZeroU32::get)
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn existing_file_url(link: &str) -> Option<PathBuf> {
    let rest = link.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    // Another host's file, or no path.
    if !rest.starts_with('/') {
        return None;
    }
    let path = rest.split(['?', '#']).next()?;
    let decoded = decode_file_url_path(path)?;
    if elsewhere(&decoded) {
        return None;
    }
    let exact = file_url_path(&decoded);
    if exact.exists() {
        return Some(exact);
    }
    // Escaped suffix characters belong to the filename.
    let bare = without_colon_suffix(path);
    if bare == path {
        return None;
    }
    let file = file_url_path(&decode_file_url_path(bare)?);
    file.exists().then_some(file)
}

fn decode_file_url_path(path: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(path.len());
    let mut i = 0;
    while i < path.len() {
        if path.as_bytes()[i] == b'%' {
            bytes.push(u8::from_str_radix(path.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            bytes.push(path.as_bytes()[i]);
            i += 1;
        }
    }
    String::from_utf8(bytes).ok()
}

fn file_url_path(path: &str) -> PathBuf {
    // `/C:/Users/...` names `C:\Users\...`.
    if cfg!(windows) && path.as_bytes().get(2) == Some(&b':') && path.as_bytes()[1].is_ascii_alphabetic() {
        return PathBuf::from(path[1..].replace('/', "\\"));
    }
    PathBuf::from(path)
}

/// Hands the target to the system's default handler.
pub fn open(target: &Target) {
    let arg = match target {
        Target::Url(u) => std::ffi::OsStr::new(u),
        Target::File(p) => p.as_os_str(),
    };
    open_system(arg);
}

#[cfg(windows)]
fn open_system(arg: &std::ffi::OsStr) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };

    let mut wide: Vec<u16> = arg.encode_wide().collect();
    if wide.contains(&0) {
        tracing::warn!("cannot open a link containing a NUL");
        return;
    }
    wide.push(0);
    // ShellExecuteW can pump messages; never reenter GPUI while it handles a click.
    std::thread::spawn(move || {
        let initialized = unsafe { CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) };
        // Explorer interprets '=' as its own arguments; the handler gets a literal target.
        let result = unsafe {
            ShellExecuteW(std::ptr::null_mut(), std::ptr::null(), wide.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL)
        } as isize;
        if result <= 32 {
            tracing::warn!("cannot open link: ShellExecuteW returned {result}");
        }
        if initialized >= 0 {
            unsafe { CoUninitialize() };
        }
    });
}

#[cfg(not(windows))]
fn open_system(arg: &std::ffi::OsStr) {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let spawned = std::process::Command::new(opener)
        .arg(arg)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    match spawned {
        // Reaped off the UI thread so it never lingers as a zombie.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => tracing::warn!("cannot run {opener}: {e}"),
    }
}
