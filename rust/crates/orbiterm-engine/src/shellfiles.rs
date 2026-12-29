//! The files a shell command writes, deletes or moves (Support.swift's commandFiles, windows/src/shellfiles.js), for Source
//! Control: a repo where an AI only ran `rm`, `mv` or `> file` still has to show. On Windows the shells are Git Bash,
//! PowerShell and cmd, so their words are understood too (Remove-Item, Move-Item, Set-Content, del, ren...); on the Mac only
//! the shell's own.

use std::collections::HashMap;
use std::sync::LazyLock;

use orbiterm_base::paths;
use regex::Regex;

const WIN: bool = cfg!(windows);
/// Marks the words the shell itself makes (a quoted word never starts with it): a subshell's parentheses, a redirect's
/// operator and "<" (the word after either is its file).
const MARK: char = '\u{1}';

fn open() -> String {
    format!("{MARK}(")
}
fn close() -> String {
    format!("{MARK})")
}
fn read_mark() -> String {
    format!("{MARK}<")
}

const LEAD: &[&str] = &["sudo", "command", "builtin", "exec", "env", "time", "nohup", "nice", "xargs", "if", "elif", "then", "else", "while", "until", "do", "!", "{"];
const LEAD_CMD: &[&str] = &["call", "start"];
const CD: &[&str] = &["cd", "chdir", "set-location", "sl"];
const PUSH: &[&str] = &["pushd", "push-location"];
const POP: &[&str] = &["popd", "pop-location"];
const PS_ONLY: &[&str] = &["ri", "mi", "cpi", "rni", "sc", "ac", "ni"];
const DELETE: &[&str] = &["rm", "unlink", "rmdir", "trash", "del", "erase", "rd", "remove-item", "ri", "touch", "tee", "tee-object"];
const FIRST: &[&str] = &["set-content", "sc", "add-content", "ac", "out-file", "new-item", "ni", "clear-content"];
const BOTH: &[&str] = &["mv", "move", "move-item", "mi"];
const TARGET: &[&str] = &["cp", "copy", "xcopy", "copy-item", "cpi", "robocopy"];
const RENAME: &[&str] = &["ren", "rename", "rename-item", "rni"];
const NAMED_FILE: &[&str] = &["path", "literalpath", "filepath", "lp"];
const NAMED_DEST: &[&str] = &["destination"];
const NAMED_VALUE: &[&str] = &["value", "itemtype", "type", "include", "exclude", "filter", "encoding", "stream", "name", "newname", "erroraction", "ea", "warningaction", "wa", "width", "depth", "credential", "inputobject", "pathtype", "hash"];

/// A pattern, compiled once.
macro_rules! rx {
    ($p:literal) => {{
        static R: LazyLock<Regex> = LazyLock::new(|| Regex::new($p).expect("a fixed pattern"));
        &*R
    }};
}

// ---------- paths, as the platform writes them ----------

fn sep(c: char) -> bool {
    c == '/' || (WIN && c == '\\')
}

fn root_of(p: &str) -> usize {
    let b: Vec<char> = p.chars().collect();
    if WIN {
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == ':' {
            return if b.len() >= 3 && sep(b[2]) { 3 } else { 2 };
        }
        if b.len() >= 2 && sep(b[0]) && sep(b[1]) {
            return 2;
        }
    }
    usize::from(!b.is_empty() && sep(b[0]))
}

fn is_absolute(p: &str) -> bool {
    let r = root_of(p);
    if WIN { r >= 3 || (r == 2 && p.starts_with(['/', '\\'])) } else { r == 1 }
}

fn normalize(p: &str) -> String {
    let chars: Vec<char> = p.chars().collect();
    let r = root_of(p);
    let root: String = chars[..r].iter().map(|c| if WIN && *c == '/' { '\\' } else { *c }).collect();
    let rest: String = chars[r..].iter().collect();
    let mut parts: Vec<&str> = vec![];
    for part in rest.split(sep) {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|l| *l != "..") {
                    parts.pop();
                } else if root.is_empty() {
                    parts.push("..");
                }
            }
            x => parts.push(x),
        }
    }
    let s = if WIN { "\\" } else { "/" };
    format!("{root}{}", parts.join(s))
}

fn join(a: &str, b: &str) -> String {
    normalize(&format!("{a}{}{b}", if WIN { '\\' } else { '/' }))
}

