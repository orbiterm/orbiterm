//! Draws the notes without showing a window: `shot_notes out.png theme lang width height scene`. The scenes named in `DRIVEN` send real
//! mouse and key events and say what became of the note; `keys` measures typing in a note of 5,000 lines.
//! Give it a scratch ORBITERM_DATA_DIR and HOME, and ORBITERM_HIDDEN=1. Nothing here copies: the clipboard is the user's.

mod room;

use gpui::*;
use notes::editor::{NoteEditor, Pos};
use orbiterm_notes::document::Block;
use orbiterm_notes::library::Library;
use orbiterm_notes::store::{KeyFile, Store};
use orbiterm_notes::sync::Sharing;
use orbiterm_ui_notes as notes;
use room::{Room, Seat};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DRIVEN: [&str; 17] = ["win-idle", "idle", "board-idle", "ai", "out", "streamer", "gone-win", "write", "mouse", "ime", "find", "files", "wide", "board-drag", "board-invites", "win-share", "win-together"];
/// The scenes with the made-up server.
const SHARED: [&str; 5] = ["win-idle", "gone-win", "board-invites", "win-share", "win-together"];
const INVITE: &str = "11111111-1111-4111-8111-111111111111";
const SECRET: &str = "sk-live-4f9a8c2b71d0e5aa93";

fn main() {
    let mut a = std::env::args().skip(1);
    let mut arg = |or: &str| a.next().unwrap_or_else(|| or.into());
    let (out, theme, lang) = (arg("shot.png"), arg("orbiterm"), arg("en"));
    let (w, h): (f32, f32) = (arg("1240").parse().expect("width"), arg("780").parse().expect("height"));
    let scene = arg("note");
    for key in ["ORBITERM_DATA_DIR", "ORBITERM_HIDDEN"] {
        assert!(std::env::var_os(key).is_some(), "set {key}");
    }
    tracing_subscriber::fmt().with_env_filter("warn").with_writer(std::io::stderr).init();
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::init(cx);
        orbiterm_base::i18n::set(&lang);
        orbiterm_base::themes::preview(&theme);
        let lib = notes::init(cx).expect("the notes").read(cx).lib.clone();
        seed(&lib, &scene);
        let room = Arc::new(Room::default());
        if SHARED.contains(&scene.as_str()) {
            sign_in(&room, &lib, cx);
        }
        let bounds = Bounds::new(Point::default(), size(px(w), px(h)));
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let (mut panel, mut board) = (None, None);
        let window = cx
            .open_window(options, |window, cx| {
                let page: AnyView = if scene.starts_with("board") {
                    let b = cx.new(|cx| notes::NotesBoard::new(window, cx));
                    board = Some(b.clone());
                    b.into()
                } else {
                    let p = if scene.starts_with("win") {
                        let id = lib.pinned();
                        cx.new(|cx| notes::NotePanel::windowed(&id, window, cx))
                    } else {
                        notes::panel(window, cx)
                    };
                    panel = Some(p.clone());
                    p.into()
                };
                let view = cx.new(|_| Stage(page));
                cx.new(|cx| gpui_base::Root::new(view, window, cx))
            })
            .expect("window");
        cx.spawn(async move |cx| {
            let mut d = Drive { window: window.into(), panel, board, cx: cx.clone(), bad: 0 };
            d.rest(700).await;
            play(&mut d, &scene, &lib, &room).await;
            d.rest(250).await;
            d.picture(&out);
            if DRIVEN.contains(&scene.as_str()) {
                println!("{scene}: {}", if d.bad == 0 { "all as expected".to_owned() } else { format!("{} not as expected", d.bad) });
            }
            cx.update(|cx| {
                notes::close(cx);
                cx.quit()
            });
        })
        .detach();
    });
}

/// The screen with what lies over a window, as the app draws it.
struct Stage(AnyView);

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(orbiterm_ui::TEXT));
        div()
            .relative()
            .size_full()
            .p(px(8.0))
            .bg(notes::c("bg"))
            .font_family(orbiterm_ui::mono())
            .text_size(px(orbiterm_ui::TEXT))
            .child(self.0.clone())
            .children(orbiterm_ui::layer::layers(window, cx))
            .children(orbiterm_ui::ask::layer(window, cx))
    }
}

fn key(name: &'static str) -> Keystroke {
    Keystroke::parse(name).expect("a key")
}

struct Drive {
    window: AnyWindowHandle,
    panel: Option<Entity<notes::NotePanel>>,
    board: Option<Entity<notes::NotesBoard>>,
    cx: AsyncApp,
    bad: usize,
}

