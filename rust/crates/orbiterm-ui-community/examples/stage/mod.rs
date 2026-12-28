//! What the picture programs share: the hidden window, a made-up server, and the acts of a made-up person.
//!
//! `ATALAY_API_URL=http://127.0.0.1:<port>` signs in to a made-up server there. `ACTS` is played before the picture, one act
//! after another, split by `;`: `click x y`, `twice x y` (two clicks with no draw between them), `hold x y`, `move x y`, `scroll x y lines`,
//! `key cmd-enter`, `type words`, `wait ms`, `shot file.png`.
#![allow(dead_code)]

use gpui::*;
use orbiterm_cloud::client::{About, AccessKey, Client, Signer, api_url};
use orbiterm_cloud::cloud::{Cloud, PlainHost};
use orbiterm_ui::{ask, c, em, layer, mono, online::Online};
use std::sync::Arc;
use std::time::Duration;

/// A screen with what lies over it, as the app's window draws them.
struct Stage(AnyView);

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .bg(c("bg"))
            .text_color(c("txt"))
            .text_size(em(1.0))
            .font_family(mono())
            .child(self.0.clone())
            .children(layer::layers(window, cx))
            .children(ask::layer(window, cx))
    }
}

pub fn server(cx: &mut App) {
    if std::env::var("ATALAY_API_URL").is_err() {
        return;
    }
    let base = api_url();
    assert!(base.as_str().starts_with("http://127.0.0.1:"), "not a local server");
    let client = Client::with(base, About::new("0.40.0", 40), Signer::with_key("k", b"s"), AccessKey::none());
    client.set_token(Some("test-token"));
    let (cloud, news) = Cloud::with_client(client, Arc::new(PlainHost));
    Online::init(cloud, news, cx);
    Online::global(cx).unwrap().update(cx, |o, _| o.state.registered = Some(true));
}

/// Opens a hidden window with `view` in it, plays the acts, saves the picture and quits.
pub fn show<V: Render>(out: String, w: f32, h: f32, cx: &mut App, view: impl FnOnce(&mut Window, &mut App) -> Entity<V>) {
    let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
    let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
    let window: AnyWindowHandle = cx
        .open_window(options, |window, cx| {
            window.set_rem_size(px(orbiterm_ui::TEXT));
            let view = view(window, cx).into();
            let stage = cx.new(|_| Stage(view));
            cx.new(|cx| gpui_base::Root::new(stage, window, cx))
        })
        .expect("window")
        .into();
    cx.spawn(async move |cx| {
        wait(800, window, cx).await;
        for act in std::env::var("ACTS").unwrap_or_default().split(';').map(str::trim).filter(|a| !a.is_empty()) {
            let (what, rest) = act.split_once(' ').unwrap_or((act, ""));
            let n: Vec<f32> = rest.split(' ').filter_map(|x| x.parse().ok()).collect();
            let at = || point(px(n[0]), px(n[1]));
            match what {
                "click" => click(at(), 1, window, cx),
                "twice" => (click(at(), 1, window, cx), click(at(), 2, window, cx)).1,
                "hold" => {
                    press(at(), 1, window, cx);
                    wait(1400, window, cx).await;
                    send(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at(), click_count: 1, ..Default::default() }), window, cx);
                }
                "move" => send(PlatformInput::MouseMove(MouseMoveEvent { position: at(), ..Default::default() }), window, cx),
                "scroll" => send(PlatformInput::Scroll(ScrollEvent { position: at(), delta: ScrollDelta::Lines(point(0.0, n[2])), ..Default::default() }), window, cx),
                "key" => key(rest, window, cx),
                "type" => rest.chars().for_each(|c| key(&if c == ' ' { "space".to_owned() } else { c.to_string() }, window, cx)),
                "wait" => wait(n[0] as u64, window, cx).await,
                "shot" => save(rest, window, cx),
                _ => panic!("no such act: {act}"),
            }
            wait(100, window, cx).await;
        }
        save(&out, window, cx);
        cx.update(|cx| cx.quit());
    })
    .detach();
}

async fn wait(ms: u64, window: AnyWindowHandle, cx: &mut AsyncApp) {
    for _ in 0..ms.div_ceil(50) {
        cx.background_executor().timer(Duration::from_millis(50)).await;
        let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
    }
}

fn send(event: PlatformInput, window: AnyWindowHandle, cx: &mut AsyncApp) {
    let _ = window.update(cx, |_, window, cx| window.dispatch_event(event, cx));
}

fn click(position: Point<Pixels>, click_count: usize, window: AnyWindowHandle, cx: &mut AsyncApp) {
    press(position, click_count, window, cx);
    send(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, click_count, ..Default::default() }), window, cx);
}

fn press(position: Point<Pixels>, click_count: usize, window: AnyWindowHandle, cx: &mut AsyncApp) {
    send(PlatformInput::MouseMove(MouseMoveEvent { position, ..Default::default() }), window, cx);
    send(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position, click_count, ..Default::default() }), window, cx);
}

fn key(name: &str, window: AnyWindowHandle, cx: &mut AsyncApp) {
    let Ok(stroke) = Keystroke::parse_with_os(name, OperatingSystem::Mac) else { panic!("no such key: {name}") };
    let _ = window.update(cx, |_, window, cx| window.dispatch_keystroke(stroke, cx));
}

fn save(out: &str, window: AnyWindowHandle, cx: &mut AsyncApp) {
    let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
    image.save(out).expect("png");
}
