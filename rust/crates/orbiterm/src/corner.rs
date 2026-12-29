//! The cards in the screen's corner: messages, a chat that waits for you, a new version. One window holds them all; it is as
//! large as what it shows, and off the screen while there is nothing.

use crate::panel::{self, Native, Spot};
use crate::ui::{c, em, mono};
use crate::watch::{Watch, WatchEvent};
use crate::window::{in_main, quietly};
use crate::{joins, look, ui};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::prefs;
use orbiterm_ui_community::inbox;
use orbiterm_ui_community::welcome::update::{NoticeEvent as BuildEvent, Notices, open_update};
use orbiterm_ui_messages::notice::{NoticeEvent, NoticeStack, WIDTH_EM};
use orbiterm_ui_messages::store::{Messages, MessagesEvent};
use orbiterm_ui_moments::{Corner as Cards, MomentEvent, Moments};

pub struct Corner {
    messages: Entity<NoticeStack>,
    builds: Entity<Notices>,
    moments: Option<Entity<Cards>>,
    native: Option<Native>,
    /// The widest card in it now, in em.
    wide: f32,
    /// The height on the screen; 0 while it is off it.
    height: Pixels,
    _subs: Vec<Subscription>,
}

struct Open(WeakEntity<Corner>, AnyWindowHandle);
impl Global for Open {}

/// Makes the window, off the screen. Once the line to the server is there.
pub fn init(cx: &mut App) {
    let made = cx.open_window(panel::options(size(px(420.0), px(2.0))), |window, cx| {
        let view = cx.new(|cx| Corner::new(window, cx));
        cx.set_global(Open(view.downgrade(), window.window_handle()));
        view
    });
    if let Err(e) = made {
        tracing::error!("cannot make the corner's window: {e:#}");
    }
}

/// Whether this is the corner's window: a reply typed in it doesn't bring the user to the app.
pub fn is(window: AnyWindowHandle, cx: &App) -> bool {
    cx.try_global::<Open>().is_some_and(|o| o.1 == window)
}

/// A newer build than the last run's: it came by itself, maybe while the user was away. The card says so once, its notes stay
/// unread until they are opened.
pub fn after_update(cx: &mut App) {
    let build = i64::from(crate::server::build());
    if build == 0 {
        return;
    }
    let kept = |key: &str| prefs::number(key).unwrap_or(0.0) as i64;
    let last = kept("lastRunBuild");
    if last > 0 && build > last {
        prefs::set(UNREAD, build);
        updated(crate::server::VERSION, build, cx);
    }
    prefs::set("lastRunBuild", build);
    let inbox = inbox::Model::global(cx);
    if kept(UNREAD) > 0 {
        inbox.update(cx, |m, cx| m.set_whats_new_unread(true, cx));
    }
    cx.subscribe(&inbox, |_, event: &inbox::ModelEvent, _| {
        if matches!(event, inbox::ModelEvent::WhatsNewRead) {
            prefs::remove(UNREAD);
        }
    })
    .detach();
}

/// The build whose notes weren't opened yet.
const UNREAD: &str = "whatsNewUnread";

/// A version that came by itself: the card says so.
fn updated(version: &str, build: i64, cx: &mut App) {
    if let Some(corner) = cx.try_global::<Open>().and_then(|o| o.0.upgrade()) {
        let builds = corner.read(cx).builds.clone();
        builds.update(cx, |b, cx| b.updated(version, build, cx));
        inbox::Model::global(cx).update(cx, |m, cx| m.set_whats_new_unread(true, cx));
    }
}