impl Drive {
    fn on<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.window.update(&mut self.cx, |_, window, cx| f(window, cx)).expect("window")
    }

    /// The next events go to the note's own window.
    fn other_window(&mut self) {
        let this = self.window;
        self.window = self.cx.update(|cx| cx.windows().into_iter().find(|w| *w != this)).expect("the note's window");
    }

    fn draw(&mut self) {
        self.on(|window, cx| window.draw(cx).clear(cx));
    }

    /// Time passes: what waits for the background, or a moment, happens.
    async fn rest(&mut self, ms: u64) {
        for _ in 0..(ms / 50).max(1) {
            self.cx.background_executor().timer(Duration::from_millis(50)).await;
            self.draw();
        }
    }

    fn picture(&mut self, out: &str) {
        self.draw();
        self.on(|window, _| window.render_to_image()).expect("image").save(out).expect("png");
    }

    fn send(&mut self, ev: PlatformInput) {
        self.on(|window, cx| {
            window.dispatch_event(ev, cx);
        });
        self.draw();
    }

    fn keys(&mut self, keys: &'static str) {
        for k in keys.split_whitespace() {
            self.on(|window, cx| window.dispatch_keystroke(key(k), cx));
            self.draw();
        }
    }

    fn write(&mut self, text: &str) {
        for ch in text.chars() {
            let k = match ch {
                ' ' => "space".to_owned(),
                c => c.to_string(),
            };
            let key = Keystroke { key: k, key_char: Some(ch.to_string()), ..Default::default() };
            self.on(|window, cx| window.dispatch_keystroke(key, cx));
            self.draw();
        }
    }

    fn press(&mut self, at: Point<Pixels>, count: usize, mods: Modifiers, button: MouseButton) {
        self.send(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers: mods }));
        self.send(PlatformInput::MouseDown(MouseDownEvent { button, position: at, modifiers: mods, click_count: count, first_mouse: false }));
    }

    fn lift(&mut self, at: Point<Pixels>, count: usize, button: MouseButton) {
        self.send(PlatformInput::MouseUp(MouseUpEvent { button, position: at, modifiers: Modifiers::default(), click_count: count }));
    }

    fn click(&mut self, at: Point<Pixels>, count: usize) {
        for n in 1..=count {
            self.press(at, n, Modifiers::default(), MouseButton::Left);
            self.lift(at, n, MouseButton::Left);
        }
    }

    /// A click at a place of the window, and what comes of it.
    async fn tap(&mut self, x: f32, y: f32) {
        self.click(point(px(x), px(y)), 1);
        self.rest(500).await;
    }

    fn drag_to(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        for i in 1..=8 {
            let at = from + (to - from) * (i as f32 / 8.0);
            self.send(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: Some(MouseButton::Left), modifiers: Modifiers::default() }));
        }
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.press(from, 1, Modifiers::default(), MouseButton::Left);
        self.drag_to(from, to);
        self.lift(to, 1, MouseButton::Left);
    }

    /// Nothing happens for a while: no view may ask to be drawn, and the app may do no work.
    async fn still(&mut self, what: &str, secs: u64) {
        // (What was written is saved first.)
        self.rest(5000).await;
        let (asked, from) = (Rc::new(RefCell::new(Vec::new())), Instant::now());
        let note = |who: &'static str| {
            let asked = asked.clone();
            move || asked.borrow_mut().push(format!("{who} after {:.1?}", from.elapsed()))
        };
        let (a, b, c) = (note("panel"), note("editor"), note("board"));
        let subs: Vec<Subscription> = self.cx.update(|cx| {
            let editor = self.panel.as_ref().and_then(|p| p.read(cx).editor().cloned());
            let panel = self.panel.as_ref().map(|p| cx.observe(p, move |_, _| a()));
            let editor = editor.map(|e| cx.observe(&e, move |_, _| b()));
            panel.into_iter().chain(editor).chain(self.board.as_ref().map(|p| cx.observe(p, move |_, _| c()))).collect()
        });
        let was = busy();
        self.cx.background_executor().timer(Duration::from_secs(secs)).await;
        println!("       {what}: {:.2?} of work in {secs} s", busy() - was);
        let asked = asked.borrow().join(", ");
        self.expect(&format!("{what} asks for no drawing"), asked, "");
        drop(subs);
    }

    // ---------- the note ----------

    fn editor(&mut self) -> Entity<NoteEditor> {
        let panel = self.panel.clone().expect("a note");
        self.cx.update(|cx| panel.read(cx).editor().cloned()).expect("its editor")
    }

    fn ed<R>(&mut self, f: impl FnOnce(&mut NoteEditor, &mut Window, &mut Context<NoteEditor>) -> R) -> R {
        let ed = self.editor();
        let r = self.on(|window, cx| ed.update(cx, |e, cx| f(e, window, cx)));
        self.draw();
        r
    }

    /// The middle of a letter's line, on the window.
    fn at(&mut self, b: usize, at: usize) -> Point<Pixels> {
        let (p, h) = self.ed(|e, window, _| e.spot(Pos { b, at }, window));
        p + point(px(0.5), px(h / 2.0))
    }

    /// The note in short: `kind indent [x] text` per block.
    fn note(&mut self) -> String {
        self.ed(|e, _, _| {
            let line = |b: &Block| {
                let kind = if b.checked { format!("{}+", b.kind) } else { b.kind.clone() };
                format!("{kind}{} {}", if b.indent > 0 { b.indent.to_string() } else { String::new() }, b.text.replace('\n', "⏎"))
            };
            e.blocks().iter().map(line).collect::<Vec<_>>().join(" | ")
        })
    }

    fn expect(&mut self, what: &str, got: impl AsRef<str>, want: &str) {
        let got = got.as_ref();
        if got == want {
            println!("  ok   {what}");
        } else {
            self.bad += 1;
            println!("  BAD  {what}\n       got  {got}\n       want {want}");
        }
    }

    fn is(&mut self, what: &str, want: &str) {
        let got = self.note();
        self.expect(what, got, want);
    }

    /// The note made of these lines (as pasted), nothing selected, the caret at the end.
    fn start(&mut self, text: &str) {
        self.ed(|e, window, cx| e.focus(window, cx));
        self.keys("cmd-a cmd-a backspace");
        if !text.is_empty() {
            self.ed(|e, window, cx| e.paste_item(&ClipboardItem::new_string(text.to_owned()), window, cx));
        }
    }
}

/// The account "me" of the made-up server, for the notes and for the screens' own calls.
fn sign_in(room: &Arc<Room>, lib: &Arc<Library>, cx: &mut App) {
    use orbiterm_cloud::client::{About, AccessKey, Client, Signer};
    use orbiterm_cloud::cloud::{Cloud, PlainHost};
    use orbiterm_ui::online::Online;
    room.invite(INVITE, "ada", "Release party", "# Release party\nWho brings what\n[ ] speakers", &["me", "lin"]);
    room.attach(INVITE, "ada", "map.png", "image/png", &std::fs::read(scratch_picture()).expect("picture"));
    let client = Client::with(room.listen().parse().expect("an address"), About::new("0.40.0", 40), Signer::with_key("k", b"s"), AccessKey::none());
    client.set_token(Some("scratch"));
    let (cloud, news) = Cloud::with_client(client, Arc::new(PlainHost));
    Online::init(cloud, news, cx);
    Online::global(cx).expect("just made").update(cx, |o, _| o.state.registered = Some(true));
    notes::set_sharing(Sharing::new(lib.clone(), Arc::new(Seat(room.clone(), "me"))), cx);
    notes::set_files(Arc::new(Seat(room.clone(), "me")), cx);
}

