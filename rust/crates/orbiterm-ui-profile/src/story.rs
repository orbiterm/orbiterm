//! The season's story on screen: wrapped.js over the whole window, in a web view that is there only while the story is. It stays
//! a page because the server may send a newer story of its own (a page of the API's, in a closed frame inside this one), and
//! because the video and the music play in it on both systems.

use crate::common;
use crate::wrapped;
use gpui::prelude::*;
use gpui::*;
use orbiterm_cloud::client::unb64;
use orbiterm_ui::layer;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{Request, Response, header};
use wry::raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
use wry::{NewWindowResponse, PermissionResponse, Rect, RequestAsyncResponder, WebContext, WebView, WebViewBuilder};

/// The page's address (on Windows WebView2 takes our scheme as a host).
const HOST: &str = if cfg!(windows) { "http://orbiterm.localhost/host.html" } else { "orbiterm://web/host.html" };
/// The story's own files, in the app's web folder.
const FILES: [(&str, &str); 5] = [
    ("wrapped.js", "text/javascript; charset=utf-8"),
    ("wrapped.css", "text/css; charset=utf-8"),
    ("orbited-music.js", "text/javascript; charset=utf-8"),
    ("themes/fonts/Geist-Variable.woff2", "font/woff2"),
    ("themes/fonts/GeistMono-SemiBold.woff2", "font/woff2"),
];
/// Where a story of the server's may come from (wrapped.js `STORY_ORIGINS`).
const ORIGINS: [&str; 4] = ["https://api.orbiterm.dev", "https://api-staging.orbiterm.dev", "http://127.0.0.1:4800", "http://localhost:4800"];
/// The video goes to the page in pieces of this size.
const PIECE: u64 = 2 << 20;
/// A shared picture is the largest thing the page sends.
const MESSAGE_MAX: usize = 13 << 20;

pub fn story_allowed(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| ORIGINS.contains(&u.origin().ascii_serialization().as_str()) && u.path() == "/orbited/story/play.html")
}

/// Whether the story can be shown: always on the Mac, on Windows only with the WebView2 runtime.
pub fn available() -> bool {
    cfg!(not(windows)) || wry::webview_version().is_ok()
}

/// The folder of the pages' files, as the page loader finds it: beside the program, or the source tree's.
fn web_folder() -> PathBuf {
    if let Some(dir) = std::env::var_os("ORBITERM_WEB_DIR").filter(|d| !d.is_empty()) {
        return dir.into();
    }
    let near = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(if cfg!(target_os = "macos") { "../Resources/web" } else { "web" })));
    near.filter(|d| d.join(FILES[0].0).is_file()).unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mac/Resources/web").into())
}

/// The window the page goes into: only its handle, so the page can be made outside of the window's own update.
struct Parent(RawWindowHandle);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: the sheet that makes the page lives in this window.
        Ok(unsafe { WindowHandle::borrow_raw(self.0) })
    }
}

fn whole(size: Size<Pixels>) -> Rect {
    let n = |p: Pixels| f64::from(p).max(1.0);
    Rect { position: LogicalPosition::new(0.0, 0.0).into(), size: LogicalSize::new(n(size.width), n(size.height)).into() }
}

/// What the story plays: the server's answer as it came, and the video that is here.
pub struct Given {
    pub season: String,
    pub name: String,
    pub wrapped: Value,
    pub film: Option<Film>,
}

#[derive(Clone)]
pub struct Film {
    pub sha: String,
    pub version: i64,
    pub path: PathBuf,
    pub poster: PathBuf,
}

enum Said {
    Page(Value),
    /// The page's process ended; only the Mac tells.
    #[cfg_attr(windows, allow(dead_code))]
    Gone,
}

/// A file the page asks for, and where the answer goes.
type Asked = (Request<Vec<u8>>, RequestAsyncResponder);

struct Page {
    view: WebView,
    /// Outlives the view, as wry asks.
    _context: WebContext,
}