fn basename(p: &str) -> String {
    p.trim_end_matches(sep).rsplit(sep).next().unwrap_or("").to_string()
}

fn dirname(p: &str) -> String {
    let t = p.trim_end_matches(sep);
    match t.rfind(sep) {
        Some(0) => t[..1].to_string(),
        Some(i) => t[..i].to_string(),
        None => ".".into(),
    }
}

fn home() -> String {
    paths::home().to_string_lossy().into_owned()
}

fn tmpdir() -> String {
    std::env::temp_dir().to_string_lossy().trim_end_matches(sep).to_string()
}

/// Whether a file is no project's: devices and scratch space (/tmp, %TEMP%, AppData\Local\Temp).
fn is_scratch(p: &str) -> bool {
    if !WIN {
        return ["/dev", "/tmp", "/private/tmp", "/var/tmp", "/private/var/tmp", "/var/folders", "/private/var/folders"].iter().any(|d| p.strip_prefix(d).is_some_and(|r| r.is_empty() || r.starts_with('/')));
    }
    let s = p.replace('\\', "/").to_lowercase();
    let tmp = tmpdir().replace('\\', "/").to_lowercase();
    (!tmp.is_empty() && (s == tmp || s.starts_with(&format!("{tmp}/"))))
        || rx!(r"(^|/)appdata/local/temp(/|$)|^[a-z]:/windows/temp(/|$)|^/(dev|tmp|var/tmp|private/tmp|var/folders|private/var/folders)(/|$)").is_match(&s)
        || rx!(r"^(nul|con|prn|aux)(\.[^/]*)?$").is_match(s.rsplit('/').next().unwrap_or(""))
}

const SCRATCH: &str = "/dev/scratch";

/// A word as a path: absolute, or from `dir`; None for what can't be told (a variable, another user's home, an unknown
/// folder) and for a Git Bash path with no drive in it (/usr/bin: the bash's own tree).
fn resolve(raw: &str, dir: &str) -> Option<String> {
    let home = home();
    let mut p = if WIN {
        let p = rx!(r"(?i)\$\{HOME\}|\$HOME\b|\$\{env:(?:USERPROFILE|HOME)\}|\$env:(?:USERPROFILE|HOME)\b|%USERPROFILE%").replace_all(raw, regex::NoExpand(&home)).into_owned();
        rx!(r"(?i)\$\{env:(?:TEMP|TMP)\}|\$env:(?:TEMP|TMP)\b|%(?:TEMP|TMP)%").replace_all(&p, regex::NoExpand(&tmpdir())).into_owned()
    } else {
        rx!(r"\$\{HOME\}|\$HOME\b").replace_all(raw, regex::NoExpand(&home)).into_owned()
    };
    if p.is_empty() || p.starts_with(MARK) || p.contains('$') || p.contains('`') || (WIN && p.contains('%')) {
        return None;
    }
    if p == "~" || p.starts_with("~/") || (WIN && p.starts_with("~\\")) {
        p = format!("{home}{}", &p[1..]);
    } else if p.starts_with('~') {
        return None;
    }
    if WIN {
        // Git Bash writes C:\x as /c/x (Cygwin: /cygdrive/c/x, WSL: /mnt/c/x).
        if let Some(m) = rx!(r"(?i)^/(?:cygdrive/|mnt/)?([a-z])(?:/(.*))?$").captures(&p) {
            p = format!("{}:\\{}", m[1].to_uppercase(), m.get(2).map_or("", |x| x.as_str()));
        } else if rx!(r"^/(dev|tmp|var/tmp)(/|$)").is_match(&p) {
            return Some(SCRATCH.into());
        } else if p.starts_with('/') && !p.starts_with("//") {
            return None;
        } else if rx!(r"(?i)^[a-z]:(?:[^\\/]|$)").is_match(&p) {
            // `D:x` (and `D:` alone) is relative to that drive's own current folder, which isn't known.
            return None;
        }
    }
    if !is_absolute(&p) {
        // A relative folder to start from (a log that gave none) isn't one.
        if dir.is_empty() || !is_absolute(dir) {
            return None;
        }
        p = join(dir, &p);
    }
    let n = normalize(&p);
    if n.chars().count() == root_of(&n) {
        return Some(n);
    }
    let t = n.trim_end_matches(sep).to_string();
    (!t.is_empty()).then_some(t)
}

// ---------- the command line as words ----------