/// Another person's app: its own notes, its own line to the same server.
fn other(room: &Arc<Room>, who: &'static str) -> (Arc<Library>, Arc<Sharing>) {
    let base = PathBuf::from(std::env::var("ORBITERM_DATA_DIR").expect("data")).join(who);
    let lib = Library::open(Store::open(base.join("Notes"), Box::new(KeyFile { path: base.join("Keys").join("notes") }), false)).expect("their notes");
    let sharing = Sharing::new(lib.clone(), Arc::new(Seat(room.clone(), who)));
    sharing.set_account(Some(who.into()));
    (lib, sharing)
}

async fn play(d: &mut Drive, scene: &str, lib: &Arc<Library>, room: &Arc<Room>) {
    match scene {
        "win-share" => share(d, lib, room).await,
        "win-together" => together(d, lib, room, false).await,
        "win-idle" => together(d, lib, room, true).await,
        "board-invites" => invites(d, lib, room).await,
        "gone-win" => gone(d, lib, room).await,
        "ai" => ai(d, lib).await,
        "out" => out(d, lib).await,
        "streamer" => {
            d.cx.update(|cx| orbiterm_ui::modes::set_streamer(true, cx));
            d.rest(300).await;
        }
        "idle" => {
            d.start("# Head\nsome text\nsk-live-4f9a8c2b71d0e5aa93");
            d.still("the note in the dashboard, being written in", 5).await;
        }
        "board-idle" => d.still("the board", 5).await,
        "write" => write(d),
        "mouse" => mouse(d).await,
        "ime" => ime(d),
        "find" => find(d).await,
        "files" => files(d).await,
        "wide" => wide(d),
        "keys" => keys(d, lib),
        "board-drag" => board_drag(d, lib).await,
        "slash" => {
            d.ed(|e, window, cx| e.focus(window, cx));
            d.keys("cmd-down");
            d.write("/");
        }
        "select" => {
            let (a, z) = (d.at(1, 6), d.at(5, 5));
            d.drag(a, z);
        }
        "secret" => {
            let at = d.at(1, 60);
            d.send(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers: Modifiers::default() }));
            d.rest(300).await;
        }
        "menu" => {
            let at = d.at(3, 4);
            d.press(at, 1, Modifiers::default(), MouseButton::Right);
            d.lift(at, 1, MouseButton::Right);
        }
        "link" => {
            let at = d.at(1, 18);
            d.click(at, 1);
            d.keys("cmd-k");
        }
        "others" => others(d),
        "board-ai" => {
            d.on(notes::open_ai);
        }
        _ => {}
    }
}

/// Typing: the shorthands, Enter, Backspace, Tab, undo.
fn write(d: &mut Drive) {
    d.start("");
    d.is("an empty note", "p ");
    d.write("# Plan");
    d.is("# makes a heading", "h1 Plan");
    d.keys("enter");
    d.write("- one");
    d.keys("enter");
    d.write("two");
    d.is("- makes a list, Enter goes on with it", "h1 Plan | bullet one | bullet two");
    d.keys("tab");
    d.is("Tab indents", "h1 Plan | bullet one | bullet1 two");
    d.keys("shift-tab enter enter");
    d.is("Enter in an empty item leaves the list", "h1 Plan | bullet one | bullet two | p ");
    d.write("[] milk");
    d.is("[] makes a to-do", "h1 Plan | bullet one | bullet two | todo milk");
    d.keys("enter enter");
    d.write("1. first");
    d.is("1. makes numbers", "h1 Plan | bullet one | bullet two | todo milk | num first");
    d.keys("enter enter");
    d.write("> said");
    d.keys("enter");
    d.write("```");
    d.write("let a");
    d.is("> and ```", "h1 Plan | bullet one | bullet two | todo milk | num first | quote said | code let a");
    d.keys("enter");
    d.write("b");
    d.is("Enter in code is a new line", "h1 Plan | bullet one | bullet two | todo milk | num first | quote said | code let a⏎b");
    d.keys("cmd-enter");
    d.write("---");
    d.is("--- draws a line", "h1 Plan | bullet one | bullet two | todo milk | num first | quote said | code let a⏎b | divider  | p ");
    d.write("héllo wörld");
    d.keys("alt-backspace");
    d.is("⌥⌫ takes a word", "h1 Plan | bullet one | bullet two | todo milk | num first | quote said | code let a⏎b | divider  | p héllo ");
    d.keys("cmd-backspace backspace");
    let n = d.note();
    println!("       after ⌘⌫ ⌫: {n}");
    d.start("one\ntwo\nthree");
    d.is("pasted lines are blocks", "p one | p two | p three");
    d.keys("up home backspace");
    d.is("⌫ at the start joins", "p onetwo | p three");
    d.keys("cmd-z");
    d.is("undo", "p one | p two | p three");
    d.keys("cmd-shift-z");
    d.is("redo", "p onetwo | p three");
    d.write("X");
    d.is("the caret is where it was joined", "p oneXtwo | p three");
    d.keys("cmd-z cmd-z");
    d.is("undo twice", "p one | p two | p three");
    d.keys("alt-shift-down");
    let n = d.note();
    println!("       after ⌥⇧↓: {n}");
    d.start("a\nb");
    d.keys("cmd-a cmd-a");
    let s = d.ed(|e, _, _| e.selected_text());
    d.expect("⌘A twice takes every block", s, "a\nb");
    d.write("z");
    d.is("typed over whole blocks: they are let go, nothing is written", "p a | p b");
    d.start("ship 🚀 now");
    d.keys("left left left left left backspace");
    let n = d.note();
    println!("       ⌫ after an emoji: {n}");
    d.start("one two");
    d.keys("shift-enter");
    d.write("three");
    d.is("⇧Enter is a line of the same block", "p one two⏎three");
    d.keys("home shift-end");
    let s = d.ed(|e, _, _| e.selected_text());
    d.expect("⇧End takes the line", s, "three");
}