pub struct Story {
    given: Given,
    page: Option<Page>,
    size: Size<Pixels>,
    focus: FocusHandle,
    _making: Task<()>,
    _serving: Task<()>,
}

impl Story {
    pub fn new(given: Given, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (tx, rx) = async_channel::unbounded();
        let (parent, size) = (HasWindowHandle::window_handle(window).ok().map(|h| Parent(h.as_raw())), window.viewport_size());
        let seed = json!({
            "wrapped": given.wrapped,
            "film": given.film.as_ref().map(|f| json!({ "state": "ready", "src": format!("/{}.mp4", f.sha), "version": f.version })),
        });
        let (asks, asked) = async_channel::unbounded::<Asked>();
        let film = given.film.clone();
        // The files are read off the window's thread, the answers given on it, as the view is its own.
        let serving = cx.spawn(async move |_, cx| {
            while let Ok((request, answer)) = asked.recv().await {
                let film = film.clone();
                let reply = cx.background_spawn(async move { serve(&request, film.as_ref()).unwrap_or_else(nothing) });
                cx.spawn(async move |_| answer.respond(reply.await)).detach();
            }
        });
        // Made between two updates of the app, never in one: on Windows it runs the message loop.
        let making = cx.spawn_in(window, async move |this, cx| {
            let made = parent.ok_or_else(|| "no window".to_owned()).and_then(|p| make(&p, &seed, asks, size, tx).map_err(|e| e.to_string()));
            match made {
                Ok(page) => {
                    let _ = page.view.focus();
                    let _ = this.update(cx, |me, cx| {
                        me.page = Some(page);
                        // The window may have changed its size meanwhile.
                        me.size = Size::default();
                        cx.notify();
                    });
                }
                Err(e) => {
                    tracing::error!("the story's web view: {e}");
                    let _ = this.update_in(cx, |me, window, cx| me.close(window, cx));
                    return;
                }
            }
            while let Ok(said) = rx.recv().await {
                if this.update_in(cx, |me, window, cx| me.take(said, window, cx)).is_err() {
                    break;
                }
            }
        });
        Story { given, page: None, size, focus: cx.focus_handle(), _making: making, _serving: serving }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.page.take() {
            // Else the keyboard would stay with a view that is gone.
            let _ = page.view.focus_parent();
        }
        layer::close_view(cx.entity_id(), window, cx);
        wrapped::closed(cx);
    }

    fn take(&mut self, said: Said, window: &mut Window, cx: &mut Context<Self>) {
        let Said::Page(m) = said else {
            tracing::warn!("the story's page ended by itself");
            return self.close(window, cx);
        };
        match common::s(&m, "type").as_str() {
            "close" => self.close(window, cx),
            "watched" => wrapped::watched(cx),
            "ask" => self.answer(common::int(&m, "id"), &m["body"], cx),
            "log" => tracing::warn!("story: {}", common::s(&m, "text")),
            _ => {}
        }
    }

