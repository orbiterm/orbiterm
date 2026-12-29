//! The chats in a window of their own (Messages.swift): above the dashboard, where it was left, all of it on the dashboard's
//! display; out of the way while the dashboard has a menu open; shaking when a friend nudges you in it. It exists only while a
//! chat is open.

use crate::chat::ChatPage;
use crate::native::{self, Frame, Native};
use crate::parts::jolt;
use crate::rem;
use crate::store::{Messages, MessagesEvent};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t};
use orbiterm_ui::gradient::{Far, radial};
use orbiterm_ui::{self as ui, c, ca, mono};
use serde_json::json;
use std::time::{Duration, Instant};

const PLACE: &str = "chatWindowTopLeft";
const SIZE: &str = "chatWindowSize";
/// The see-through ring around the box, room for its glow; it is where the window is made larger or smaller.
const RING: f64 = 8.0;
const SMALLEST: (f64, f64) = (400.0, 400.0);
const FIRST: (f64, f64) = (740.0, 650.0);

/// The window is as much larger as the text is; its size is kept as it is at the usual text.
fn zoom(cx: &App) -> f64 {
    f64::from(rem(cx) / px(ui::TEXT))
}

struct Open {
    handle: AnyWindowHandle,
    page: Entity<ChatPage>,
    native: Option<Native>,
}

pub struct ChatWindow {
    store: Entity<Messages>,
    open: Option<Open>,
    main: Option<Native>,
    /// The dashboard has a menu open: the chat waits behind it.
    aside: bool,
    shake: Option<Task<()>>,
    save: Option<Task<()>>,
    _sub: Subscription,
}

struct Current(Entity<ChatWindow>);
impl Global for Current {}

/// Ties the window to the store: from here on `Messages::open` shows it, and closing the last chat closes it. Once, after
/// `Messages::init`.
pub fn start(cx: &mut App) -> Entity<ChatWindow> {
    if let Some(c) = cx.try_global::<Current>() {
        return c.0.clone();
    }
    let store = Messages::init(cx);
    let me = cx.new(|cx| ChatWindow {
        _sub: cx.subscribe(&store, |this: &mut ChatWindow, _, ev: &MessagesEvent, cx| match ev {
            MessagesEvent::Open(_) => this.show(cx),
            MessagesEvent::Friends => this.follow(cx),
            MessagesEvent::Shake(_) => this.nudged(cx),
            _ => {}
        }),
        store,
        open: None,
        main: None,
        aside: false,
        shake: None,
        save: None,
    });
    let quit = me.downgrade();
    cx.on_app_quit(move |cx| {
        let _ = quit.update(cx, |w, cx| w.save.take().map(|_| w.keep(cx)));
        async {}
    })
    .detach();
    // Taken away whole by the app: its chats close too, else it would never come back.
    let gone = me.downgrade();
    cx.on_window_closed(move |cx, id| {
        let _ = gone.update(cx, |w, cx| {
            if w.open.take_if(|o| o.handle.window_id() == id).is_some() {
                (w.shake, w.save) = (None, None);
                w.store.update(cx, |m, cx| {
                    m.set_seen(false, cx);
                    m.close_all(cx);
                });
            }
        });
    })
    .detach();
    cx.set_global(Current(me.clone()));
    me
}

fn current(cx: &App) -> Option<Entity<ChatWindow>> {
    Some(cx.try_global::<Current>()?.0.clone())
}

/// Opens the chat with a friend (none: the one that was open, else somebody with unread messages), in front.
pub fn open(friend: Option<&str>, cx: &mut App) {
    if let Some(me) = current(cx) {
        let store = me.read(cx).store.clone();
        store.update(cx, |m, cx| _ = m.open(friend, cx));
    }
}

/// Whether this is the chat's window.
pub fn is(window: AnyWindowHandle, cx: &App) -> bool {
    current(cx).is_some_and(|me| me.read(cx).handle() == Some(window))
}

/// Closes the chat in front, the window with the last one (⌘W, when the app binds that key itself). False when `window` is
/// another one.
pub fn close_tab(window: AnyWindowHandle, cx: &mut App) -> bool {
    if !is(window, cx) {
        return false;
    }
    if let Some(store) = Messages::global(cx) {
        store.update(cx, |m, cx| {
            if let Some(id) = m.front.clone() {
                m.close(&id, cx);
            }
        });
    }
    true
}

/// The dashboard: the chat stays above it, on its display. Call it when that window opens, and when it comes to the front.
pub fn set_main(window: &Window, cx: &mut App) {
    let native = Native::of(window);
    if let Some(me) = current(cx) {
        me.update(cx, |w, cx| {
            w.main = native;
            w.pin(cx);
        });
    }
}

/// The dashboard opened a menu over itself, or closed it: the chat steps out of its way, and comes back.
pub fn step_aside(aside: bool, cx: &mut App) {
    if let Some(me) = current(cx) {
        me.update(cx, |w, cx| w.step(aside, cx));
    }
}

