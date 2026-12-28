//! A web view inside a window: WKWebView on the Mac, WebView2 on Windows (through `wry`, which is only the glue: no window
//! library of its own). The page's files are served from the app's resource folder by one scheme of ours that never leaves
//! that folder, and the page may load nothing from the network. Links and new windows go to the browser, never into the view.

use serde_json::Value;
use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{Method, Request, Response, StatusCode};
use wry::raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
use wry::{NewWindowResponse, PermissionResponse, Rect, WebView, WebViewBuilder};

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

/// The window a web view goes into. Only its handle, so a view can be made outside of the window's own update: making one on
/// Windows runs the message loop, which must find nothing of the app borrowed. Whoever makes the view answers for the window
/// being there until then.
#[derive(Clone, Copy)]
pub struct Parent(RawWindowHandle);

impl Parent {
    pub fn of(window: &gpui::Window) -> Option<Parent> {
        HasWindowHandle::window_handle(window).ok().map(|h| Parent(h.as_raw()))
    }

    #[cfg(target_os = "macos")]
    pub fn view(view: std::ptr::NonNull<std::ffi::c_void>) -> Parent {
        Parent(RawWindowHandle::AppKit(wry::raw_window_handle::AppKitWindowHandle::new(view)))
    }

    #[cfg(windows)]
    pub fn window(hwnd: std::num::NonZeroIsize) -> Parent {
        Parent(RawWindowHandle::Win32(wry::raw_window_handle::Win32WindowHandle::new(hwnd)))
    }

    /// The view (Mac) or the window (Windows), as a number.
    pub fn id(&self) -> usize {
        match self.0 {
            #[cfg(target_os = "macos")]
            RawWindowHandle::AppKit(h) => h.ns_view.as_ptr() as usize,
            #[cfg(windows)]
            RawWindowHandle::Win32(h) => h.hwnd.get() as usize,
            _ => 0,
        }
    }
}

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: the window is there (what `Parent` asks of its maker).
        Ok(unsafe { WindowHandle::borrow_raw(self.0) })
    }
}

/// When a page whose process ended by itself comes back: after a second, twice as long each time it ends again soon, up to 20 s.
pub struct Again {
    made: Instant,
    next: Duration,
}

impl Default for Again {
    fn default() -> Again {
        Again { made: Instant::now(), next: Self::FIRST }
    }
}

impl Again {
    const FIRST: Duration = Duration::from_secs(1);
    const LAST: Duration = Duration::from_secs(20);
    /// A page that lived this long was well: the next end is a first one again.
    const HEALTHY: Duration = Duration::from_secs(30);

    /// A page was made now.
    pub fn made(&mut self) {
        self.made = Instant::now();
    }

