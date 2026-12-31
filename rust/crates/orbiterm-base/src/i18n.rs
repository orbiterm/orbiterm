//! The app's language. The catalogs are i18n/<lang>/<namespace>.json, the same files the Swift and Electron apps read,
//! merged under "<namespace>." as one dictionary per language.

use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::LazyLock;

pub struct Language {
    pub code: String,
    pub name: String,
}

/// The languages the app has, in the picker's order (i18n/languages.json).
pub static LANGUAGES: LazyLock<Vec<Language>> = LazyLock::new(|| {
    let list = crate::I18N_FILES
        .get_file("languages.json")
        .and_then(|f| serde_json::from_slice::<Vec<HashMap<String, String>>>(f.contents()).ok())
        .unwrap_or_default();
    list.into_iter()
        .filter_map(|mut l| {
            let code = l.remove("code")?;
            Some(Language { name: l.remove("name").unwrap_or_else(|| code.clone()), code })
        })
        .collect()
});

static CATALOGS: LazyLock<HashMap<String, HashMap<String, String>>> = LazyLock::new(|| {
    LANGUAGES.iter().map(|l| (l.code.clone(), load(&l.code))).collect()
});

fn load(code: &str) -> HashMap<String, String> {
    let mut all = HashMap::new();
    let Some(dir) = crate::I18N_FILES.get_dir(code) else { return all };
    for file in dir.files() {
        let Some(ns) = file.path().file_stem().and_then(|s| s.to_str()) else { continue };
        match serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(file.contents()) {
            Ok(map) => all.extend(map.into_iter().filter_map(|(k, v)| Some((format!("{ns}.{k}"), v.as_str()?.to_owned())))),
            Err(e) => tracing::error!("i18n: {} unreadable: {e}", file.path().display()),
        }
    }
    all
}

fn known(code: &str) -> bool {
    LANGUAGES.iter().any(|l| l.code == code)
}

/// "system" or a language code: the choice in Settings.
pub fn setting() -> String {
    crate::prefs::string("language").filter(|v| known(v)).unwrap_or_else(|| "system".into())
}

static LANG: LazyLock<RwLock<&'static str>> = LazyLock::new(|| RwLock::new(resolve()));

pub fn set(value: &str) {
    crate::prefs::set("language", if known(value) { value } else { "system" });
    *LANG.write() = resolve();
}

/// Small letters as the language in use has them: in Turkish "I" is "ı" and "İ" is "i".
pub fn lower(s: &str) -> String {
    if lang() == "tr" { s.replace('I', "ı").replace('İ', "i").to_lowercase() } else { s.to_lowercase() }
}

/// The language in use: the choice, or for "system" the first of the computer's languages the app has, else English.
pub fn lang() -> &'static str {
    *LANG.read()
}

fn resolve() -> &'static str {
    let wanted = setting();
    let find = |code: &str| LANGUAGES.iter().find(|l| l.code == code).map(|l| l.code.as_str());
    if let Some(code) = find(&wanted) {
        return code;
    }
    system_languages().iter().find_map(|tag| find(&tag.split(['-', '_']).next().unwrap_or("").to_lowercase())).unwrap_or("en")
}

#[cfg(target_os = "macos")]
fn system_languages() -> Vec<String> {
    objc2_foundation::NSLocale::preferredLanguages().iter().map(|s| s.to_string()).collect()
}

#[cfg(windows)]
fn system_languages() -> Vec<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut count, mut len) = (0u32, 0u32);
    unsafe {
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, std::ptr::null_mut(), &mut len) == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u16; len as usize];
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buf.as_mut_ptr(), &mut len) == 0 {
            return Vec::new();
        }
        buf.split(|c| *c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn system_languages() -> Vec<String> {
    std::env::var("LANG").into_iter().collect()
}

fn lookup(key: &str, count: Option<i64>) -> Option<&'static str> {
    let lang = lang();
    for code in [lang, "en"] {
        let Some(d) = CATALOGS.get(code) else { continue };
        if let Some(n) = count {
            // English and Turkish: 1 is "one", everything else "other".
            let one = if n == 1 { "one" } else { "other" };
            if let Some(s) = d.get(&format!("{key}_{one}")).or_else(|| d.get(&format!("{key}_other"))) {
                return Some(s);
            }
        }
        if let Some(s) = d.get(key) {
            return Some(s);
        }
        if lang == "en" {
            break;
        }
    }
    None
}

/// A text in the app's language: this language, then English, then the key itself.
pub fn t(key: &str) -> String {
    tp(key, &[])
}

/// The same with values for its `{names}`. A "count" also picks the plural and is grouped as the language does it.
pub fn tp(key: &str, params: &[(&str, &str)]) -> String {
    let count = params.iter().find(|(k, _)| *k == "count").and_then(|(_, v)| v.parse::<i64>().ok());
    let Some(s) = lookup(key, count) else {
        tracing::warn!("i18n: missing key {key}");
        return key.to_owned();
    };
    if params.is_empty() || !s.contains('{') {
        return s.to_owned();
    }
    // One pass: a value that itself holds "{name}" (a chat title) is never filled again, and a placeholder without a
    // value stays as it is.
    let mut out = String::with_capacity(s.len() + 16);
    let mut rest = s;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let value = after.find('}').and_then(|close| {
            let name = &after[..close];
            let value = params.iter().find(|(k, _)| *k == name)?.1;
            Some((close, if name == "count" && let Some(n) = count { grouped(n) } else { value.to_owned() }))
        });
        match value {
            Some((close, value)) => {
                out.push_str(&value);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A whole number grouped as the language writes it: "1,234", in Turkish "1.234".
pub fn grouped(n: i64) -> String {
    let sep = if lang() == "tr" { '.' } else { ',' };
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    if n < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(c);
    }
    out
}