/// The mouse: the caret, words, lines, across blocks, whole blocks, the grip, boxes, the space below.
async fn mouse(d: &mut Drive) {
    d.start("first line here\nsecond line\n[] box\nlast");
    d.is("the note", "p first line here | p second line | todo box | p last");
    let p = d.at(0, 6);
    d.click(p, 1);
    d.write("|");
    d.is("a click places the caret", "p first |line here | p second line | todo box | p last");
    d.keys("backspace");
    let p = d.at(0, 8);
    d.click(p, 2);
    let s = d.ed(|e, _, _| e.selected_text());
    d.expect("two clicks take a word", s, "line");
    d.write("row");
    d.is("typed over", "p first row here | p second line | todo box | p last");
    let p = d.at(1, 3);
    d.click(p, 3);
    let s = d.ed(|e, _, _| e.selected_text());
    d.expect("three take the block", s, "second line");
    let (a, z) = (d.at(0, 6), d.at(1, 6));
    d.drag(a, z);
    let s = d.ed(|e, _, _| e.selected_text());
    d.expect("a drag selects across blocks", s, "row here\nsecond");
    d.keys("backspace");
    d.is("⌫ joins what is left", "p first  line | todo box | p last");
    d.keys("cmd-z");
    d.is("undo brings both back", "p first row here | p second line | todo box | p last");
    let (a, z) = (d.at(3, 4), d.at(1, 2));
    d.drag(a, z);
    let s = d.ed(|e, _, _| e.selected_text());
    d.expect("upwards too", s, "cond line\nbox\nlast");
    d.write("!");
    d.is("typed over a selection across blocks", "p first row here | p se!");
    d.keys("cmd-z");
    // The box is left of the text.
    let p = d.at(2, 0) - point(px(13.0), px(0.0));
    d.click(p, 1);
    d.is("a click on its box checks it", "p first row here | p second line | todo+ box | p last");
    d.click(p, 1);
    d.is("and again", "p first row here | p second line | todo box | p last");
    // The grip of the first block, pressed, then dragged under the third.
    let grip = d.at(0, 0) - point(px(13.0), px(0.0));
    d.click(grip, 1);
    d.is("a press on the grip alone changes nothing", "p first row here | p second line | todo box | p last");
    let to = d.at(3, 0) - point(px(13.0), px(4.0));
    d.press(grip, 1, Modifiers::default(), MouseButton::Left);
    d.drag_to(grip, to);
    d.picture("grip.png");
    d.lift(to, 1, MouseButton::Left);
    d.is("the grip moves it", "p second line | todo box | p first row here | p last");
    d.keys("cmd-z");
    d.is("undo", "p first row here | p second line | todo box | p last");
    // Under the last block.
    let p = d.at(3, 0) + point(px(40.0), px(120.0));
    d.click(p, 1);
    let n = d.note();
    println!("       a click under the last block: {n}");
    let at = d.ed(|e, _, _| format!("{:?}", e.caret));
    println!("       caret {at}");
    let (a, z) = (p, d.at(2, 1));
    d.drag(a, z);
    let s = d.ed(|e, _, _| e.selected_text());
    println!("       a drag from below: {s:?}");
    let p = d.at(1, 3);
    d.press(p, 1, Modifiers::default(), MouseButton::Right);
    d.lift(p, 1, MouseButton::Right);
    d.picture("context.png");
    d.keys("escape");
    let p = d.at(1, 0);
    d.click(p, 1);
    let to = d.at(1, 6);
    d.press(to, 1, Modifiers { shift: true, ..Default::default() }, MouseButton::Left);
    d.lift(to, 1, MouseButton::Left);
    let s = d.ed(|e, _, _| e.selected_text());
    d.expect("⇧click goes on with the selection", s, "second");
}

/// An input method's letters: marked while they are made, then settled.
fn ime(d: &mut Drive) {
    d.start("say ");
    d.ed(|e, window, cx| e.replace_and_mark_text_in_range(None, "に", Some(1..1), window, cx));
    d.is("marked", "p say に");
    d.ed(|e, window, cx| e.replace_and_mark_text_in_range(None, "にほ", Some(2..2), window, cx));
    let m = d.ed(|e, window, cx| format!("{:?}", e.marked_text_range(window, cx)));
    d.expect("its letters are marked", m, "Some(4..6)");
    d.picture("ime.png");
    d.ed(|e, window, cx| e.replace_text_in_range(None, "日本", window, cx));
    d.is("settled", "p say 日本");
    let m = d.ed(|e, window, cx| format!("{:?}", e.marked_text_range(window, cx)));
    d.expect("nothing marked", m, "None");
    d.keys("cmd-z");
    let n = d.note();
    println!("       undo: {n}");
    d.start("e");
    // A held key's accents replace the letter.
    d.ed(|e, window, cx| e.replace_text_in_range(Some(0..1), "é", window, cx));
    d.is("an accent takes the letter's place", "p é");
}