struct Heredoc {
    end: String,
    tabs: bool,
}

/// A command line as words, one list per simple command (split at ; && || | & and line ends), quotes, escapes, comments and
/// PowerShell's here-strings honoured. A heredoc's body is skipped: it's text, not commands.
fn segments(s: &str) -> Vec<Vec<String>> {
    let s: Vec<char> = s.chars().collect();
    let at = |i: usize| s.get(i).copied();
    let mut out: Vec<Vec<String>> = vec![];
    let mut words: Vec<String> = vec![];
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut in_word = false;
    let mut heredocs: Vec<Heredoc> = vec![];
    let mut i = 0;
    macro_rules! end_word {
        () => {
            if in_word {
                words.push(std::mem::take(&mut word));
                #[allow(unused_assignments)]
                {
                    in_word = false;
                }
            }
        };
    }
    macro_rules! end_segment {
        () => {
            end_word!();
            if !words.is_empty() {
                out.push(std::mem::take(&mut words));
            }
        };
    }
    let index_of = |c: char, from: usize| (from..s.len()).find(|&k| s[k] == c);
    while i < s.len() {
        let ch = s[i];
        i += 1;
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else if ch == '\\' && q == '"' && !WIN && i < s.len() {
                word.push(s[i]);
                i += 1;
            } else if ch == '\\' && q == '"' && WIN && matches!(at(i), Some('"' | '\\' | '$')) && (at(i) != Some('"') || index_of('"', i + 1).is_some()) {
                // `\"` is a quote in the string, unless it's the end of a Windows path ("C:\dir\") with no quote after it.
                word.push(s[i]);
                i += 1;
            } else {
                word.push(ch);
            }
            continue;
        }
        match ch {
            '\\' => {
                if at(i) == Some('\n') {
                    i += 1;
                } else if !WIN {
                    // Before anything else, that character as it is.
                    if i < s.len() {
                        word.push(s[i]);
                        in_word = true;
                        i += 1;
                    }
                } else if at(i) == Some('\r') && at(i + 1) == Some('\n') {
                    i += 2;
                } else if matches!(at(i), Some(' ' | '\t')) && rx!(r"(?i)^[a-z]:").is_match(&word) {
                    word.push(ch);
                    in_word = true;
                } else if i < s.len() && " \"'$;&|<>()#".contains(s[i]) {
                    word.push(s[i]);
                    i += 1;
                    in_word = true;
                } else {
                    word.push(ch);
                    in_word = true;
                }
            }
            '`' if WIN => {
                if at(i) == Some('\n') {
                    i += 1;
                } else if at(i) == Some('\r') && at(i + 1) == Some('\n') {
                    i += 2;
                } else {
                    word.push(ch);
                    in_word = true;
                }
            }
            '\'' | '"' => {
                quote = Some(ch);
                in_word = true;
            }
            ' ' | '\t' | '\r' => {
                end_word!();
            }
            '#' => {
                if !in_word {
                    while i < s.len() && s[i] != '\n' {
                        i += 1;
                    }
                } else {
                    word.push(ch);
                }
            }
            '@' if WIN => {
                // A PowerShell here-string (@' ... '@ or @" ... "@): its body is text, up to the line that starts with its end.
                let rest: String = s[(i + 1).min(s.len())..(i + 40).min(s.len())].iter().collect();
                if !in_word && matches!(at(i), Some('\'' | '"')) && rx!(r"^[ \t]*\r?\n").is_match(&rest) {
                    let end = format!("{}@", s[i]);
                    match index_of('\n', i) {
                        None => i = s.len(),
                        Some(mut p) => {
                            while p < s.len() {
                                let nl = index_of('\n', p + 1);
                                let line: String = s[(p + 1).min(s.len())..nl.unwrap_or(s.len())].iter().collect();
                                p = nl.unwrap_or(s.len());
                                if line.trim_start().starts_with(&end) {
                                    break;
                                }
                            }
                            i = p;
                        }
                    }
                    word.push_str("@here");
                    in_word = true;
                } else {
                    word.push(ch);
                    in_word = true;
                }
            }
            '(' => {
                if word.ends_with('$') {
                    // `$(...)` is part of its word (one that can't be told, so no file).
                    let mut depth = 1;
                    word.push(ch);
                    while i < s.len() && depth > 0 {
                        if s[i] == '(' {
                            depth += 1;
                        } else if s[i] == ')' {
                            depth -= 1;
                        }
                        word.push(s[i]);
                        i += 1;
                    }
                } else {
                    end_segment!();
                    out.push(vec![open()]);
                }
            }
            ')' => {
                end_segment!();
                out.push(vec![close()]);
            }
            ';' | '|' => {
                end_segment!();
            }
            '\n' => {
                end_segment!();
                // The heredocs named on the line just ended: their bodies, up to each one's end word.
                for h in heredocs.drain(..) {
                    while i < s.len() {
                        let j = index_of('\n', i).unwrap_or(s.len());
                        let mut line: String = s[i..j].iter().collect();
                        i = (j + 1).min(s.len());
                        if line.ends_with('\r') {
                            line.pop();
                        }
                        let cmp = if h.tabs { line.trim_start_matches('\t').to_string() } else { line };
                        if cmp == h.end {
                            break;
                        }
                    }
                }
            }
            '&' => {
                // `&>file` sends both streams to the file; `&&` and a lone `&` end the command.
                if at(i) == Some('>') {
                    end_word!();
                    word = "&".into();
                    in_word = true;
                } else {
                    end_segment!();
                }
            }
            '>' => {
                // An operator of its own, with its stream (`2>`, `&>`, `*>`) and what follows it (`>>`, `>|`, `>&`).
                let mut op = String::new();
                if in_word && (word == "&" || (word.chars().count() == 1 && word.chars().all(|c| c.is_ascii_digit() || c == '*'))) {
                    op = std::mem::take(&mut word);
                    in_word = false;
                } else {
                    end_word!();
                }
                op.push('>');
                while i < s.len() && ">|&".contains(s[i]) && op.chars().count() < 4 {
                    op.push(s[i]);
                    i += 1;
                }
                words.push(format!("{MARK}{op}"));
            }
            '<' => {
                end_word!();
                if at(i) == Some('<') && at(i + 1) == Some('<') {
                    i += 2;
                    words.push(read_mark());
                } else if at(i) == Some('<') {
                    // A heredoc: its end word (quotes and `-` aside); the rest of the line goes on as commands.
                    i += 1;
                    let tabs = at(i) == Some('-');
                    if tabs {
                        i += 1;
                    }
                    while matches!(at(i), Some(' ' | '\t')) {
                        i += 1;
                    }
                    let mut end = String::new();
                    while i < s.len() && !" \t\r\n;|&<>()".contains(s[i]) {
                        if !matches!(s[i], '\'' | '"' | '\\') {
                            end.push(s[i]);
                        }
                        i += 1;
                    }
                    if !end.is_empty() {
                        heredocs.push(Heredoc { end, tabs });
                    }
                } else {
                    words.push(read_mark());
                }
            }
            _ => {
                word.push(ch);
                in_word = true;
            }
        }
    }
    end_segment!();
    out
}

