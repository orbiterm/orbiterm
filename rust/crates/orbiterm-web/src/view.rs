//! A web view inside a window: WKWebView on the Mac, WebView2 on Windows (through `wry`, which is only the glue: no window
//! library of its own). The page's files are served from the app's resource folder by one scheme of ours that never leaves
//! that folder, and the page may load nothing from the network. Links and new windows go to the browser, never into the view.

use serde_json::Value;
use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{Method, Request, Response, StatusCode};
use wry::raw_window_handle::HasWindowHandle;
use wry::{NewWindowResponse, Rect, WebView, WebViewBuilder};

/// The scheme the pages are served on.
const SCHEME: &str = "orbiterm";
/// The only host the scheme answers for (on Windows WebView2 makes it `orbiterm.localhost` or `localhost` itself).
const HOSTS: [&str; 3] = ["web", "localhost", "orbiterm.localhost"];
/// The largest message a page may send.
const MESSAGE_MAX: usize = 64 * 1024;

/// Why there is no web view.
#[derive(Debug)]
pub enum Failure {
    /// Windows without the WebView2 runtime.
    NoRuntime,
    Other(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::NoRuntime => f.write_str("WebView2 is not installed"),
            Failure::Other(e) => f.write_str(e),
        }
    }
}

/// Whether web views can be made here: always on the Mac, on Windows only with the WebView2 runtime.
pub fn available() -> bool {
    cfg!(not(windows)) || wry::webview_version().is_ok()
}

/// The folder the pages' files are in: `ORBITERM_WEB_DIR`, else `Contents/Resources/web` of the app bundle (Mac) or `web` next to
/// the program (Windows); a build run from the source tree reads the files of `mac/Resources/web` where they are made.
pub fn resource_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(dir) = std::env::var_os("ORBITERM_WEB_DIR").filter(|d| !d.is_empty()) {
            return PathBuf::from(dir);
        }
        let exe = std::env::current_exe().unwrap_or_default();
        let near = exe.parent().map(|p| if cfg!(target_os = "macos") { p.join("../Resources/web") } else { p.join("web") });
        if let Some(near) = near.filter(|d| d.join("map.html").is_file()) {
            return near;
        }
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mac/Resources/web"))
    })
    .clone()
}

/// Bytes for a path the folder does not have, or None.
pub type Extra = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

/// What a page needs from its host.
pub struct Options {
    pub root: PathBuf,
    /// The page to load, a file of `root`.
    pub entry: &'static str,
    /// Run before the page's own scripts.
    pub script: String,
    /// A message of the page, already a JSON object. Called on the window's thread.
    pub on_message: Box<dyn Fn(Value)>,
    /// A web link the page asked for (a click on a link, `window.open`): the host opens it in the browser.
    pub on_link: Box<dyn Fn(String)>,
    /// A file that is not in the folder: its bytes by path (`/…`), None for any other. Only for what the host holds itself.
    pub extra: Option<Extra>,
    /// The area in the window, in points from its top left.
    pub bounds: (f64, f64, f64, f64),
    /// The page's colour until it paints (RGBA).
    pub background: (u8, u8, u8, u8),
    pub transparent: bool,
    /// Whether media plays without a click first.
    pub autoplay: bool,
    /// Whether a click on the page works while another window has the keyboard.
    pub first_mouse: bool,
}

/// A web view. Dropping it ends its page (and its process).
pub struct Web {
    view: WebView,
}

