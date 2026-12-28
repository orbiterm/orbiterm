//! Drives Source Control in a window that is never shown: `git_shot script dir…`, the dirs standing in for open terminals. The
//! script has a command on each line (see `Run::line`); `SIZE`, `THEME`, `LANG_CODE` as they say. Run it with `HOME` and
//! `ORBITERM_DATA_DIR` in a scratch folder.

use gpui::*;
use orbiterm_ui_git as git;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let script = std::fs::read_to_string(args.next().expect("git_shot script dir…")).expect("the script");
    let dirs: Vec<String> = args.collect();
    tracing_subscriber::fmt().with_env_filter("warn").init();
    let (w, h) = std::env::var("SIZE").ok().and_then(|s| s.split_once('x').map(|(a, b)| (a.parse().unwrap_or(1240.0), b.parse().unwrap_or(780.0)))).unwrap_or((1240.0, 780.0));
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        if let Ok(l) = std::env::var("LANG_CODE") {
            orbiterm_base::i18n::set(&l);
        }
        if let Ok(th) = std::env::var("THEME") {
            orbiterm_base::themes::preview(&th);
        }
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::hub::Hub::init(true, cx);
        orbiterm_ui::init(cx);
        git::init(cx);
        git::stand_in(dirs.clone());
        git::set_host(Rc::new(Pretend), cx);
        orbiterm_git::model_source::install();
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let mut page = None;
        let window = cx
            .open_window(options, |window, cx| {
                let view = cx.new(|cx| git::scm::SourceControl::new(git::KEY, window, cx));
                page = Some(view.clone());
                let h = cx.new(|_| Holder(view.into()));
                cx.new(|cx| gpui_base::Root::new(h, window, cx))
            })
            .expect("window");
        let run = Run { window: window.into(), page: page.expect("page") };
        cx.observe(&run.page, |_, _| {
            DRAWN.fetch_add(1, Ordering::Relaxed);
        })
        .detach();
        cx.spawn(async move |cx| {
            // What the sheets do on their threads, told as the app tells it.
            if let Some(events) = orbiterm_git::model_source::events() {
                cx.spawn(async move |cx| {
                    while let Ok(e) = events.recv().await {
                        cx.update(|cx| git::on_ship_event(&e, cx));
                    }
                })
                .detach();
            }
            run.wait(cx, 1200).await;
            for line in script.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                run.line(line, cx).await;
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

static DRAWN: AtomicUsize = AtomicUsize::new(0);

struct Run {
    window: AnyWindowHandle,
    page: Entity<git::scm::SourceControl>,
}

impl Run {
    fn in_window<R>(&self, cx: &mut AsyncApp, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.window.update(cx, |_, window, cx| f(window, cx)).expect("window")
    }

    fn draw(&self, cx: &mut AsyncApp) {
        self.in_window(cx, |window, cx| window.draw(cx).clear(cx));
    }

    async fn wait(&self, cx: &mut AsyncApp, ms: u64) {
        for _ in 0..ms.div_ceil(25) {
            cx.background_executor().timer(Duration::from_millis(25)).await;
            self.draw(cx);
        }
    }

    fn send(&self, cx: &mut AsyncApp, event: PlatformInput) {
        self.in_window(cx, |window, cx| {
            window.dispatch_event(event, cx);
        });
        self.draw(cx);
    }

    /// `x y [right|middle|double|triple] [cmd] [shift]`
    fn click(&self, cx: &mut AsyncApp, rest: &str) {
        let words: Vec<&str> = rest.split_whitespace().collect();
        let at = point(px(words[0].parse().expect("x")), px(words[1].parse().expect("y")));
        let has = |w: &str| words.contains(&w);
        let button = if has("right") { MouseButton::Right } else if has("middle") { MouseButton::Middle } else { MouseButton::Left };
        let modifiers = Modifiers { platform: has("cmd"), shift: has("shift"), ..Default::default() };
        self.send(cx, PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers }));
        for n in 1..=if has("triple") { 3 } else if has("double") { 2 } else { 1 } {
            self.send(cx, PlatformInput::MouseDown(MouseDownEvent { button, position: at, modifiers, click_count: n, first_mouse: false }));
            self.send(cx, PlatformInput::MouseUp(MouseUpEvent { button, position: at, modifiers, click_count: n }));
        }
    }

    async fn line(&self, line: &str, cx: &mut AsyncApp) {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let nums: Vec<f32> = rest.split_whitespace().map_while(|n| n.parse().ok()).collect();
        let started = Instant::now();
        match word {
            "wait" => self.wait(cx, rest.parse().expect("ms")).await,
            "shot" => {
                self.draw(cx);
                let image = self.in_window(cx, |window, _| window.render_to_image()).expect("image");
                image.save(rest).expect("png");
            }
            "click" => {
                self.click(cx, rest);
                self.wait(cx, 50).await;
            }
            "move" => self.send(cx, PlatformInput::MouseMove(MouseMoveEvent { position: point(px(nums[0]), px(nums[1])), pressed_button: None, modifiers: Default::default() })),
            "drag" => {
                let (a, b) = (point(px(nums[0]), px(nums[1])), point(px(nums[2]), px(nums[3])));
                self.send(cx, PlatformInput::MouseMove(MouseMoveEvent { position: a, pressed_button: None, modifiers: Default::default() }));
                self.send(cx, PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: a, modifiers: Default::default(), click_count: 1, first_mouse: false }));
                for i in 1..=8 {
                    let at = a + (b - a) * (i as f32 / 8.0);
                    self.send(cx, PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: Some(MouseButton::Left), modifiers: Default::default() }));
                }
                self.send(cx, PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: b, modifiers: Default::default(), click_count: 1 }));
            }
            // x y dy [times]: how long a turn of the wheel takes, with its drawing.
            "scroll" => {
                let mut took = vec![];
                for _ in 0..nums.get(3).map_or(1, |n| *n as usize) {
                    let t = Instant::now();
                    let delta = ScrollDelta::Pixels(point(px(0.0), px(nums[2])));
                    self.send(cx, PlatformInput::Scroll(ScrollEvent { position: point(px(nums[0]), px(nums[1])), delta, modifiers: Default::default(), touch_phase: TouchPhase::Moved, source: Default::default() }));
                    took.push(t.elapsed());
                }
                times("scroll", took);
            }
            "key" => {
                for k in rest.split_whitespace() {
                    let k = Keystroke::parse(k.to_string().leak()).expect("a key");
                    let up = k.clone();
                    self.in_window(cx, |window, cx| window.dispatch_keystroke(k, cx));
                    self.draw(cx);
                    // A button is pressed when the key goes up.
                    self.send(cx, PlatformInput::KeyUp(KeyUpEvent { keystroke: up }));
                    self.draw(cx);
                }
                self.wait(cx, 50).await;
            }
            // How long a key takes, with its drawing.
            "type" => {
                let mut took = vec![];
                for ch in rest.chars() {
                    let k = Keystroke { key: if ch == ' ' { "space".into() } else { ch.to_lowercase().to_string() }, key_char: Some(ch.to_string()), modifiers: Modifiers { shift: ch.is_uppercase(), ..Default::default() }, ..Default::default() };
                    let t = Instant::now();
                    self.in_window(cx, |window, cx| window.dispatch_keystroke(k, cx));
                    self.draw(cx);
                    took.push(t.elapsed());
                }
                times("type", took);
            }
            "sh" => {
                let command = rest.to_string();
                let out = cx.background_executor().spawn(async move { std::process::Command::new("/bin/sh").args(["-c", &command]).output() }).await.expect("sh");
                println!("$ {}\n{}{}", line, String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            }
            "say" => println!("{rest}"),
            // path[:line], as if clicked in a terminal; `ask` as Source Control asks.
            "open" | "ask" => {
                let (path, line) = rest.rsplit_once(':').and_then(|(p, l)| Some((p, Some(l.parse().ok()?)))).unwrap_or((rest, None));
                let roots = std::env::args().skip(2).collect::<Vec<_>>();
                // Anything else opens in its app or the file manager, on the user's screen.
                if !orbiterm_git::files::can_open(path) {
                    return println!("{word} {path}: not tried, it would open a window");
                }
                self.in_window(cx, |window, cx| git::fileedit::open_file(path, line, &roots, word == "open", "", window, cx));
                self.wait(cx, 300).await;
            }
            "new" => self.in_window(cx, git::fileedit::new_file),
            "repo" => self.in_window(cx, |window, cx| self.page.update(cx, |p, cx| p.show_repo(rest, window, cx))),
            // dir [ai]
            "worktree" => {
                let (dir, ai) = rest.split_once(' ').map_or((rest, None), |(d, a)| (d, Some(a.to_string())));
                let options = git::NewOptions { dir: dir.into(), ai, account: None, moving: None };
                self.in_window(cx, |window, cx| git::new_worktree(options, Rc::new(|made, ai, account, _, _| println!("opened: {} with {ai} {account:?}", made.path)), window, cx));
            }
            // create|merge|prmerge|delete dir
            "ship" => {
                let (id, top) = rest.split_once(' ').expect("what and where");
                self.in_window(cx, |window, cx| git::ship_action(id, top, window, cx));
            }
            // The page goes out of sight.
            "hide" => git::stand_in(vec![]),
            // How often it asked to be drawn since the last time.
            "drawn" => println!("asked to be drawn {} times", DRAWN.swap(0, Ordering::Relaxed)),
            "quit" => {
                let task = self.in_window(cx, git::fileedit::quit);
                println!("quit: would lose {:?} after {:?}", task.await, started.elapsed());
            }
            "badge" => println!("badge {:?} dirty {}", cx.update(git::badge), cx.update(|cx| git::fileedit::dirty(cx))),
            _ => panic!("what is {line}?"),
        }
    }
}