fn is_assignment(w: &str) -> bool {
    rx!(r"^[A-Za-z0-9_]+=").is_match(w)
}

fn is_cmd_flag(a: &str) -> bool {
    rx!(r"(?i)^/[a-z?]+(:\S*)?$").is_match(a)
}

/// Wrappers that run the command after them, and the shell's own words.
fn is_lead(w: &str) -> bool {
    if WIN {
        let w = w.to_lowercase();
        return has(LEAD, &w) || has(LEAD_CMD, &w);
    }
    has(LEAD, w)
}

fn has(list: &[&str], x: &str) -> bool {
    list.contains(&x)
}

/// The files a command line writes, deletes or moves, as absolute paths (a deleted one needs no longer exist; at most 40).
/// A `cd` earlier in the command (only until its subshell ends) and `git -C` change the folder relative paths mean. What a
/// command merely reads, or a script writes on its own, isn't here: only the AI's own changes.
pub(crate) fn command_files(command: &str, base: &str) -> Vec<String> {
    files_at(command, base, 0)
}

fn files_at(command: &str, base: &str, depth: u32) -> Vec<String> {
    let mut cwd = base.to_string();
    let mut out: Vec<String> = vec![];
    let mut outer: Vec<String> = vec![];
    let cut: String = command.chars().take(6000).collect();
    let (open, close, read) = (open(), close(), read_mark());
    fn add(out: &mut Vec<String>, raw: &str, dir: &str) {
        let Some(p) = resolve(raw, dir) else { return };
        if p == SCRATCH || p.chars().count() == root_of(&p) || is_scratch(&p) {
            return;
        }
        out.push(p);
    }
    for segment in segments(&cut) {
        // A subshell's `cd` ends with it: `(cd sub && make); rm x` removes x where the command began.
        if segment.len() == 1 && segment[0] == open {
            outer.push(cwd.clone());
            continue;
        }
        if segment.len() == 1 && segment[0] == close {
            if let Some(o) = outer.pop() {
                cwd = o;
            }
            continue;
        }
        // Redirects: `> f`, `>> f`, `2> f`, `&> f` write f; `2>&1` and `>&2` go to a stream, and `< f` only reads f.
        let mut words: Vec<String> = vec![];
        let mut i = 0;
        while i < segment.len() {
            let w = &segment[i];
            i += 1;
            if !w.starts_with(MARK) {
                words.push(w.clone());
                continue;
            }
            let target = segment.get(i).cloned().unwrap_or_default();
            i += 1;
            if *w != read && !w.ends_with('&') {
                add(&mut out, &target, &cwd);
            }
        }
        // Environment assignments, the wrappers that run the real command and the shell's own words before it.
        while !words.is_empty() && (words[0].starts_with('-') || is_lead(&words[0]) || is_assignment(&words[0])) {
            words.remove(0);
        }
        if words.is_empty() {
            continue;
        }
        if !WIN {
            unix_command(&words, &mut cwd, |f, dir| add(&mut out, f, dir));
            if out.len() > 40 {
                break;
            }
            continue;
        }
        let first = words[0].clone();
        let head = {
            let b = basename(&first.replace('\\', "/")).to_lowercase();
            rx!(r"\.(exe|cmd|bat|com)$").replace(&b, "").into_owned()
        };
        let args: Vec<String> = words[1..].to_vec();
        // `bash -c "rm x"`, `cmd /c del x`, `powershell -Command "Remove-Item x"`: the script is a command line of its own.
        if depth < 2 && matches!(head.as_str(), "bash" | "sh" | "zsh" | "dash" | "cmd" | "powershell" | "pwsh") {
            let re = match head.as_str() {
                "cmd" => rx!(r"(?i)^//?[ck]$"),
                "powershell" | "pwsh" => rx!(r"(?i)^-c(o(m(m(a(n(d)?)?)?)?)?)?$"),
                _ => rx!(r"^-[a-z]*c$"),
            };
            if let Some(k) = args.iter().position(|a| re.is_match(a)).filter(|k| k + 1 < args.len()) {
                let inner = if head == "cmd" { args[k + 1..].join(" ") } else { args[k + 1].clone() };
                out.extend(files_at(&inner, &cwd, depth + 1));
                continue;
            }
        }
        // PowerShell's named parameters: `-Path x`, `-Destination y`; a switch has no value (`-Force`, `-Recurse`).
        let mut positional: Vec<String> = vec![];
        let mut named: HashMap<String, String> = HashMap::new();
        let flag_re = rx!(r"(?i)^-([a-z]+)(?::(.*))?$");
        let mut k = 0;
        while k < args.len() {
            let a = &args[k];
            k += 1;
            if let Some(f) = flag_re.captures(a).filter(|_| !is_cmd_flag(a)) {
                let key = f[1].to_lowercase();
                if has(NAMED_FILE, &key) || has(NAMED_DEST, &key) || has(NAMED_VALUE, &key) {
                    let value = f.get(2).map(|m| m.as_str().to_string()).or_else(|| {
                        k += 1;
                        args.get(k - 1).cloned()
                    });
                    if let Some(v) = value {
                        named.insert(key, v);
                    }
                }
                continue;
            }
            if is_cmd_flag(a) || a == "}" || a == "--" {
                continue;
            }
            positional.push(a.clone());
        }
        let ps = head.contains('-') || has(PS_ONLY, &head);
        let split = |list: Vec<String>| -> Vec<String> { list.into_iter().flat_map(|f| if ps { f.split(',').map(String::from).collect::<Vec<_>>() } else { vec![f] }).filter(|f| !f.is_empty()).collect() };
        let mut all: Vec<String> = vec![];
        for key in ["path", "literalpath", "filepath"] {
            if let Some(v) = named.get(key) {
                all.push(v.clone());
            }
        }
        all.extend(positional);
        let files = split(all);
        let h = head.as_str();
        if has(CD, h) {
            // Somewhere it can't tell (`cd "$DIR"`, `cd -`): what comes after is relative to an unknown folder, not the old one.
            cwd = if files.is_empty() { home() } else { resolve(&files[0], &cwd).unwrap_or_default() };
        } else if has(PUSH, h) {
            cwd = files.first().and_then(|f| resolve(f, &cwd)).unwrap_or_default();
        } else if has(POP, h) {
            cwd = String::new();
        } else if rx!(r"(?i)^[a-z]:$").is_match(&first) {
            // cmd's drive switch (`D:`): its folder there isn't known.
            cwd = String::new();
        } else if has(DELETE, h) {
            for f in &files {
                add(&mut out, f, &cwd);
            }
        } else if has(FIRST, h) {
            let kind = named.get("itemtype").or(named.get("type")).map(|s| s.to_lowercase()).unwrap_or_default();
            let is_dir = kind == "dir" || kind == "directory";
            if !files.is_empty() && !is_dir {
                // New-Item -Path dir -Name n makes dir\n.
                if h.starts_with('n') && named.contains_key("name") && named.contains_key("path") {
                    add(&mut out, &join(&files[0], &named["name"]), &cwd);
                } else {
                    add(&mut out, &files[0], &cwd);
                }
            }
        } else if has(BOTH, h) {
            for f in files.iter().chain(named.get("destination")) {
                add(&mut out, f, &cwd);
            }
        } else if has(TARGET, h) {
            // robocopy's target is its second word (file names may follow it); the others' is the last.
            let target = named.get("destination").cloned().or_else(|| (files.len() >= 2).then(|| files[if h == "robocopy" { 1 } else { files.len() - 1 }].clone()));
            if let Some(t) = target {
                add(&mut out, &t, &cwd);
            }
        } else if has(RENAME, h) {
            if let Some(f) = files.first() {
                add(&mut out, f, &cwd);
            }
            // The new name is one in the same folder: `ren a.txt b.txt`, `Rename-Item a.txt -NewName b.txt`.
            let to = named.get("newname").cloned().or_else(|| files.get(1).cloned());
            let from = resolve(files.first().map_or("", |s| s.as_str()), &cwd);
            if let Some(to) = to {
                match from {
                    Some(from) if !to.contains(['/', '\\']) => add(&mut out, &join(&dirname(&from), &to), &cwd),
                    _ => add(&mut out, &to, &cwd),
                }
            }
        } else if h == "git" {
            git_command(&args, &cwd, |f, dir| add(&mut out, f, dir));
        }
        if out.len() > 40 {
            break;
        }
    }
    out.truncate(40);
    out
}