impl Corner {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = Messages::init(cx);
        let messages = cx.new(|cx| NoticeStack::new(store.clone(), window, cx));
        let builds = cx.new(Notices::new);
        let watch = Watch::global(cx);
        let cards = Moments::global(cx);
        let moments = cards.clone().map(|m| cx.new(|cx| Cards::new(m, cx)));
        let mut subs = vec![
            cx.observe(&messages, |this, messages, cx| {
                // A chat that waits or a reply being typed: the other cards wait for it.
                let held = messages.read(cx).holds();
                if let Some(m) = Moments::global(cx) {
                    m.update(cx, |m, cx| m.set_hold(held, cx));
                }
                this.changed(cx);
            }),
            cx.observe(&builds, |this, _, cx| this.changed(cx)),
            cx.subscribe(&store, |this, store, event: &MessagesEvent, cx| {
                if matches!(event, MessagesEvent::Friends) {
                    let quiet = store.read(cx).dnd();
                    this.builds.update(cx, |b, _| b.quiet = quiet);
                }
            }),
            cx.subscribe(&messages, |_, _, event: &NoticeEvent, cx| match event {
                NoticeEvent::Open(friend) => {
                    let friend = friend.clone();
                    in_main(cx, move |window, cx| joins::chat_with(&friend, window, cx));
                }
                NoticeEvent::Chat(id) if crate::window::show_outside(id, cx) => {}
                NoticeEvent::Chat(id) => {
                    let id = id.clone();
                    // The chat's own window comes up, not the dashboard.
                    quietly(cx, move |window, cx| ui::pages::open_chat(&id, window, cx));
                }
                _ => {}
            }),
            cx.subscribe(&builds, |_, _, event: &BuildEvent, cx| match event {
                BuildEvent::OpenUpdate => in_main(cx, open_update),
                BuildEvent::OpenWhatsNew => in_main(cx, joins::whats_new),
            }),
            cx.subscribe_in(&watch, window, |this, _, event: &WatchEvent, window, cx| {
                this.messages.clone().update(cx, |m, cx| match event {
                    WatchEvent::Wait(w) => m.wait(w.clone(), window, cx),
                    WatchEvent::Over(id) => m.wait_over(id, window, cx),
                });
            }),
        ];
        if let Some(m) = &cards {
            subs.push(cx.subscribe(m, |this, _, event: &MomentEvent, cx| {
                match event {
                    MomentEvent::Show { size } => this.wide = size.0,
                    MomentEvent::Hide => this.wide = 0.0,
                    _ => return,
                }
                this.changed(cx);
            }));
        }
        Corner { messages, builds, moments, native: Native::of(window), wide: 0.0, height: px(0.0), _subs: subs }
    }

    /// Something in it changed: on the screen it is drawn, and so measured, again; off it, it comes up as a line to be drawn.
    fn changed(&mut self, cx: &mut Context<Self>) {
        if self.height == px(0.0) {
            self.stand(px(1.0), cx);
        }
        cx.notify();
    }

    fn stand(&mut self, height: Pixels, cx: &mut Context<Self>) {
        self.height = height;
        let Some(native) = self.native.clone() else { return };
        if height == px(0.0) {
            return panel::later(cx, move || native.hide());
        }
        let size = size(self.width(), height);
        let main = panel::beside(cx);
        panel::later(cx, move || native.place(Spot::BottomRight, size, main.as_ref()));
    }

    fn width(&self) -> Pixels {
        px((ui::TEXT * look::ui_scale() * WIDTH_EM.max(self.wide)).ceil())
    }
}

impl Render for Corner {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(ui::TEXT * look::ui_scale()));
        let this = cx.entity().downgrade();
        let (width, stands) = (self.width(), self.height);
        div().size_full().relative().text_color(c("txt")).text_size(em(1.0)).font_family(mono()).child(
            div()
                .absolute()
                .bottom_0()
                .right_0()
                .w(width)
                .flex()
                .flex_col()
                .items_end()
                .child(self.builds.clone())
                .child(self.messages.clone())
                .children(self.moments.clone())
                .child(
                    canvas(
                        move |bounds, _, cx| {
                            let height = bounds.size.height.ceil();
                            if height != stands {
                                cx.defer(move |cx| {
                                    let _ = this.update(cx, |this, cx| this.stand(height, cx));
                                });
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                ),
        )
    }
}

