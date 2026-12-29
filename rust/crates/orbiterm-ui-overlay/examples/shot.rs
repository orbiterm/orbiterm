//! Draws the overlay screens to a PNG without showing a window:
//! `shot out.png width height screen theme lang [step …]` — screen: ring, picker, worktree, cleanup, chats, empty, drawn, danger,
//! left, strip, watch. The steps (clicks, keys, pictures in between) are listed where they are done. Run it with ORBITERM_DATA_DIR,
//! HOME, CLAUDE_CONFIG_DIR and CODEX_HOME set to scratch folders: it makes up its own folders, places and processes there.

use gpui::*;
use orbiterm_base::{i18n, proc, themes};
use orbiterm_engine::cleanup::{ChatBrief, ChatCandidate, Cleanup, CleanupHost, Leftover, MemState, RunawayItem, SessionRoot, Tree};
use orbiterm_ui::pages::{self, Frame, Handle};
use orbiterm_ui::{ask, c, em, hub::Hub, layer, mono};
use orbiterm_ui_overlay as ov;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

type Shared = Rc<RefCell<Option<Handle>>>;

struct Stage {
    page: Shared,
    alarm: Entity<ov::Alarm>,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(orbiterm_ui::TEXT));
        div()
            .relative()
            .size_full()
            .bg(c("bg"))
            .text_color(c("txt"))
            .text_size(em(1.0))
            .font_family(mono())
            .child(div().size_full().children(self.page.borrow().as_ref().map(|p| p.view.clone())))
            .child(self.alarm.clone())
            .children(layer::layers(window, cx))
            .children(ask::layer(window, cx))
    }
}

struct Fake(Shared);
impl Frame for Fake {
    fn show_page(&self, _: &str, _: &mut Window, _: &mut App) -> bool {
        false
    }
    fn open_page(&self, page: Handle, _: &mut Window, _: &mut App) {
        *self.0.borrow_mut() = Some(page);
    }
    fn drop_page(&self, _: &str, _: &mut Window, _: &mut App) {
        *self.0.borrow_mut() = None;
    }
    fn front_page(&self, _: &App) -> Option<SharedString> {
        self.0.borrow().as_ref().map(|_| "cleanup".into())
    }
    fn open_chat(&self, _: &str, _: &mut Window, _: &mut App) {}
    fn open_terminal(&self, _: &Path, _: Option<Vec<String>>, _: &mut Window, _: &mut App) {}
    fn front_dir(&self, _: &App) -> PathBuf {
        PathBuf::from(std::env::var("HOME").unwrap_or_default())
    }
    fn open_file(&self, _: &Path, _: &mut Window, _: &mut App) {}
}

/// What the screens are drawn from: programs of this example's own, and nothing else on the computer.
#[derive(Default)]
struct Engine {
    left: Vec<Leftover>,
    chats: Vec<ChatCandidate>,
    roots: Vec<SessionRoot>,
}

impl CleanupHost for Engine {
    fn session_roots(&self, _: &[i32]) -> Vec<SessionRoot> {
        self.roots.iter().chain(TABS.lock().iter()).cloned().collect()
    }
    fn ai_pids(&self) -> Vec<i32> {
        self.chats.iter().filter_map(|c| c.brief.pid).collect()
    }
    fn publish_trees(&self, _: HashMap<i32, Tree>) {}
    fn leftovers(&self) -> Vec<Leftover> {
        self.left.clone()
    }
    fn runaways(&self) -> Vec<RunawayItem> {
        Vec::new()
    }
    fn own_leftover(&self, pid: i32) -> bool {
        self.left.iter().any(|l| l.pid == pid)
    }
    fn chats(&self) -> Vec<ChatCandidate> {
        self.chats.clone()
    }
    fn live_briefs(&self) -> Vec<ChatBrief> {
        self.chats.iter().map(|c| c.brief.clone()).collect()
    }
    fn brief(&self, sid: &str) -> Option<ChatBrief> {
        self.chats.iter().map(|c| c.brief.clone()).find(|b| b.id == sid)
    }
    fn end_chat(&self, sid: &str) -> orbiterm_engine::cleanup::EndChat {
        let root = self.chats.iter().zip(&self.roots).find(|(c, _)| c.brief.id == sid).map(|(_, r)| r.clone());
        eprintln!("end chat: {sid}");
        root.map_or(orbiterm_engine::cleanup::EndChat::NoWindow, |r| {
            proc::end_tree(r.pid, r.started, Duration::from_secs(1));
            orbiterm_engine::cleanup::EndChat::Ended
        })
    }
    fn memory(&self) -> MemState {
        let g = 1u64 << 30;
        MemState { ram: 16 * g, used: 13 * g, free: 3 * g, swap: 5 * g, level: 2, pressure: "low".into(), appc: 12 * g, wired: Some(2 * g) }
    }
    fn push(&self, name: &str, json: String) {
        if name == "cleanupStep" {
            eprintln!("step: {json}");
        }
        ov::push(name, &json);
    }
}

