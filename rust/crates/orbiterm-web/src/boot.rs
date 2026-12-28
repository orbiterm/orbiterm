//! What a page is given before its own scripts run: the language's texts, the theme's tokens, and the way to talk to the app.
//! Every value goes in as JSON (`serde_json`), never as text pasted into a script.

use orbiterm_base::{i18n, prefs, themes};
use serde_json::{Map, Value, json};
use std::path::Path;

/// The texts of `namespaces` in the app's language and in English, flat by "namespace.key" (what `i18n.js` reads as
/// `window.__i18n`). The same files as the Swift app's `I18n.swift` reads.
fn texts(root: &Path, code: &str, namespaces: &[&str]) -> Map<String, Value> {
    let mut all = Map::new();
    for ns in namespaces {
        let file = root.join("i18n").join(code).join(format!("{ns}.json"));
        let Ok(bytes) = std::fs::read(&file) else { continue };
        match serde_json::from_slice::<Map<String, Value>>(&bytes) {
            Ok(map) => all.extend(map.into_iter().filter(|(_, v)| v.is_string()).map(|(k, v)| (format!("{ns}.{k}"), v))),
            Err(e) => tracing::error!("{}: {e}", file.display()),
        }
    }
    all
}

/// `window.__i18n = {setting, lang, en, <lang>}`.
fn i18n_seed(root: &Path, namespaces: &[&str]) -> Value {
    let lang = i18n::lang();
    let mut seed = Map::new();
    seed.insert("setting".into(), i18n::setting().into());
    seed.insert("lang".into(), lang.into());
    seed.insert("en".into(), Value::Object(texts(root, "en", namespaces)));
    if lang != "en" {
        seed.insert(lang.into(), Value::Object(texts(root, lang, namespaces)));
    }
    Value::Object(seed)
}

/// The interface's font in Settings, as the pages name it (`ThemeStore.uiFonts`); None is their own monospace.
fn ui_font() -> Option<&'static str> {
    match prefs::string("uiFont")?.as_str() {
        "system" => Some("-apple-system, BlinkMacSystemFont, \"Segoe UI\", system-ui, sans-serif"),
        "rounded" => Some("ui-rounded, \"SF Pro Rounded\", -apple-system, \"Segoe UI\", sans-serif"),
        _ => None,
    }
}

/// The theme as a style sheet: every token on the page's root, above the page's own defaults (`ThemeStore.css`).
pub fn theme_css() -> String {
    let theme = themes::current();
    let tokens: String = theme.tokens.iter().map(|(k, v)| format!("{k}:{v};")).collect();
    let mut css = format!(":root:root{{{tokens}}}");
    if theme.spec.glow {
        css.push_str("body{text-shadow:0 0 1px rgba(255,255,255,0.3),0 0 5px currentColor,0 0 12px rgba(var(--accent-rgb),0.5)}");
    }
    if let Some(font) = ui_font() {
        css.push_str(&format!(":root:root{{--font:{font};--font-sans:{font}}}"));
    }
    css.push_str("html.theme-swap *::before,html.theme-swap *::after{--theme-swap:1}");
    css
}

/// The theme's id, for the page's `themechange`.
pub fn theme_id() -> String {
    themes::current().spec.id.clone()
}

/// The script that runs first in a page: the texts and the page's way to the app, `bridge` naming the message handlers it may
/// call as `webkit.messageHandlers.<name>.postMessage`; then `more`.
pub fn script(root: &Path, namespaces: &[&str], bridge: &[&str], more: &str) -> String {
    format!(
        "(() => {{\n\
         window.__i18n = {seed};\n\
         const real = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.ipc;\n\
         const post = (m) => {{ try {{ (real || window.ipc).postMessage(JSON.stringify(m)); }} catch {{}} }};\n\
         // The pages talk to `webkit.messageHandlers.<name>`, as in the Mac's own web view. Here that is the one channel wry gives.\n\
         const handlers = real ? {{ ipc: real }} : {{}};\n\
         for (const name of {names}) handlers[name] = {{ postMessage: post }};\n\
         // `webkit` is writable but not configurable (WebKit's own): assigned, not defined.\n\
         window.webkit = {{ messageHandlers: handlers }};\n\
         {more}\n\
         }})();",
        seed = i18n_seed(root, namespaces),
        names = json!(bridge),
    )
}

/// The theme in a page that follows it, and `window.__theme(css, id)` for a later one.
pub fn theme() -> String {
    format!(
        "const s = document.createElement('style');\n\
         s.textContent = {css};\n\
         const put = () => document.documentElement.appendChild(s);\n\
         if (document.documentElement) put(); else new MutationObserver((_, o) => {{ if (document.documentElement) {{ o.disconnect(); put(); }} }}).observe(document, {{ childList: true }});\n\
         window.__theme = (css, id) => {{\n\
           s.textContent = css;\n\
           const h = document.documentElement;\n\
           h.classList.add('theme-swap');\n\
           void h.offsetHeight;\n\
           h.classList.remove('theme-swap');\n\
           window.dispatchEvent(new CustomEvent('themechange', {{ detail: {{ id }} }}));\n\
         }};\n",
        css = json!(theme_css()),
    )
}

/// Something a page keeps in its storage, put there before it looks: ours is gone with the page, so the app keeps it.
pub fn stored(key: &str, value: &str) -> String {
    format!("try {{ localStorage.setItem({}, {}); }} catch {{}}\n", json!(key), json!(value))
}