async fn find(d: &mut Drive) {
    d.start("apple pie\nbanana\nApple tart\napple");
    d.keys("cmd-f");
    d.write("apple");
    d.rest(100).await;
    d.picture("find.png");
    d.keys("enter");
    let s = d.ed(|e, _, _| format!("{:?} {}", e.caret, e.selected_text()));
    println!("       Enter: {s}");
    d.keys("enter");
    let s = d.ed(|e, _, _| format!("{:?} {}", e.caret, e.selected_text()));
    println!("       Enter: {s}");
    d.keys("escape");
    let s = d.ed(|e, window, _| format!("{} {:?} {}", e.is_focused(window), e.caret, e.selected_text()));
    println!("       Escape: {s}");
    // A link over words.
    d.start("see the docs now");
    let (a, z) = (d.at(0, 8), d.at(0, 12));
    d.drag(a, z);
    d.keys("cmd-k");
    d.write("orbiterm.dev");
    d.picture("link.png");
    d.keys("enter");
    d.is("⌘K names a link", "p see the [docs](https://orbiterm.dev) now");
    d.start("see the docs now");
    let (a, z) = (d.at(0, 8), d.at(0, 12));
    d.drag(a, z);
    d.ed(|e, window, cx| e.paste_item(&ClipboardItem::new_string("https://orbiterm.dev/x".into()), window, cx));
    d.is("an address pasted over words", "p see the [docs](https://orbiterm.dev/x) now");
    // The slash menu.
    d.start("");
    d.write("/quote");
    d.picture("slash.png");
    d.keys("enter");
    d.write("hi");
    d.is("/quote", "quote hi");
    d.start("");
    d.write("/tod");
    d.keys("enter");
    d.write("hi");
    d.is("/tod", "todo hi");
    d.start("");
    d.write("a/b");
    d.keys("enter");
    d.is("a slash inside a word is a slash", "p a/b | p ");
}

/// Files dropped on the note and pasted into it.
async fn files(d: &mut Drive) {
    d.start("above\nbelow");
    let dir = PathBuf::from(std::env::var("ORBITERM_DATA_DIR").expect("data")).join("given");
    std::fs::create_dir_all(&dir).expect("folder");
    std::fs::write(dir.join("list.csv"), "a,b\n1,2\n").expect("file");
    std::fs::write(dir.join("run.exe"), b"MZ\x90\x00 not for a note").expect("file");
    std::fs::copy(scratch_picture(), dir.join("photo.png")).expect("picture");
    let at = d.at(0, 2);
    for name in ["list.csv", "photo.png", "run.exe"] {
        let paths = ExternalPaths(vec![dir.join(name)].into());
        d.send(PlatformInput::FileDrop(FileDropEvent::Entered { position: at, paths }));
        d.send(PlatformInput::FileDrop(FileDropEvent::Pending { position: at }));
        d.send(PlatformInput::FileDrop(FileDropEvent::Submit { position: at }));
        d.rest(300).await;
    }
    let list = d.ed(|e, _, _| e.blocks().iter().map(|b| b.file().and_then(|f| f["name"].as_str()).unwrap_or(&b.kind).to_owned()).collect::<Vec<_>>().join(" | "));
    println!("       dropped: {list}");
    let png = std::fs::read(dir.join("photo.png")).expect("picture");
    let item = ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, png));
    d.ed(|e, window, cx| e.paste_item(&item, window, cx));
    d.rest(400).await;
    let n = d.ed(|e, _, _| e.blocks().iter().filter(|b| b.kind == "file").count());
    d.expect("a picture pasted", n.to_string(), "3");
}

/// Whole blocks: copied as text, indented, moved, cleared.
fn wide(d: &mut Drive) {
    d.start("# Head\n- a\n- b\n\n---\nend");
    d.is("Markdown comes in as blocks", "h1 Head | bullet a | bullet b | p  | divider  | p end");
    d.keys("cmd-a cmd-a");
    let s = d.ed(|e, _, _| e.selected_text());
    d.expect("the whole note is selected", s.replace('\n', "/"), "# Head/- a/- b//---/end");
    d.keys("escape");
    d.start("- a\n- b\n- c");
    d.keys("up");
    d.keys("tab");
    d.is("Tab indents the line", "bullet a | bullet1 b | bullet c");
    d.keys("shift-tab");
    d.is("Shift-Tab brings it back", "bullet a | bullet b | bullet c");
    d.keys("cmd-a cmd-a tab");
    d.is("Tab indents all that is selected", "bullet1 a | bullet1 b | bullet1 c");
    d.keys("backspace");
    d.is("Backspace takes them all", "p ");
    d.keys("cmd-z");
    d.is("and undo brings them back", "bullet1 a | bullet1 b | bullet1 c");
}

fn others(d: &mut Drive) {
    let state = |d: &mut Drive, name: &str, color: &str, a: Pos, h: Pos| {
        d.ed(|e, window, cx| {
            let (caret, anchor) = (e.caret, e.anchor);
            e.focus(window, cx);
            (e.caret, e.anchor) = (h, Some(a));
            let c = e.cursor_state(window);
            (e.caret, e.anchor) = (caret, anchor);
            serde_json::json!({ "u": { "id": name, "name": name, "color": color }, "c": c }).to_string()
        })
    };
    let one = state(d, "Ada", "#6fdc8c", Pos { b: 3, at: 5 }, Pos { b: 3, at: 5 });
    let two = state(d, "Lin", "#5ab0ff", Pos { b: 1, at: 6 }, Pos { b: 5, at: 4 });
    d.ed(|e, _, cx| e.set_others(vec![(1, one), (2, two)], cx));
}

async fn board_drag(d: &mut Drive, lib: &Arc<Library>) {
    let order = |lib: &Arc<Library>| lib.cards().iter().map(|c| c.title.split(' ').next().unwrap_or("").to_owned()).collect::<Vec<_>>().join(" ");
    println!("       {}", order(lib));
    // The second square is the first note.
    let (a, z) = (point(px(420.0), px(260.0)), point(px(1000.0), px(260.0)));
    d.press(a, 1, Modifiers::default(), MouseButton::Left);
    d.drag_to(a, z);
    d.rest(250).await;
    d.picture("lift.png");
    d.lift(z, 1, MouseButton::Left);
    d.rest(500).await;
    println!("       {}", order(lib));
}