fn times(what: &str, mut took: Vec<Duration>) {
    took.sort();
    if let Some(last) = took.last() {
        println!("{what}: {} times, middle {:?}, worst {last:?}", took.len(), took[took.len() / 2]);
    }
}

/// An app with one chat in every worktree, that says what it is asked.
struct Pretend;

impl git::Host for Pretend {
    fn live(&self, top: &str, _: &mut App) -> Vec<git::Live> {
        let on = std::env::var("LIVE").is_ok_and(|l| top.ends_with(&l));
        if on { vec![git::Live { id: "s1".into(), name: "Rex".into(), chat: true, status: std::env::var("LIVE_STATUS").unwrap_or("idle".into()), in_app: true }] } else { vec![] }
    }
    fn end_sessions(&self, top: &str, _: &mut App) -> Task<bool> {
        println!("host: end the sessions in {top}");
        Task::ready(true)
    }
    fn ai(&self, _: &str, _: Option<&str>, _: &mut App) -> Option<git::ShipAi> {
        Some(git::ShipAi { name: "Rex".into(), sid: "s1".into(), kind: "claude".into() })
    }
    fn title(&self, _: &str, _: &mut App) -> Option<String> {
        Some("Make the greeting shorter".into())
    }
    fn ask_ai(&self, sid: &str, text: &str, _: &mut App) -> Task<Result<(), String>> {
        println!("host: ask {sid}: {text}");
        Task::ready(Ok(()))
    }
    fn show_chat(&self, sid: &str, _: &mut Window, _: &mut App) {
        println!("host: show {sid}");
    }
    fn deleted(&self, top: &str, branch: &str, sha: &str, kept: bool, _: &mut App) {
        println!("host: deleted {top} {branch} {sha} kept {kept}");
    }
}

struct Holder(AnyView);

impl Render for Holder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().child(self.0.clone()).children(orbiterm_ui::layer::layers(window, cx)).children(orbiterm_ui::ask::layer(window, cx))
    }
}