impl ChatWindow {
    pub fn page(&self) -> Option<Entity<ChatPage>> {
        self.open.as_ref().map(|o| o.page.clone())
    }

    pub fn handle(&self) -> Option<AnyWindowHandle> {
        self.open.as_ref().map(|o| o.handle)
    }

    fn native(&self) -> Option<Native> {
        self.open.as_ref()?.native.clone()
    }

    /// The last chat was closed: the window goes.
    fn follow(&mut self, cx: &mut Context<Self>) {
        if self.store.read(cx).tabs.is_empty()
            && let Some(o) = self.open.take()
        {
            (self.shake, self.save) = (None, None);
            self.store.update(cx, |m, cx| m.set_seen(false, cx));
            cx.defer(move |cx| _ = o.handle.update(cx, |_, window, _| window.remove_window()));
        }
    }

    fn pin(&self, cx: &App) {
        if let (Some(own), Some(main), false) = (self.native(), self.main.clone(), self.aside) {
            native::later(cx, move || own.pin(&main));
        }
    }

    fn step(&mut self, aside: bool, cx: &mut Context<Self>) {
        if self.aside == aside {
            return;
        }
        self.aside = aside;
        self.shake = None;
        let Some(own) = self.native() else { return };
        let main = self.main.clone();
        native::later(cx, move || {
            if aside {
                return own.hide();
            }
            own.show();
            if let Some(m) = main {
                own.pin(&m);
            }
        });
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        if self.open.is_some() {
            return self.front(cx);
        }
        // An event of the store: its window opens once the update that opened the chat is over.
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |w, cx| w.make(cx));
        })
        .detach();
    }

    fn make(&mut self, cx: &mut Context<Self>) {
        if self.open.is_some() || self.store.read(cx).tabs.is_empty() {
            return;
        }
        let (place, zoom) = (self.place(cx), zoom(cx));
        let (store, me) = (self.store.clone(), cx.weak_entity());
        store.update(cx, |m, cx| m.load_me(cx));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.0), px(0.0)), size(px((place.width + 2.0 * RING) as f32), px((place.height + 2.0 * RING) as f32))))),
            titlebar: Some(TitlebarOptions { title: Some(t("messages.chat.windowTitle").into()), appears_transparent: true, traffic_light_position: None }),
            focus: false,
            show: false,
            is_minimizable: false,
            window_min_size: Some(size(px((SMALLEST.0 * zoom + 2.0 * RING) as f32), px((SMALLEST.1 * zoom + 2.0 * RING) as f32))),
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let mut made = None;
        let handle = cx.open_window(options, |window, cx| {
            let page = cx.new(|cx| ChatPage::in_window(store.clone(), window, cx));
            let native = Native::of(window);
            if let Some(n) = &native {
                n.bare();
                n.frost(RING, 10.0);
            }
            made = Some((page.clone(), native));
            let frame = cx.new(|cx| ChatRoot::new(page, store, me, window, cx));
            cx.new(|cx| gpui_base::Root::new(frame, window, cx))
        });
        let (Ok(handle), Some((page, native))) = (handle, made) else { return };
        if let Some(n) = native.clone() {
            native::later(cx, move || n.set_frame(Frame { left: place.left - RING, top: place.top - RING, width: place.width + 2.0 * RING, height: place.height + 2.0 * RING }));
        }
        self.open = Some(Open { handle: handle.into(), page, native });
        self.front(cx);
    }

    /// Where it was left, if that is on the dashboard's display; else the middle of it. Always all of it there.
    fn place(&self, cx: &App) -> Frame {
        let pair = |key: &str| {
            let v = prefs::get(key)?;
            Some((v.get(0)?.as_f64()?, v.get(1)?.as_f64()?))
        };
        let (width, height) = pair(SIZE).map_or(FIRST, |(w, h)| (w.max(SMALLEST.0), h.max(SMALLEST.1)));
        let (width, height) = (width * zoom(cx), height * zoom(cx));
        let Some(area) = Native::area(self.main.as_ref()) else { return Frame { left: 0.0, top: 0.0, width, height } };
        let up = if cfg!(target_os = "macos") { -1.0 } else { 1.0 };
        let left = pair(PLACE).map(|(x, y)| (x + RING, y * up + RING)).filter(|(x, y)| {
            let (x, y) = (x + 40.0, y + 20.0);
            x >= area.left - 40.0 && x <= area.left + area.width + 40.0 && y >= area.top - 40.0 && y <= area.top + area.height + 40.0
        });
        let (left, top) = left.unwrap_or((area.left + (area.width - width) / 2.0, area.top + (area.height - height) / 2.0));
        Frame { left, top, width, height }.within(area)
    }

    fn front(&mut self, cx: &mut Context<Self>) {
        // While the dashboard has a menu open, a chat opened from elsewhere waits for it to close.
        let Some(o) = self.open.as_ref().filter(|_| !self.aside) else { return };
        if orbiterm_base::paths::hidden() {
            return;
        }
        let (handle, main, own) = (o.handle, self.main.clone(), o.native.clone());
        cx.spawn(async move |_, cx| {
            if let (Some(own), Some(main)) = (own, main) {
                own.pin(&main);
            }
            let _ = handle.update(cx, |_, window, cx| {
                cx.activate(true);
                window.activate_window();
            });
        })
        .detach();
    }

    /// It was moved or made larger: kept a moment after the last change.
    fn moved(&mut self, cx: &mut Context<Self>) {
        if self.shake.is_some() || self.open.is_none() {
            return;
        }
        self.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            let _ = this.update(cx, |w, cx| {
                w.save = None;
                w.keep(cx);
            });
        }));
    }

    fn keep(&self, cx: &App) {
        let Some(f) = self.native().filter(Native::visible).map(|n| n.frame()) else { return };
        let up = if cfg!(target_os = "macos") { -1.0 } else { 1.0 };
        prefs::set(PLACE, json!([f.left, f.top * up]));
        prefs::set(SIZE, json!([((f.width - 2.0 * RING) / zoom(cx)).round(), ((f.height - 2.0 * RING) / zoom(cx)).round()]));
    }

    /// A friend whose chat is open here nudged you, in front or behind: the window buzzes.
    fn nudged(&mut self, cx: &mut Context<Self>) {
        let s = self.store.read(cx);
        if !s.seen || s.dnd() || s.held || self.shake.is_some() || native::reduce_motion() {
            return;
        }
        let Some(own) = self.native().filter(|n| n.shakeable() && !self.aside) else { return };
        let (from, began) = (own.frame(), Instant::now());
        self.shake = Some(cx.spawn(async move |this, cx| {
            let mut last = from;
            // Dragged, resized or gone meanwhile: it ends there.
            while let Some((x, y)) = jolt(began.elapsed()).filter(|_| own.shakeable() && own.frame() == last && !native::button_held()) {
                last = Frame { left: from.left + f64::from(x.round()), top: from.top + f64::from(y.round()), ..from };
                own.set_frame(last);
                last = own.frame(); // what is really there (Windows rounds to whole pixels)
                if this.update(cx, |w, cx| w.store.read(cx).held).unwrap_or(true) {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(8)).await;
            }
            if own.frame() == last {
                own.set_frame(from);
            }
            let _ = this.update(cx, |w, _| w.shake = None);
        }));
    }
}