struct App_ {
    cleanup: Option<Arc<Cleanup>>,
}

impl ov::Host for App_ {
    fn cleanup(&self) -> Option<Arc<Cleanup>> {
        self.cleanup.clone()
    }
    fn worktrees(&self) -> bool {
        true
    }
    fn new_terminal(&self, dir: &str, account: Option<&str>, told: bool, _: &mut Window, _: &mut App) {
        eprintln!("new terminal: {dir} account={account:?} told={told}");
    }
    fn new_worktree(&self, dir: &str, account: Option<&str>, _: &mut Window, _: &mut App) {
        eprintln!("new worktree: {dir} account={account:?}");
    }
    fn recent_folders(&self, _: usize, _: &App) -> Vec<(String, f64)> {
        let home = std::env::var("HOME").unwrap_or_default();
        let now = orbiterm_base::now_ms();
        vec![(format!("{home}/Documents/Repos/orbiterm"), now - 600e3), (format!("{home}/Documents/Repos/website"), now - 7.0 * 3600e3)]
    }
}

/// Folders, a repo and a few saved slices, all inside the scratch home.
fn seed() {
    let home = std::env::var("HOME").expect("HOME");
    if std::path::Path::new(&format!("{home}/Documents/Repos")).exists() {
        return; // As an earlier run left it.
    }
    for d in ["Documents/Repos/orbiterm", "Documents/Repos/website", "Documents/Repos/notes", "Documents/Repos/.hidden-tool", "Desktop", "Downloads"] {
        let _ = std::fs::create_dir_all(format!("{home}/{d}"));
    }
    let git = |args: &[&str]| {
        let _ = std::process::Command::new("git").args(args).current_dir(format!("{home}/Documents/Repos/orbiterm")).env("GIT_AUTHOR_NAME", "x").env("GIT_AUTHOR_EMAIL", "x@x").env("GIT_COMMITTER_NAME", "x").env("GIT_COMMITTER_EMAIL", "x@x").output();
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "first"]);
    let _ = std::fs::create_dir_all(format!("{home}/.claude/projects/-{}", format!("{home}/Documents/Repos/website").trim_start_matches('/').replace(|c: char| !c.is_ascii_alphanumeric(), "-")));
    for (i, d) in ["Documents/Repos/orbiterm", "Documents/Repos/website", "Documents/Repos/notes"].iter().enumerate() {
        let _ = ov::slots::save(ov::slots::Set::Ring, i, Some(ov::slots::Slot::new(&format!("{home}/{d}"))));
    }
    for (i, d) in ["Documents/Repos/orbiterm", "Documents/Repos/website", "Desktop", "Downloads", "Documents/Repos/notes"].iter().enumerate() {
        let _ = ov::slots::save(ov::slots::Set::Around, i, Some(ov::slots::Slot::new(&format!("{home}/{d}"))));
    }
}

fn started(pid: i32) -> u64 {
    proc::info(pid).map_or(0, |i| i.started)
}

/// A program of ours that nobody owns: `sleep`, started from a shell that is gone.
fn orphan() -> Leftover {
    let out = std::process::Command::new("sh").args(["-c", "nohup sleep 900 >/dev/null 2>&1 & echo $!"]).output().expect("sh");
    let pid = String::from_utf8_lossy(&out.stdout).trim().parse().expect("its pid");
    std::thread::sleep(Duration::from_millis(300));
    Leftover { pid, cwd: std::env::var("HOME").unwrap_or_default() + "/Documents/Repos/website", started: (started(pid) / 1000) as f64 }
}