/// `git rm` and `git mv`: `git -C dir ...` and `git -c k=v ...` come before the subcommand.
fn git_command(args: &[String], cwd: &str, mut add: impl FnMut(&str, &str)) {
    let mut dir = cwd.to_string();
    let mut k = 0;
    while k < args.len() && args[k].starts_with('-') {
        if args[k] == "-C" && k + 1 < args.len() {
            dir = resolve(&args[k + 1], &dir).unwrap_or_default();
            k += 2;
        } else if args[k] == "-c" {
            k += 2;
        } else {
            k += 1;
        }
    }
    if k < args.len() && (args[k] == "rm" || args[k] == "mv") {
        for f in args[k + 1..].iter().filter(|f| !f.starts_with('-')) {
            add(f, &dir);
        }
    }
}

/// One command of the Mac's shells.
fn unix_command(words: &[String], cwd: &mut String, mut add: impl FnMut(&str, &str)) {
    let args = &words[1..];
    let files: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
    let to = |cwd: &str| files.first().and_then(|f| resolve(f, cwd)).unwrap_or_default();
    match basename(&words[0]).as_str() {
        // Somewhere it can't tell (`cd "$DIR"`, `cd -`): what comes after is relative to an unknown folder, not the old one.
        "cd" => *cwd = if args.is_empty() { home() } else { to(cwd) },
        "pushd" => *cwd = to(cwd),
        "popd" => cwd.clear(),
        "rm" | "unlink" | "rmdir" | "trash" | "mv" | "touch" | "tee" => files.iter().for_each(|f| add(f, cwd)),
        "cp" if files.len() >= 2 => add(files[files.len() - 1], cwd),
        "git" => git_command(args, cwd, add),
        _ => {}
    }
}
