//! Draws the welcome, the update window, what's new, the tips, the update button and the corner's notes to a PNG without
//! showing a window: `shot_welcome out.png theme lang width height scene`, made-up data, nothing from the server.
//! Scenes: pick name email code github newname update updating whatsnew tips button notices

use gpui::*;
use orbiterm_base::now_ms;
use orbiterm_cloud::cloud::{State, Updating};
use orbiterm_cloud::feed::ReleaseNotes;
use orbiterm_cloud::updates::Release;
use orbiterm_ui::online::OnlineEvent;
use orbiterm_ui::{self as ui, c, em};
use orbiterm_ui_community::welcome::notes::Keys;
use orbiterm_ui_community::welcome::update::{Notices, UpdateButton, UpdateDialog};
use orbiterm_ui_community::welcome::welcome::{Step, Welcome};
use orbiterm_ui_community::welcome::whatsnew::{TipsDialog, WhatsNewDialog};
use std::time::Duration;

struct Scene(AnyView, bool);

impl Render for Scene {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let d = div().size_full().relative().bg(c("bg")).text_color(c("txt")).text_size(em(1.0)).font_family(ui::mono());
        if self.1 {
            d.child(div().absolute().inset_0().flex().items_center().justify_center().child(self.0.clone()))
        } else {
            d.child(self.0.clone())
        }
    }
}

const NOTES: &str = "- Roadmap: vote for what comes next, right in the app. Thanks to @octocat\n- Codex: faster session list (https://orbiterm.dev/changes)\n- Windows: new installer\n- Notes keep their place when you reopen the app (Mac)\n- Fixes: the update button now says when XP is paused (Windows only)\n- Terminal: smoother scrolling in long chats\n";

fn state() -> State {
    State {
        update: Some(Release { build: 44, version: "0.41.0".into(), notes: NOTES.into(), ..Default::default() }),
        update_ready: true,
        ..Default::default()
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("shot_welcome out.png theme lang width height scene");
    let theme = args.next().unwrap_or_default();
    let lang = args.next().unwrap_or_else(|| "en".into());
    let w: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let scene = args.next().unwrap_or_else(|| "pick".into());
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        ui::init(cx);
        orbiterm_base::themes::preview(&theme);
        orbiterm_base::i18n::set(&lang);
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let window = cx
            .open_window(options, |window, cx| {
                window.set_rem_size(px(12.5));
                let (view, centre): (AnyView, bool) = match scene.as_str() {
                    "pick" | "name" | "email" | "code" | "github" | "newname" => {
                        let v = cx.new(|cx| Welcome::new(window, cx));
                        let step = match scene.as_str() {
                            "name" => Step::Name,
                            "email" => Step::Email,
                            "code" => Step::Code,
                            "github" => Step::Github,
                            "newname" => Step::NewName,
                            _ => Step::Pick,
                        };
                        v.update(cx, |v, cx| {
                            v.account = Some(orbiterm_cloud::account::AccountInfo { signed_in: true, github: Some("octocat".into()), email_hint: if scene == "newname" { Some("me@example.com".into()) } else { None }, ..Default::default() });
                            v.show(step, window, cx);
                        });
                        (v.into(), false)
                    }
                    "update" => (cx.new(|cx| UpdateDialog::new(state(), Some(state()), window, cx)).into(), true),
                    "updating" => {
                        let mut s = state();
                        s.updating = Some(Updating::Downloading("0.41.0".into()));
                        s.update_progress = Some(0.42);
                        (cx.new(|cx| UpdateDialog::new(s.clone(), Some(s), window, cx)).into(), true)
                    }
                    "whatsnew" => {
                        let r = ReleaseNotes { build: 44, version: "0.41.0".into(), notes: NOTES.into(), published_at: "2026-12-27T10:00:00Z".into() };
                        (cx.new(|cx| WhatsNewDialog::new(r, &["Roadmap voting".to_owned(), "Dark mode for notes".to_owned()], cx)).into(), true)
                    }
                    "tips" => {
                        let keys = Keys { labels: vec![("copyReply".into(), "⇧⌘C".into()), ("undoClose".into(), "⇧⌘T".into()), ("keyboardShortcuts".into(), "⌘/".into())], fingers: Some(4) };
                        (cx.new(|cx| TipsDialog::new(&keys, cx)).into(), true)
                    }
                    "button" => {
                        let a = cx.new(|cx| {
                            let mut b = UpdateButton::new(cx);
                            b.over = Some(state());
                            b
                        });
                        let b = cx.new(|cx| {
                            let mut b = UpdateButton::new(cx);
                            b.over = Some(State { xp_paused: true, ..state() });
                            b
                        });
                        let d = cx.new(|cx| {
                            let mut b = UpdateButton::new(cx);
                            b.over = Some(State { updating: Some(Updating::Downloading("0.41.0".into())), update_progress: Some(0.42), ..state() });
                            b
                        });
                        (cx.new(|_| Row(vec![a.into(), b.into(), d.into()], false)).into(), false)
                    }
                    _ => {
                        let n = cx.new(|cx| {
                            let mut n = Notices::new(cx);
                            n.take(&OnlineEvent::UpdateReady { version: "0.41.0".into(), forced: false }, cx);
                            n
                        });
                        let m = cx.new(|cx| {
                            let mut n = Notices::new(cx);
                            n.take(&OnlineEvent::ForceWarning { version: "0.41.0".into(), at_ms: now_ms() + 300_000.0 }, cx);
                            n
                        });
                        let u = cx.new(|cx| {
                            let mut n = Notices::new(cx);
                            n.set_updated_demo("0.41.0", vec!["Roadmap: vote for what comes next".into(), "Codex: faster session list".into(), "Terminal: smoother scrolling".into()], cx);
                            n
                        });
                        (cx.new(|_| Row(vec![n.into(), u.into(), m.into()], true)).into(), false)
                    }
                };
                cx.new(|_| Scene(view, centre))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        cx.spawn(async move |cx| {
            for _ in 0..12 {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            }
            let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
            image.save(&out).expect("png");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

struct Row(Vec<AnyView>, bool);
impl Render for Row {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let d = div().flex().gap(px(16.0)).p(px(20.0));
        (if self.1 { d.flex_col() } else { d }).children(self.0.clone())
    }
}