impl Web {
    pub fn new(parent: &impl HasWindowHandle, o: Options) -> Result<Web, Failure> {
        if !available() {
            return Err(Failure::NoRuntime);
        }
        let root = o.root.canonicalize().map_err(|e| Failure::Other(format!("{}: {e}", o.root.display())))?;
        let extra = o.extra.clone();
        let on_message = o.on_message;
        let on_link = std::rc::Rc::new(o.on_link);
        let link = on_link.clone();
        let link_new = on_link.clone();
        let entry = o.entry;
        let (x, y, w, h) = o.bounds;
        let b = WebViewBuilder::new()
            .with_initialization_script(o.script)
            .with_custom_protocol(SCHEME.into(), move |_, request| serve(&root, extra.as_ref(), &request))
            .with_ipc_handler(move |request| {
                let body = request.into_body();
                if body.len() > MESSAGE_MAX {
                    return;
                }
                // Only an object with a "type" is a message.
                if let Ok(v @ Value::Object(_)) = serde_json::from_str::<Value>(&body)
                    && v.get("type").is_some_and(Value::is_string) {
                        on_message(v);
                    }
            })
            .with_navigation_handler(move |url| {
                if ours(&url) {
                    return true;
                }
                link(url);
                false
            })
            .with_new_window_req_handler(move |url, _| {
                link_new(url);
                NewWindowResponse::Deny
            })
            .with_url(page_url(entry))
            .with_incognito(true)
            .with_transparent(o.transparent)
            .with_background_color(o.background)
            .with_autoplay(o.autoplay)
            .with_accept_first_mouse(o.first_mouse)
            .with_devtools(false)
            .with_hotkeys_zoom(false)
            .with_bounds(rect(x, y, w, h));
        let view = b.build_as_child(parent).map_err(|e| Failure::Other(e.to_string()))?;
        Ok(Web { view })
    }

    /// The page's functions are called with their arguments as JSON (`call`); this runs a script that is entirely ours.
    pub fn run(&self, script: &str) {
        if let Err(e) = self.view.evaluate_script(script) {
            tracing::warn!("a page did not take a script: {e}");
        }
    }

    /// `name(args…)` on the page, once it has `name`. The arguments are values, so nothing in them is ever read as script.
    pub fn call(&self, name: &str, args: &[Value]) {
        let list: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        self.call_json(name, &list.join(","));
    }

    /// The same with arguments that are JSON texts already (what the engine made).
    pub fn call_json(&self, name: &str, json_args: &str) {
        // `name` is one of ours: dotted identifiers only.
        debug_assert!(name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_'));
        let guard = name.rsplit_once('.').map_or(name.to_owned(), |(object, _)| object.to_owned());
        self.run(&format!("if (window.{guard}) window.{name}({json_args});"));
    }

    /// `name(args…)` and what it returns, as JSON text.
    pub fn ask(&self, script: &str, done: impl Fn(String) + Send + 'static) {
        if let Err(e) = self.view.evaluate_script_with_callback(script, done) {
            tracing::warn!("a page did not take a script: {e}");
        }
    }

    pub fn set_bounds(&self, x: f64, y: f64, w: f64, h: f64) {
        let _ = self.view.set_bounds(rect(x, y, w, h));
    }

    pub fn set_visible(&self, visible: bool) {
        let _ = self.view.set_visible(visible);
    }

    /// The page's size, 1.0 is the usual.
    pub fn zoom(&self, scale: f64) {
        let _ = self.view.zoom(scale);
    }

    pub fn reload(&self) {
        if let Err(e) = self.view.reload() {
            tracing::warn!("a page did not reload: {e}");
        }
    }

    pub fn inner(&self) -> &WebView {
        &self.view
    }
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { position: LogicalPosition::new(x, y).into(), size: LogicalSize::new(w.max(1.0), h.max(1.0)).into() }
}

/// The address of a file of the folder.
pub fn page_url(path: &str) -> String {
    if cfg!(windows) { format!("http://{SCHEME}.localhost/{path}") } else { format!("{SCHEME}://web/{path}") }
}

/// Whether an address is one of our pages: what the page may navigate to.
fn ours(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else { return false };
    let scheme_ok = if cfg!(windows) { u.scheme() == "http" } else { u.scheme() == SCHEME };
    scheme_ok && u.host_str().is_some_and(|h| HOSTS.contains(&h)) && u.username().is_empty() && u.password().is_none()
}

fn status(code: u16, why: &str) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(StatusCode::from_u16(code).unwrap_or(StatusCode::NOT_FOUND))
        .header("content-type", "text/plain; charset=utf-8")
        .header("cache-control", "no-store")
        .body(Cow::Owned(why.as_bytes().to_vec()))
        .unwrap_or_default()
}