    /// The page ended: how long to wait before the next.
    pub fn wait(&mut self) -> Duration {
        let wait = if self.made.elapsed() > Self::HEALTHY { Self::FIRST } else { self.next };
        self.next = (wait * 2).min(Self::LAST);
        wait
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
    /// The page's process ended by itself: the view shows nothing any more, the host makes a new one.
    pub on_gone: Box<dyn Fn()>,
    /// The area in the window (`area`).
    pub bounds: Rect,
    /// The page's colour until it paints (RGBA).
    pub background: (u8, u8, u8, u8),
    pub transparent: bool,
    /// Whether media plays without a click first.
    pub autoplay: bool,
    /// Whether a click on the page works while another window has the keyboard.
    pub first_mouse: bool,
    /// Whether the window behind hears the shortcuts pressed while the page has the keyboard (Windows: on the Mac the menu does).
    pub shortcuts: bool,
}

/// A web view. Dropping it ends its page (and its process).
pub struct Web {
    view: WebView,
    /// Outlives the view, as wry asks.
    _context: wry::WebContext,
}

impl Web {
    /// Not inside an update of the app (see `Parent`).
    pub fn new(parent: &Parent, o: Options) -> Result<Web, Failure> {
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
        // WebView2 writes next to the program unless told otherwise, where an installed one may not.
        let mut context = wry::WebContext::new(cfg!(windows).then(|| orbiterm_base::paths::data().join("webview2")));
        let b = WebViewBuilder::new_with_web_context(&mut context)
            .with_initialization_script(o.script)
            .with_custom_protocol(SCHEME.into(), move |_, request| serve(&root, extra.as_ref(), &request))
            .with_ipc_handler(move |request| {
                if request.body().len() > MESSAGE_MAX || !ours(&request.uri().to_string(), entry) {
                    return;
                }
                let body = request.into_body();
                // Only an object with a "type" is a message.
                if let Ok(v @ Value::Object(_)) = serde_json::from_str::<Value>(&body)
                    && v.get("type").is_some_and(Value::is_string) {
                        on_message(v);
                    }
            })
            .with_navigation_handler(move |url| {
                if ours(&url, entry) {
                    return true;
                }
                link(url);
                false
            })
            .with_new_window_req_handler(move |url, _| {
                link_new(url);
                NewWindowResponse::Deny
            })
            // The pages ask for nothing of the sort: a camera, the clipboard, a file to keep.
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_url(page_url(entry))
            .with_incognito(true)
            .with_transparent(o.transparent)
            .with_background_color(o.background)
            .with_autoplay(o.autoplay)
            .with_accept_first_mouse(o.first_mouse)
            // A view that asks for the keyboard brings the whole app to the front on the Mac.
            .with_focused(false)
            .with_devtools(false)
            .with_hotkeys_zoom(false)
            .with_bounds(o.bounds);
        #[cfg(target_os = "macos")]
        let b = {
            use wry::WebViewBuilderExtDarwin;
            b.with_on_web_content_process_terminate_handler(o.on_gone)
        };
        #[cfg(windows)]
        let b = {
            use wry::WebViewBuilderExtWindows;
            b.with_additional_browser_args(BROWSER_ARGS).with_browser_accelerator_keys(false).with_default_context_menus(false)
        };
        let view = b.build_as_child(parent).map_err(failure)?;
        #[cfg(windows)]
        listen(&view, o.on_gone, o.shortcuts.then(|| parent.id()));
        #[cfg(not(windows))]
        let _ = o.shortcuts;
        Ok(Web { view, _context: context })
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

    pub fn set_bounds(&self, bounds: Rect) {
        let _ = self.view.set_bounds(bounds);
    }

    /// The window moved: WebView2 places the page's own small windows (a title's hint) by where it thinks it is.
    pub fn moved(&self) {
        #[cfg(windows)]
        {
            use wry::WebViewExtWindows;
            // SAFETY: a plain call on the view's controller, on the thread it was made on.
            let _ = unsafe { self.view.controller().NotifyParentWindowPositionChanged() };
        }
    }

    /// The page's size, 1.0 is the usual.
    pub fn zoom(&self, scale: f64) {
        let _ = self.view.zoom(scale);
    }
}

fn failure(e: wry::Error) -> Failure {
    #[cfg(windows)]
    if matches!(e, wry::Error::WebView2Error(webview2_com::Error::TaskCanceled)) {
        // The app was told to quit while the view was being made, and that loop took the word: given back.
        // SAFETY: a plain call.
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostQuitMessage(0) };
    }
    Failure::Other(e.to_string())
}

/// The same for both pages: WebView2 refuses a second view of one data folder with other ones. wry's own, and sound without a
/// click first (Viktoria's page; the map makes none).
#[cfg(windows)]
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required";

/// Tells when the page's process ends, and hands the shortcuts pressed in the page to the window (`keys_to`) it is in: the keys
/// of a web view go to its own process.
#[cfg(windows)]
fn listen(view: &WebView, on_gone: Box<dyn Fn()>, keys_to: Option<usize>) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{AcceleratorKeyPressedEventHandler, ProcessFailedEventHandler};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_F1, VK_F24, VK_MENU};
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_SYSKEYDOWN};
    use wry::WebViewExtWindows;
    let gone = ProcessFailedEventHandler::create(Box::new(move |_, args| {
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
        if let Some(args) = args {
            // SAFETY: fills the number.
            unsafe { args.ProcessFailedKind(&mut kind)? };
            // A graphics or helper process comes back by itself.
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                on_gone();
            }
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: calls on the view's own objects, on the thread they were made on; the handlers go with them.
    unsafe {
        if let Err(e) = view.webview().add_ProcessFailed(&gone, &mut token) {
            tracing::warn!("a page's end won't be heard: {e}");
        }
        let Some(hwnd) = keys_to else { return };
        let keys = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let (mut kind, mut key, mut bits) = (COREWEBVIEW2_KEY_EVENT_KIND::default(), 0u32, 0i32);
            args.KeyEventKind(&mut kind)?;
            args.VirtualKey(&mut key)?;
            args.KeyEventLParam(&mut bits)?;
            let message = match kind {
                COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN => WM_KEYDOWN,
                COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN => WM_SYSKEYDOWN,
                _ => return Ok(()),
            };
            let held = |k: u16| GetKeyState(i32::from(k)) < 0;
            let shortcut = held(VK_CONTROL) || held(VK_MENU) || (u32::from(VK_F1)..=u32::from(VK_F24)).contains(&key);
            if shortcut {
                PostMessageW(hwnd as _, message, key as usize, bits as isize);
                args.SetHandled(true)?;
            }
            Ok(())
        }));
        if let Err(e) = view.controller().add_AcceleratorKeyPressed(&keys, &mut token) {
            tracing::warn!("a page's shortcuts won't be heard: {e}");
        }
    }
}

/// From the window's top left, this size in points.
pub fn area(w: f64, h: f64) -> Rect {
    Rect { position: LogicalPosition::new(0.0, 0.0).into(), size: LogicalSize::new(w.max(1.0), h.max(1.0)).into() }
}

/// The same in the screen's pixels.
#[cfg(windows)]
pub fn pixels(w: f64, h: f64) -> Rect {
    use wry::dpi::{PhysicalPosition, PhysicalSize};
    Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(w.max(1.0) as u32, h.max(1.0) as u32).into() }
}

/// The address of a file of the folder.
pub fn page_url(path: &str) -> String {
    if cfg!(windows) { format!("http://{SCHEME}.localhost/{path}") } else { format!("{SCHEME}://web/{path}") }
}

/// Whether an address is the page's own: the only one the view may show, and the only one it listens to.
fn ours(url: &str, entry: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else { return false };
    let scheme_ok = if cfg!(windows) { u.scheme() == "http" } else { u.scheme() == SCHEME };
    scheme_ok && u.host_str().is_some_and(|h| HOSTS.contains(&h)) && u.username().is_empty() && u.password().is_none() && u.path().strip_prefix('/') == Some(entry)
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
    (!text.contains(['\\', '\0', ':'])).then_some(text)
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