    /// The native calls of wrapped.js: the picture of a card, the video, its poster.
    fn answer(&mut self, id: i64, body: &Value, cx: &mut Context<Self>) {
        let of = |name: &str, ext: &str| orbiterm_cloud::orbited::save_name(&self.given.season, name, ext);
        let task: Task<bool> = match (common::s(body, "type").as_str(), common::s(body, "action").as_str(), common::s(body, "op").as_str()) {
            ("shareImage", action, _) => {
                let (png, name) = (common::s(body, "png"), common::s(body, "name"));
                match unb64(&png).filter(|b| b.starts_with(b"\x89PNG")) {
                    Some(png) if action == "copy" => {
                        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, png)));
                        Task::ready(true)
                    }
                    Some(png) if action == "save" && plain(&name) => save(name, move || Ok(std::io::Cursor::new(png)), cx),
                    _ => Task::ready(false),
                }
            }
            ("orbited", _, "save") => match &self.given.film {
                Some(film) => {
                    let path = film.path.clone();
                    save(of(&self.given.name, "mp4"), move || std::fs::File::open(path), cx)
                }
                None => Task::ready(false),
            },
            ("orbited", _, "savePoster") => match &self.given.film {
                Some(film) => {
                    let (name, path) = (of(&self.given.name, "png"), film.poster.clone());
                    let url = common::opt(&self.given.wrapped["video"], "posterUrl").unwrap_or_default();
                    // Kept beside the video; fetched now when it wasn't.
                    let here = orbiterm_ui::online::ask(cx, {
                        let path = path.clone();
                        move |c| Ok(path.is_file() || wrapped::fetch_poster(c, &url, &path))
                    });
                    cx.spawn(async move |_, cx| {
                        if !here.await.unwrap_or(false) {
                            return false;
                        }
                        cx.update(|cx| save(name, move || std::fs::File::open(path), cx)).await
                    })
                }
                None => Task::ready(false),
            },
            _ => Task::ready(false),
        };
        cx.spawn(async move |this, cx| {
            let ok = task.await;
            let _ = this.update(cx, |me, _| {
                if let Some(page) = &me.page {
                    let _ = page.view.evaluate_script(&format!("__answer({id}, {})", json!({ "ok": ok })));
                }
            });
        })
        .detach();
    }
}

/// A name the app itself would give a picture.
fn plain(name: &str) -> bool {
    name.len() <= 84 && name.strip_suffix(".png").is_some_and(|stem| !stem.is_empty() && !stem.starts_with('.') && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b"._ -".contains(&b)))
}

fn save<R: Read>(name: String, from: impl FnOnce() -> std::io::Result<R> + Send + 'static, cx: &App) -> Task<bool> {
    cx.background_spawn(async move {
        match from().and_then(|r| common::to_downloads(&name, r)) {
            Ok(_) => true,
            Err(e) => {
                tracing::warn!("{name} could not be saved: {e}");
                false
            }
        }
    })
}

fn make(parent: &Parent, seed: &Value, asks: async_channel::Sender<Asked>, size: Size<Pixels>, said: async_channel::Sender<Said>) -> Result<Page, wry::Error> {
    // WebView2 writes next to the program unless told otherwise. A folder of its own: views that share one must be made alike.
    let mut context = WebContext::new(cfg!(windows).then(|| orbiterm_base::paths::data().join("webview2-orbited")));
    let gone = said.clone();
    let b = WebViewBuilder::new_with_web_context(&mut context)
        .with_initialization_script(format!("window.__orbited = {seed};"))
        .with_asynchronous_custom_protocol("orbiterm".into(), move |_, request, answer| drop(asks.try_send((request, answer))))
        .with_ipc_handler(move |request| {
            // Only this page speaks here, not the story in its frame.
            if *request.uri() != HOST || request.body().len() > MESSAGE_MAX {
                return;
            }
            if let Ok(m) = serde_json::from_str(request.body()) {
                let _ = said.try_send(Said::Page(m));
            }
        })
        .with_navigation_handler(|url| url == HOST || story_allowed(&url))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_url(HOST)
        .with_incognito(true)
        .with_background_color((5, 4, 9, 255))
        // The click that opened it was in the app, not in the page.
        .with_autoplay(true)
        .with_focused(false)
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_bounds(whole(size));
    #[cfg(target_os = "macos")]
    let b = {
        use wry::WebViewBuilderExtDarwin;
        b.with_on_web_content_process_terminate_handler(move || {
            let _ = gone.try_send(Said::Gone);
        })
    };
    #[cfg(windows)]
    let b = {
        use wry::WebViewBuilderExtWindows;
        drop(gone);
        b.with_browser_accelerator_keys(false).with_default_context_menus(false)
    };
    Ok(Page { view: b.build_as_child(parent)?, _context: context })
}

type Reply = Response<Cow<'static, [u8]>>;

fn nothing() -> Reply {
    let mut r = Reply::default();
    *r.status_mut() = wry::http::StatusCode::NOT_FOUND;
    r
}