/// Three chats that are only shells with a `sleep` for their AI: one idle for hours, one at work, one that waits.
fn chats() -> Engine {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut e = Engine { left: vec![orphan()], ..Default::default() };
    for (i, (status, title, ai, name)) in [("idle", "Landing page copy", "claude", "Claude"), ("busy", "Fix the login test", "codex", "Codex"), ("waiting", "Rename the images", "agy", "Antigravity")].into_iter().enumerate() {
        let shell = std::process::Command::new("sh").args(["-c", "sleep 901 & wait"]).current_dir(format!("{home}/Documents/Repos/website")).spawn().expect("sh").id() as i32;
        std::thread::sleep(Duration::from_millis(200));
        let brief = ChatBrief { id: format!("chat-{i}"), status: status.into(), status_since: orbiterm_base::now_ms() - 5.0 * 3600e3, pid: proc::children(shell).first().copied(), cwd: format!("{home}/Documents/Repos/website"), display_name: name.into() };
        e.chats.push(ChatCandidate { brief, title: title.into(), ai: ai.into(), ai_name: name.into(), ..Default::default() });
        e.roots.push(SessionRoot { name: format!("shot-{i}"), pid: shell, started: started(shell) });
    }
    e
}

/// The terminals `tab` opened: shells of this example's own.
static TABS: parking_lot::Mutex<Vec<SessionRoot>> = parking_lot::Mutex::new(Vec::new());

/// What `leave` and `tab` started: pid and start.
static LEFT: parking_lot::Mutex<Vec<(i32, u64)>> = parking_lot::Mutex::new(Vec::new());

/// A program whose terminal is gone, as a closed tab leaves one: the shell that led its session has ended. `session`: the Orbiterm
/// session it says it ran in.
fn leave(run: &str, session: Option<&str>) -> i32 {
    let out = shell(&format!("{run} >/dev/null 2>&1 & echo $!"), session).output().expect("sh");
    let pid = String::from_utf8_lossy(&out.stdout).trim().parse().expect("its pid");
    LEFT.lock().push((pid, started(pid)));
    pid
}

/// A shell that leads a session of its own, as each terminal's does.
fn shell(run: &str, session: Option<&str>) -> std::process::Command {
    let mut sh = std::process::Command::new("sh");
    sh.args(["-c", run]).env_remove("ORBITERM_SESSION").env_remove("STY");
    if let Some(s) = session {
        sh.env("ORBITERM_SESSION", s);
    }
    #[cfg(target_os = "macos")]
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut sh, || {
            libc::setsid();
            Ok(())
        });
    }
    sh
}