/// The window's own root: the page, and what the app draws over any window.
struct ChatRoot {
    page: Entity<ChatPage>,
    title: String,
    _subs: [Subscription; 4],
}

impl ChatRoot {
    fn new(page: Entity<ChatPage>, store: Entity<Messages>, me: WeakEntity<ChatWindow>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (bounds, active) = (me.clone(), me);
        let closing = store.clone();
        // Closed by the system (Alt+F4, the menu): its chats close.
        window.on_window_should_close(cx, move |_, cx| {
            closing.update(cx, |m, cx| m.close_all(cx));
            false
        });
        ChatRoot {
            page,
            title: t("messages.chat.windowTitle"),
            _subs: [
                cx.observe_window_visibility(window, {
                    let store = store.clone();
                    move |_, seen, _, cx| store.update(cx, |m, cx| m.set_seen(seen.is_visible(), cx))
                }),
                cx.observe_window_bounds(window, move |_, _, cx| _ = bounds.update(cx, |w, cx| w.moved(cx))),
                cx.observe_window_activation(window, move |_, window, cx| {
                    if window.is_window_active() {
                        let _ = active.update(cx, |w, cx| w.pin(cx));
                    }
                }),
                cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            ],
        }
    }
}

impl Render for ChatRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(rem(cx));
        // The window's name follows a change of language.
        let title = t("messages.chat.windowTitle");
        if self.title != title {
            window.set_window_title(&title);
            self.title = title;
        }
        // --glass-a: the box lets 20% through; on the Mac the system's frost lies under it.
        let a = 0.8;
        div().relative().size_full().p(px(RING as f32)).child(
            div()
                .relative()
                .size_full()
                .rounded(px(10.0))
                .child(radial((0.5, 0.0), Far::Parts(1.3, 1.0), vec![(0.0, ca("panel", a)), (0.55, ca("surface", a)), (1.0, ca("bg", a))], 10.0))
                // The glow, `0 0 26px` of the accent at .32: outside the box only.
                .shadow(vec![BoxShadow { color: ca("accent", 0.32), offset: point(px(0.0), px(0.0)), blur_radius: px(26.0), spread_radius: px(0.0), inset: false }])
                .text_color(c("txt"))
                .text_size(ui::em(1.0))
                .font_family(mono())
                .child(self.page.clone())
                .child(ui::edge::turning(6.0, 10.0, 1.5))
                .children(ui::layer::layers(window, cx))
                .children(ui::ask::layer(window, cx)),
        )
    }
}