/// The share sheet: friends picked, the note shared, the sheet of a shared note.
async fn share(d: &mut Drive, lib: &Arc<Library>, room: &Arc<Room>) {
    d.tap(841.0, 22.0).await;
    d.tap(740.0, 233.0).await;
    d.tap(740.0, 263.0).await;
    d.picture("share-1.png");
    d.tap(875.0, 390.0).await;
    d.rest(800).await;
    d.picture("share-2.png");
    println!("       the server was asked: {:?}", room.asked());
    let members = |lib: &Arc<Library>| lib.brief(&lib.pinned()).and_then(|b| b.shared).map_or("private".into(), |s| s["members"].as_array().into_iter().flatten().map(|m| m["name"].as_str().unwrap_or("").to_owned()).collect::<Vec<_>>().join(" "));
    d.expect("shared with the two", members(lib), "owen ada lin");
    d.tap(700.0, 196.0).await;
    d.tap(740.0, 270.0).await;
    d.picture("share-3.png");
    d.tap(700.0, 196.0).await;
    d.tap(933.0, 126.0).await;
    d.picture("share-4.png");
    d.tap(827.0, 187.0).await;
    d.expect("one is removed", members(lib), "owen lin");
    d.picture("share-5.png");
    d.tap(919.0, 198.0).await;
    d.picture("share-6.png");
    d.tap(845.0, 267.0).await;
    d.rest(600).await;
    d.expect("the note is private again", members(lib), "private");
    d.picture("share-7.png");
}

/// An invite accepted on the board opens the note in its window; left there with a copy, its files are kept first.
async fn invites(d: &mut Drive, lib: &Arc<Library>, room: &Arc<Room>) {
    d.picture("invite-1.png");
    d.tap(393.0, 356.0).await;
    d.rest(1200).await;
    let id = lib.find_shared(INVITE).expect("the note is here");
    let open = d.cx.update(|cx| format!("{:?}", notes::windows(cx).get(&id)));
    d.expect("its window is open", open, "Some((false, true))");
    d.picture("invite-2.png");
    d.other_window();
    d.rest(1500).await;
    d.picture("invite-3.png");
    println!("       the server was asked: {:?}", room.asked());
    d.tap(400.0, 14.0).await;
    d.picture("invite-4.png");
    let left = |lib: &Arc<Library>| lib.cards().into_iter().map(|c| format!("{}{}", c.name, if c.shared.is_some() { " (shared)" } else { "" })).collect::<Vec<_>>().join(", ");
    println!("       notes: {}", left(lib));
    d.tap(492.0, 184.0).await;
    d.picture("invite-5.png");
    d.tap(419.0, 263.0).await;
    d.rest(800).await;
    d.picture("invite-6.png");
    println!("       notes: {}", left(lib));
    println!("       the server was asked: {:?}", room.asked());
    let mine = lib.brief(&id).is_some_and(|b| b.shared.is_none()).to_string();
    d.expect("left with a copy: it stays, private", mine, "true");
    let local = lib.with_doc(&id, |doc| doc.list().iter().find_map(|b| b.file().cloned())).flatten().unwrap_or_default();
    d.expect("its file is this computer's", format!("{} {}", local["local"], local["id"]), "true null");
    let kept = lib.store.has_file(local["sha"].as_str().unwrap_or("")).to_string();
    d.expect("and is here", kept, "true");
}

/// Ada takes me out of her note while its window is open.
async fn gone(d: &mut Drive, lib: &Arc<Library>, room: &Arc<Room>) {
    d.on(|window, cx| notes::open_shared(INVITE, window, cx));
    d.rest(300).await;
    room.answer("me", "POST", &format!("v1/notes/{INVITE}/accept"), None);
    d.on(|window, cx| notes::open_shared(INVITE, window, cx));
    d.rest(1200).await;
    let id = lib.find_shared(INVITE).expect("the note came with the shares");
    let main = d.window;
    d.other_window();
    d.rest(500).await;
    d.picture("gone-1.png");
    d.window = main;
    room.answer("ada", "DELETE", &format!("v1/notes/{INVITE}/members/me"), None);
    d.rest(1200).await;
    d.picture("gone-2.png");
    let here = lib.brief(&id).is_some().to_string();
    d.expect("the note went", here, "false");
}

/// What an AI does in the note that is shown.
async fn ai(d: &mut Drive, lib: &Arc<Library>) {
    orbiterm_notes::ai::set_mode(orbiterm_notes::ai::Mode::Write);
    let id = lib.pinned();
    let was = d.note();
    d.picture("ai-0.png");
    let (l, i) = (lib.clone(), id.clone());
    let done = d.cx.background_executor().spawn(async move { l.agent_apply(&i, "append", "- [ ] tag the build\n- [ ] write the post", "", "", "", "Claude Code").map(|a| a.op).map_err(|e| e.message) }).await;
    d.expect("an AI adds", format!("{done:?}"), "Ok(\"append\")");
    d.rest(200).await;
    d.picture("ai-1.png");
    d.rest(1800).await;
    d.picture("ai-2.png");
    let now = d.note();
    println!("       {now}");
    d.tap(490.0, 523.0).await;
    d.is("Undo takes it back", &was);
    d.picture("ai-3.png");
    d.rest(1500).await;
    let (l, i) = (lib.clone(), id.clone());
    let done = d.cx.background_executor().spawn(async move { l.agent_apply(&i, "edit", "", "Some more text", "A little more text", "", "Codex").map(|a| a.op).map_err(|e| e.message) }).await;
    d.expect("an AI edits", format!("{done:?}"), "Ok(\"edit\")");
    d.rest(300).await;
    d.picture("ai-4.png");
    d.tap(550.0, 523.0).await;
    d.rest(500).await;
    d.picture("ai-5.png");
    let kept = d.ed(|e, _, _| e.blocks().last().map(|b| b.text.clone())).unwrap_or_default();
    d.expect("Keep leaves it", kept, "A little more text to finish the page.");
}