fn serve(request: &Request<Vec<u8>>, film: Option<&Film>) -> Option<Reply> {
    let path = request.uri().path().trim_start_matches('/');
    let answer = Response::builder().header(header::CACHE_CONTROL, "no-store").header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    if path == "host.html" {
        let policy = format!(
            "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self'; \
             media-src 'self' data: blob:; connect-src 'self' data: blob:; frame-src {}; base-uri 'none'; form-action 'none'; object-src 'none'",
            ORIGINS.join(" ")
        );
        let html = include_bytes!("../assets/orbited/host.html");
        return answer.header(header::CONTENT_TYPE, "text/html; charset=utf-8").header(header::CONTENT_SECURITY_POLICY, policy).body(Cow::Borrowed(&html[..])).ok();
    }
    if path == "host.js" {
        let js = include_bytes!("../assets/orbited/host.js");
        return answer.header(header::CONTENT_TYPE, FILES[0].1).body(Cow::Borrowed(&js[..])).ok();
    }
    if let Some(film) = film.filter(|f| path.strip_suffix(".mp4") == Some(&f.sha)) {
        return play(request, &film.path);
    }
    let (name, kind) = FILES.iter().find(|f| f.0 == path)?;
    let bytes = std::fs::read(web_folder().join(name)).ok()?;
    answer.header(header::CONTENT_TYPE, *kind).body(Cow::Owned(bytes)).ok()
}

/// The video, in ranges: the system's player asks for its first bytes, then for what it needs.
fn play(request: &Request<Vec<u8>>, path: &Path) -> Option<Reply> {
    let mut file = std::fs::File::open(path).ok()?;
    let total = file.metadata().ok()?.len();
    let answer = Response::builder().header(header::CONTENT_TYPE, "video/mp4").header(header::ACCEPT_RANGES, "bytes").header(header::CACHE_CONTROL, "no-store");
    let Some(asked) = request.headers().get(header::RANGE) else {
        let mut all = Vec::new();
        file.read_to_end(&mut all).ok()?;
        return answer.body(Cow::Owned(all)).ok();
    };
    let Some((from, to)) = asked.to_str().ok().and_then(|r| range(r, total)) else {
        return answer.status(416).header(header::CONTENT_RANGE, format!("bytes */{total}")).body(Cow::Borrowed(&[][..])).ok();
    };
    let to = to.min(from + PIECE - 1);
    let mut part = vec![0; (to - from + 1) as usize];
    file.seek(SeekFrom::Start(from)).ok()?;
    file.read_exact(&mut part).ok()?;
    answer.status(206).header(header::CONTENT_RANGE, format!("bytes {from}-{to}/{total}")).body(Cow::Owned(part)).ok()
}

/// `bytes=a-b`, `bytes=a-` or `bytes=-n` as the first and the last byte; one range only.
fn range(asked: &str, total: u64) -> Option<(u64, u64)> {
    let (a, b) = asked.trim().strip_prefix("bytes=")?.split_once('-')?;
    let last = total.checked_sub(1)?;
    let (from, to) = match (a.trim(), b.trim()) {
        ("", n) => (total.saturating_sub(n.parse().ok()?), last),
        (a, "") => (a.parse().ok()?, last),
        (a, b) => (a.parse().ok()?, b.parse::<u64>().ok()?.min(last)),
    };
    (from <= to).then_some((from, to))
}

impl Focusable for Story {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Story {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = window.viewport_size();
        if let (Some(page), true) = (&self.page, self.size != now) {
            self.size = now;
            let _ = page.view.set_bounds(whole(now));
        }
        // Until the page is there Esc is this view's.
        div().id("story").track_focus(&self.focus).size_full().bg(rgb(0x050409)).on_key_down(cx.listener(|me, ev: &KeyDownEvent, window, cx| {
            if ev.keystroke.key == "escape" {
                cx.stop_propagation();
                me.close(window, cx);
            }
        }))
    }
}