/// Ends what this example started.
fn tidy(e: &Engine) {
    for (pid, at) in e.roots.iter().map(|r| (r.pid, r.started)).chain(e.left.iter().map(|l| (l.pid, started(l.pid)))).chain(LEFT.lock().iter().copied()) {
        if (at / 1000) as f64 == (started(pid) / 1000) as f64 && at > 0 {
            proc::end_tree(pid, at, Duration::from_millis(500));
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, w, h, screen, theme, lang, rest @ ..] = &args[..] else { panic!("shot out.png width height screen theme lang [step ...]") };
    let (out, screen, theme, lang) = (out.clone(), screen.clone(), theme.clone(), lang.clone());
    let (ww, hh) = (w.parse().unwrap_or(1240.0), h.parse().unwrap_or(780.0));
    let steps: &'static [String] = rest.to_vec().leak();
    // The alarm's sounds would be heard: this program makes none.
    orbiterm_ui::sound::set_quiet(true);
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        Hub::init(true, cx);
        orbiterm_ui::init(cx);
        seed();
        i18n::set(&lang);
        themes::choose(&theme);
        let engine = Arc::new(match screen.as_str() {
            "cleanup" | "left" => Engine { left: vec![orphan()], ..Default::default() },
            "chats" => chats(),
            _ => Engine::default(),
        });
        let cleanup = Arc::new(Cleanup::new(engine.clone()));
        cleanup.round(proc::snapshot(), true);
        // "drawn": the page with what the steps push to it.
        ov::set_host(Rc::new(App_ { cleanup: (screen != "drawn").then(|| cleanup.clone()) }), cx);
        let shared: Shared = Rc::new(RefCell::new(None));
        pages::set_frame(Rc::new(Fake(shared.clone())), cx);
        // "watch": the real rounds, over this program's own list.
        let found = Arc::new(parking_lot::Mutex::new(ov::watch::Found::default()));
        let watch = (screen == "watch").then(|| ov::Watch::start(Some(cleanup.clone()), found.clone(), |_| false, cx));
        let alarm = watch.as_ref().map_or_else(|| cx.new(|_| ov::Alarm::default()), |w| w.view());
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(Bounds { origin: point(px(0.0), px(0.0)), size: size(px(ww), px(hh)) })), ..Default::default() };
        let stage = Stage { page: shared.clone(), alarm: alarm.clone() };
        let window = cx.open_window(options, move |window, cx| cx.new(|cx| gpui_base::Root::new(cx.new(|_| stage), window, cx))).expect("window");
        let window: AnyWindowHandle = window.into();
        cx.spawn(async move |cx| {
            let _watch = watch;
            let frames = |cx: &mut AsyncApp, n: usize| {
                let cx = cx.clone();
                async move {
                    for _ in 0..n {
                        cx.background_executor().timer(Duration::from_millis(100)).await;
                        let _ = window.update(&mut cx.clone(), |_, window, cx| window.draw(cx).clear(cx));
                    }
                }
            };
            let picture = |cx: &mut AsyncApp, to: &str| {
                let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
                image.save(to).expect("png");
            };
            frames(cx, 3).await;
            let _ = window.update(cx, |_, window, cx| match screen.as_str() {
                "ring" => ov::open_ring(point(px(ww / 2.0), px(hh / 2.0 - 20.0)), window, cx),
                "picker" => ov::open_picker(ov::Options::default(), window, cx),
                "worktree" => ov::open_picker(ov::Options { worktree: true }, window, cx),
                "cleanup" | "chats" | "empty" | "drawn" => ov::open_cleanup(window, cx),
                "danger" | "left" | "strip" => {
                    alarm.update(cx, |a, cx| match screen.as_str() {
                        "danger" => {
                            let item = orbiterm_engine::runaways::Item { pid: 4242, name: "node".into(), cmd: "node ./scripts/watch.js --poll --all".into(), cpu: 187.0, since: orbiterm_base::now_ms() - 380e3, started: 1.0, cpu_time: 400.0 };
                            a.set_runaways(vec![item], cx);
                            a.open_runaways(cx);
                        }
                        "left" => {
                            let l = &engine.left[0];
                            a.open_left(orbiterm_engine::runaways::Left { pid: l.pid, started: l.started, args: vec!["sleep".into(), "900".into()], cwd: l.cwd.clone() }, cx);
                        }
                        _ => a.set_strip(false, 5.0 * 1073741824.0, 2.4 * 1073741824.0, cx),
                    });
                }
                _ => {}
            });
            // Steps: `x,y` a click, `quick:x,y` (a click, and on at once), `double:x,y`, `right:x,y`, `move:x,y`, `key:cmd-enter`, `type:words`, `wait:ms`, `shot:file.png`, `push:name:file.json`, `close`
            // (the page's tab), `open` (it again), `open:ring`, `open:picker`, `found` (says what the watch rounds
            // found), `leave` or `leave:atl-x` (a program whose terminal is gone), `burn` (one that burns a core), `look` (a round now),
            // `tab` (a terminal with a program in it), `shut` (closes it).
            for step in steps.iter().map(String::as_str) {
                let (kind, arg) = step.split_once(':').unwrap_or(if step.contains(',') { ("click", step) } else { (step, "") });
                let at = arg.split_once(',').and_then(|(x, y)| Some(point(px(x.parse::<f32>().ok()?), px(y.parse::<f32>().ok()?))));
                let send = |cx: &mut AsyncApp, ev: PlatformInput| {
                    let _ = window.update(cx, |_, window, cx| window.dispatch_event(ev, cx));
                };
                let mut rest = 4;
                match (kind, at) {
                    ("key", _) => {
                        let keystroke = Keystroke::parse(arg).expect("key");
                        send(cx, PlatformInput::KeyDown(KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false }));
                        send(cx, PlatformInput::KeyUp(KeyUpEvent { keystroke }));
                    }
                    ("type", _) => {
                        for ch in arg.chars() {
                            let keystroke = Keystroke { key: ch.to_string(), key_char: Some(ch.to_string()), ..Default::default() };
                            let _ = window.update(cx, |_, window, cx| window.dispatch_keystroke(keystroke, cx));
                        }
                    }
                    ("held", _) => {
                        let keystroke = Keystroke::parse(arg).expect("key");
                        send(cx, PlatformInput::KeyDown(KeyDownEvent { keystroke: keystroke.clone(), is_held: true, prefer_character_input: false }));
                        send(cx, PlatformInput::KeyUp(KeyUpEvent { keystroke }));
                    }
                    ("click" | "quick" | "double" | "right" | "move", Some(position)) => {
                        rest = if kind == "quick" { 1 } else { 4 };
                        let modifiers = Modifiers::default();
                        send(cx, PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }));
                        frames(cx, 1).await;
                        if kind != "move" {
                            let button = if kind == "right" { MouseButton::Right } else { MouseButton::Left };
                            for click_count in 1..=if kind == "double" { 2 } else { 1 } {
                                send(cx, PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count, first_mouse: false }));
                                send(cx, PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count }));
                            }
                        }
                    }
                    ("wait", _) => {
                        rest = 1;
                        cx.background_executor().timer(Duration::from_millis(arg.parse().expect("ms"))).await;
                    }
                    ("shot", _) => {
                        rest = 0;
                        picture(cx, arg);
                    }
                    ("push", _) => {
                        let (name, file) = arg.split_once(':').expect("push:name:file");
                        ov::push(name, &std::fs::read_to_string(file).expect("json"));
                    }
                    ("close", _) => {
                        // As the app's tab does.
                        let page = shared.borrow().clone();
                        let _ = window.update(cx, |_, window, cx| {
                            if page.is_some_and(|p| p.may_close(window, cx)) {
                                pages::close("cleanup", window, cx);
                            }
                        });
                    }
                    ("open", _) => {
                        let _ = window.update(cx, |_, window, cx| match arg {
                            "ring" => ov::open_ring(point(px(ww / 2.0), px(hh / 2.0 - 20.0)), window, cx),
                            "picker" => ov::open_picker(ov::Options::default(), window, cx),
                            _ => ov::open_cleanup(window, cx),
                        });
                    }
                    ("tab", _) => {
                        let mut sh = shell("sleep 900 & wait", None).spawn().expect("sh");
                        let pid = sh.id() as i32;
                        std::thread::spawn(move || sh.wait());
                        cx.background_executor().timer(Duration::from_millis(300)).await;
                        LEFT.lock().extend([pid].into_iter().chain(proc::children(pid)).map(|p| (p, started(p))));
                        TABS.lock().push(SessionRoot { name: "shot-tab".into(), pid, started: started(pid) });
                        eprintln!("a tab: {pid}, in it {:?}", proc::children(pid));
                    }
                    ("shut", _) => {
                        // Only its shell goes; the `sleep` in it stays, as when a tab is closed.
                        if let Some(tab) = TABS.lock().pop() {
                            let _ = std::process::Command::new("kill").args(["-9", &tab.pid.to_string()]).status();
                        }
                    }
                    ("look", _) => ov::watch::look_now(),
                    ("leave", _) => {
                        let pid = leave("node -e 'setTimeout(() => {}, 9e5)'", (!arg.is_empty()).then_some(arg));
                        eprintln!("left behind: {pid} {arg}");
                    }
                    ("burn", _) => {
                        // Two busy loops, one inside the other, looked at three times; the clock is told that two minutes went by.
                        let pid = leave("nice -n 19 node -e 'require(\"child_process\").spawn(process.execPath, [\"-e\", \"for (;;);\"]); for (;;);'", None);
                        let mut r = orbiterm_engine::runaways::Runaways::new(orbiterm_model::session::prefix());
                        for later in [0.0, 1e3, 125e3] {
                            cx.background_executor().timer(Duration::from_millis(1500)).await;
                            let mut snap = proc::snapshot();
                            snap.wall += later;
                            r.sample(&snap, &|_| false);
                            eprintln!("burning {pid}, {:.2} s so far: {:?}", snap.infos.get(&pid).map_or(0.0, |i| i.cpu_time as f64 / 1e9), r.found.iter().find(|i| i.pid == pid).map(|i| (&i.name, i.cpu)));
                        }
                        r.found.retain(|i| i.pid == pid);
                        alarm.update(cx, |a, cx| {
                            a.set_runaways(r.found, cx);
                            a.open_runaways(cx);
                        });
                    }
                    ("found", _) => {
                        let f = found.lock();
                        let mine: Vec<_> = f.left.iter().filter(|l| LEFT.lock().iter().any(|(p, _)| *p == l.pid)).map(|l| (l.pid, &l.args)).collect();
                        eprintln!("left, of those started here: {mine:?}");
                        eprintln!("found: {} runaways {:?}, {} left, pressure {}", f.runaways.len(), f.runaways.iter().map(|r| (r.pid, &r.name, r.cpu)).collect::<Vec<_>>(), f.left.len(), f.memory.pressure(orbiterm_engine::cleanup::swap_gb() as u64));
                    }
                    _ => panic!("what is {step}?"),
                }
                frames(cx, rest).await;
            }
            if steps.is_empty() {
                frames(cx, 8).await;
            }
            picture(cx, &out);
            tidy(&engine);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