/// The dashboard's note in its own window and back.
async fn out(d: &mut Drive, lib: &Arc<Library>) {
    let id = lib.pinned();
    let state = |d: &mut Drive| d.cx.update(|cx| format!("{:?}", notes::windows(cx).get(&id)));
    let i = id.clone();
    d.cx.update(|cx| notes::show(&i, cx));
    d.rest(600).await;
    let now = state(d);
    d.expect("its window", now, "Some((false, true))");
    d.picture("out-1.png");
    let i = id.clone();
    d.cx.update(|cx| notes::present(&i, Some(true), cx));
    d.rest(300).await;
    let now = state(d);
    d.expect("kept on top", now, "Some((true, true))");
    let board = d.window;
    d.other_window();
    d.rest(300).await;
    d.picture("out-2.png");
    let win = d.window;
    d.window = board;
    let i = id.clone();
    d.cx.update(|cx| notes::close_window(&i, cx));
    d.rest(400).await;
    let now = state(d);
    d.expect("closed", now, "None");
    println!("       windows left: {}", d.cx.update(|cx| cx.windows().iter().filter(|w| **w == win).count()));
    d.picture("out-3.png");
    // As it was left open: the next start brings it back.
    let i = id.clone();
    d.cx.update(|cx| notes::show(&i, cx));
    d.rest(400).await;
    d.other_window();
    d.on(|window, _| window.remove_window());
    d.window = board;
    d.rest(300).await;
    d.cx.update(notes::reopen_windows);
    d.rest(500).await;
    let now = state(d);
    println!("       after reopen_windows: {now}");
}

/// Two people in one note: what one does the other sees, the same sheet.
async fn together(d: &mut Drive, lib: &Arc<Library>, room: &Arc<Room>, idle: bool) {
    let id = lib.pinned();
    let mine = d.cx.update(|cx| notes::state::sharing(cx)).expect("the sharing");
    let ids = ["ada".to_owned(), "lin".to_owned()];
    let (m, i) = (mine.clone(), id.clone());
    d.cx.background_executor().spawn(async move { m.share(&i, &ids).expect("shared") }).await;
    d.rest(600).await;
    let sid = lib.shared_of(&id).expect("shared")["id"].as_str().expect("its id").to_owned();
    let (theirs, ada) = other(room, "ada");
    room.answer("ada", "POST", &format!("v1/notes/{sid}/accept"), None);
    let a = ada.clone();
    d.cx.background_executor().spawn(async move { a.reconcile() }).await;
    let hers = theirs.find_shared(&sid).expect("in her notes");
    let line = ada.join(&hers, Arc::new(|_| {})).expect("her line");
    d.rest(800).await;
    let texts = |l: &Library, id: &str| l.with_doc(id, |d| d.list().iter().map(|b| b.text.clone()).collect::<Vec<_>>().join(" | ")).unwrap_or_default();
    let (a, b) = (texts(lib, &id), texts(&theirs, &hers));
    d.expect("she has the note", b, &a);
    // She writes and points.
    let block = theirs.with_doc(&hers, |doc| {
        let b = doc.list()[3].clone();
        doc.text_insert(&b.id, 0, "Ada: ");
        b.id
    });
    let block = block.expect("a block");
    let c = theirs.with_doc(&hers, |doc| serde_json::json!({ "b": block, "a": doc.rel_pos(&block, 0, false), "h": doc.rel_pos(&block, 4, false) }));
    line.set_cursor(c);
    d.rest(500).await;
    let text = d.ed(|e, _, _| e.blocks()[3].text.clone());
    d.expect("what she writes is here", text, "Ada: Check the release notes");
    d.picture("together-1.png");
    if idle {
        // The line went and came back: she is on the screen at once, and nothing is drawn for her signs of life (every 15 s).
        room.cut(true);
        d.rest(300).await;
        room.cut(false);
        return d.still("a shared note with a friend in it", 17).await;
    }
    // The same sheet for everybody: a value hidden here is hidden there.
    d.ed(|e, window, cx| {
        e.focus(window, cx);
        (e.anchor, e.caret) = (Some(Pos { b: 9, at: 0 }), Pos { b: 9, at: 5 });
        e.toggle_hidden(cx);
    });
    d.rest(400).await;
    let hid = theirs.with_doc(&hers, |doc| format!("{:?}", doc.list()[9].hide)).unwrap_or_default();
    let own = d.ed(|e, _, _| format!("{:?}", e.blocks()[9].hide));
    d.expect("hidden here is hidden there", hid, &own);
    println!("       {own}");
    // A file put in here comes to her as one she can get.
    let png = std::fs::read(scratch_picture()).expect("picture");
    d.ed(|e, window, cx| e.paste_item(&ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, png)), window, cx));
    d.rest(1200).await;
    let file = theirs.with_doc(&hers, |doc| doc.list().iter().find_map(|b| b.file().cloned())).flatten().unwrap_or_default();
    println!("       her file: {file}");
    println!("       the server was asked: {:?}", room.asked());
    d.picture("together-2.png");
    // Her AI changes the note: said at the foot of mine.
    let (l, i) = (theirs.clone(), hers.clone());
    let done = d.cx.background_executor().spawn(async move { l.agent_apply(&i, "append", "- [ ] from her AI", "", "", "", "Codex").map(|a| a.op).map_err(|e| e.message) }).await;
    d.expect("her AI adds", format!("{done:?}"), "Ok(\"append\")");
    d.rest(900).await;
    d.picture("together-ai.png");
    // The network goes: what is typed here goes to her when it is back.
    room.cut(true);
    d.rest(4000).await;
    d.picture("together-cut1.png");
    d.ed(|e, _, _| (e.anchor, e.caret) = (None, Pos { b: 0, at: 0 }));
    d.write("Our ");
    d.rest(7000).await;
    d.picture("together-cut2.png");
    room.cut(false);
    // (The line tries again after longer and longer pauses.)
    let first = |theirs: &Arc<Library>| theirs.with_doc(&hers, |doc| doc.list()[0].text.clone()).unwrap_or_default();
    for _ in 0..30 {
        if first(&theirs).starts_with("Our") {
            break;
        }
        d.rest(1000).await;
    }
    let first = first(&theirs);
    d.expect("typed while offline, there when back", first, "Our Launch checklist");
    d.picture("together-back.png");
    // Ada leaves; the owner sees her go. Then the note is ended for all.
    drop(line);
    let a = ada.clone();
    let i = hers.clone();
    d.cx.background_executor().spawn(async move { a.leave(&i, false).expect("left") }).await;
    d.rest(600).await;
    let gone = theirs.brief(&hers).is_none().to_string();
    d.expect("left without a copy: nothing stays there", gone, "true");
    d.picture("together-3.png");
}