/// Answers a request of the page: GET of a plain file inside the folder, nothing else.
fn serve(root: &Path, extra: Option<&Extra>, request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let uri = request.uri();
    if request.method() != Method::GET || !uri.host().is_some_and(|h| HOSTS.contains(&h)) {
        return status(404, "no");
    }
    let Some(path) = decode(uri.path()) else { return status(404, "no") };
    if let Some(bytes) = extra.and_then(|f| f(&path)) {
        return file_response("application/octet-stream", bytes);
    }
    let Some(file) = inside(root, &path) else { return status(404, "no") };
    let Some(kind) = mime(&file) else { return status(404, "no") };
    match std::fs::read(&file) {
        Ok(bytes) if kind.starts_with("text/html") => html_response(kind, bytes),
        Ok(bytes) => file_response(kind, bytes),
        Err(_) => status(404, "no"),
    }
}

/// `/a/b.js` as the text it names, or None when it is no plain path: `..`, a drive, a back slash, a NUL, an empty name.
fn decode(path: &str) -> Option<String> {
    let mut out = Vec::with_capacity(path.len());
    let b = path.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    let text = String::from_utf8(out).ok()?;
    if text.contains(['\\', '\0', ':']) {
        return None;
    }
    Some(text)
}

/// The file of `root` that `path` names, if it is one inside it (the name resolved, so a link can't lead out).
fn inside(root: &Path, path: &str) -> Option<PathBuf> {
    let mut file = root.to_path_buf();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        // Nothing hidden, nothing that goes up.
        if part == ".." || part == "." || part.starts_with('.') {
            return None;
        }
        file.push(part);
    }
    if !Path::new(path.trim_start_matches('/')).components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let real = file.canonicalize().ok()?;
    (real.starts_with(root) && real.is_file()).then_some(real)
}

fn mime(file: &Path) -> Option<&'static str> {
    Some(match file.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        _ => return None,
    })
}

/// What a page may load: its own files, data and blob addresses for what it makes itself, nothing from the network. Styles
/// may be inline (the pages set colours on their elements); scripts only the folder's files and the inline ones listed by
/// their hash.
fn policy(inline_scripts: &[String]) -> String {
    let hashes: String = inline_scripts.iter().map(|h| format!(" 'sha256-{h}'")).collect();
    format!(
        "default-src 'none'; script-src 'self'{hashes} 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
         font-src 'self' data:; media-src 'self' blob: data:; connect-src 'self' blob: data:; worker-src 'self' blob:; \
         base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'"
    )
}

fn file_response(kind: &str, bytes: Vec<u8>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", kind)
        .header("content-length", bytes.len())
        .header("cache-control", "no-store")
        .header("x-content-type-options", "nosniff")
        .body(Cow::Owned(bytes))
        .unwrap_or_default()
}

fn html_response(kind: &str, bytes: Vec<u8>) -> Response<Cow<'static, [u8]>> {
    let hashes = inline_script_hashes(&String::from_utf8_lossy(&bytes));
    let mut r = file_response(kind, bytes);
    if let Ok(v) = policy(&hashes).parse() {
        r.headers_mut().insert("content-security-policy", v);
    }
    r
}

/// The SHA-256 (base64) of each `<script>` that has no `src`: what the page's policy lets run.
fn inline_script_hashes(html: &str) -> Vec<String> {
    use base64::Engine as _;
    use sha2::{Digest, Sha256};
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(open) = rest.find("<script") {
        let after = &rest[open..];
        let Some(tag_end) = after.find('>') else { break };
        let tag = &after[..tag_end];
        let Some(close) = after.find("</script>") else { break };
        if !tag.contains("src=") {
            out.push(base64::engine::general_purpose::STANDARD.encode(Sha256::digest(&after.as_bytes()[tag_end + 1..close])));
        }
        rest = &after[close + 9..];
    }
    out
}