/// A picture of colours, for the notes.
fn scratch_picture() -> PathBuf {
    let at = PathBuf::from(std::env::var("ORBITERM_DATA_DIR").expect("data")).join("photo.png");
    let mut picture = image::RgbaImage::new(320, 180);
    for (x, y, p) in picture.enumerate_pixels_mut() {
        *p = image::Rgba([(x * 255 / 320) as u8, (y * 255 / 180) as u8, 140, 255]);
    }
    picture.save(&at).expect("picture");
    at
}

/// The time this thread worked, without what it waited for: the clock says little on a busy computer.
#[cfg(target_os = "macos")]
fn busy() -> Duration {
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: u32) -> u64;
    }
    const THREAD: u32 = 16;
    Duration::from_nanos(unsafe { clock_gettime_nsec_np(THREAD) })
}

#[cfg(not(target_os = "macos"))]
fn busy() -> Duration {
    Duration::ZERO
}

/// How long a key takes, drawing included, in a note of 5,000 lines.
fn keys(d: &mut Drive, lib: &Arc<Library>) {
    let _ = lib;
    d.ed(|e, window, cx| e.focus(window, cx));
    let run = |d: &mut Drive, what: &str, keys: &[&'static str], times: usize| {
        let mut all: Vec<Duration> = Vec::new();
        let mut own: Vec<Duration> = Vec::new();
        for i in 0..times {
            let k = key(keys[i % keys.len()]);
            let (t0, c0) = (Instant::now(), busy());
            d.on(|window, cx| {
                window.dispatch_keystroke(k, cx);
                window.draw(cx).clear(cx);
            });
            all.push(t0.elapsed());
            own.push(busy() - c0);
            // (The other tasks of the app get their turn, as between two real keys.)
            std::thread::sleep(Duration::from_millis(2));
        }
        let say = |mut v: Vec<Duration>| {
            v.sort();
            format!("median {:.2?}, 99 of 100 under {:.2?}, worst {:.2?}", v[times / 2], v[times * 99 / 100], v[times - 1])
        };
        println!("  {what} ({times} keys)\n     clock: {}\n     cpu:   {}", say(all), say(own));
    };
    let middle = d.ed(|e, _, _| e.blocks()[2500].id.clone());
    d.ed(|e, window, cx| e.jump_to(&middle, window, cx));
    run(d, "letters in the middle", &["a", "b", "c", "d", "space"], 1500);
    run(d, "Enter", &["enter"], 60);
    run(d, "Backspace over them", &["backspace"], 60);
    run(d, "arrows", &["down", "down", "up"], 300);
    run(d, "undo", &["cmd-z"], 20);
    run(d, "redo", &["cmd-shift-z"], 20);
    run(d, "letters again", &["x", "y"], 600);
}

/// Scratch notes: a page with every kind of block, a secret and a link; a long one; and a few others for the board.
fn seed(lib: &Arc<Library>, scene: &str) {
    if lib.cards().iter().any(|c| c.changed > 0.0) {
        return;
    }
    let text = if scene == "keys" {
        (0..5000).map(|i| format!("Line number {i} with some words to fill the row of the note a bit more.")).collect::<Vec<_>>().join("\n")
    } else {
        format!(
            "# Launch checklist\nPlain text with a [link](https://orbiterm.dev) and the key {SECRET} hidden.\n## Before shipping\n[ ] Check the release notes\n[x] Sign the build\n- A bullet item\n  - One under it\n1. First numbered\n2. Second numbered\n> Quote: ship small, ship often.\n```\ncargo build --release\nls -la\n```\n---\n### Later\nSome more text to finish the page."
        )
    };
    let put = |id: &str, text: &str| {
        let made = orbiterm_notes::markdown::from_text(text);
        lib.with_doc(id, |d| {
            let old: Vec<String> = d.list().into_iter().map(|b| b.id).collect();
            d.insert(old.last().map(String::as_str), &made);
            d.remove(&old);
        });
    };
    let first = lib.cards()[0].id.clone();
    put(&first, &text);
    if scene.starts_with("board") {
        let dir = PathBuf::from(std::env::var("ORBITERM_DATA_DIR").expect("data")).join("orbiterm-site");
        std::fs::create_dir_all(&dir).expect("folder");
        let site = (dir.to_str().expect("path"), "orbiterm-site");
        for (text, project) in [("Ideas\n- a map of every chat\n- party mode", Some(site)), ("Shopping\n[ ] milk\n[x] eggs", None), ("", None), ("## Talk\nTen minutes, three slides, one demo that always works.\n1. why\n2. how\n3. questions", Some(site))] {
            let id = lib.new_note(project);
            if !text.is_empty() {
                put(&id, text);
            }
        }
        let last = lib.cards()[1].id.clone();
        lib.set_ai_hidden(&last, true);
    }
    lib.save_now();
}
