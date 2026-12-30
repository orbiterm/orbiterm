//! The cards in the screen's corner: messages, a chat that waits for you or finished, a new version. One window holds them all; it is
//! as large as what it shows with room for its glow, and off the screen while there is nothing.

use crate::panel::{self, Native, Spot};
use crate::ui::notice::ROOM;
use crate::ui::{c, em, mono, pt};
use crate::watch::{Watch, WatchEvent};
use crate::window::{in_main, quietly};
use crate::{joins, ui};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::prefs;
use orbiterm_ui_community::inbox;
use orbiterm_ui_community::welcome::notices::{NoticeEvent as BuildEvent, Notices};
use orbiterm_ui_messages::native::{self, Frost};
use orbiterm_ui_messages::notice::{NoticeEvent, NoticeStack, WIDTH_EM};
use orbiterm_ui_messages::store::{Messages, MessagesEvent};
use orbiterm_ui_moments::{Corner as Cards, MomentEvent, Moments};

pub struct Corner {
    messages: Entity<NoticeStack>,
    builds: Entity<Notices>,
    moments: Option<Entity<Cards>>,
    native: Option<Native>,
    /// The system's frost under the card, and whether it shows.
    frost: Option<Frost>,
    frosted: bool,
    /// The widest card in it now, in em.
    wide: f32,
    /// What the cards take on the screen; nothing while the window is off it.
    stands: Size<Pixels>,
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
            cx.observe_in(&messages, window, |this, _, window, cx| this.turn(window, cx)),
            cx.observe_in(&builds, window, |this, _, window, cx| this.turn(window, cx)),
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
                BuildEvent::OpenUpdate => in_main(cx, orbiterm_ui_settings::open_update),
                BuildEvent::OpenWhatsNew => in_main(cx, joins::whats_new),
            }),
            cx.subscribe_in(&watch, window, |this, _, event: &WatchEvent, window, cx| {
                this.messages.clone().update(cx, |m, cx| match event {
                    WatchEvent::Wait(w) => m.wait(w.clone(), window, cx),
                    WatchEvent::Over(id) => m.wait_over(id, window, cx),
                    WatchEvent::Done(w) => m.done(w.clone(), window, cx),
                    WatchEvent::DoneOver(id) => m.done_over(id, window, cx),
                });
            }),
            cx.intercept_keystrokes(esc(&messages, window, true)),
            cx.observe_keystrokes({
                let mut esc = esc(&messages, window, false);
                move |_, ev, window, cx| esc(ev, window, cx)
            }),
        ];
        if let Some(m) = &cards {
            subs.push(cx.subscribe_in(m, window, |this, _, event: &MomentEvent, window, cx| {
                match event {
                    MomentEvent::Show { size } => this.wide = size.0,
                    MomentEvent::Hide => this.wide = 0.0,
                    MomentEvent::Clash => return this.messages.update(cx, |m, cx| m.step_back(cx)),
                    MomentEvent::Takeover { .. } | MomentEvent::Alarm { .. } => return this.let_done(window, cx),
                    _ => return,
                }
                this.let_done(window, cx);
                let covered = !matches!(event, MomentEvent::Hide);
                this.messages.update(cx, |m, _| m.covered = covered);
                this.changed(cx);
            }));
        }
        let frost = native::Native::of(window).and_then(|n| n.frost(f64::from(room().as_f32()), 10.0));
        Corner { messages, builds, moments, native: Native::of(window), frost, frosted: true, wide: 0.0, stands: Size::default(), _subs: subs }
    }

    /// One card stands at a time, as in the page: a required restart, then the messages, then the moments, which wait behind both;
    /// the other notes about a build show again once none of them is up.
    fn turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let restarting = self.builds.read(cx).restarting();
        if restarting {
            self.messages.update(cx, |m, cx| m.step_back(cx));
        }
        let held = self.messages.read(cx).stands() || restarting;
        if let Some(m) = Moments::global(cx) {
            m.update(cx, |m, cx| m.set_hold(held, cx));
        }
        self.let_done(window, cx);
        self.changed(cx);
    }

    /// The card of a chat that finished comes after all the others, but for those that stay until they are closed: it goes over them.
    fn let_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let builds = self.builds.read(cx);
        let behind = builds.restarting() || builds.passing() || Moments::global(cx).is_some_and(|m| m.read(cx).first());
        self.messages.update(cx, |m, cx| m.set_behind(behind, window, cx));
    }

    /// Something in it changed: on the screen it is drawn, and so measured, again; off it, it comes up as a line to be drawn.
    fn changed(&mut self, cx: &mut Context<Self>) {
        if self.stands.height == px(0.0) {
            self.stand(size(px(1.0), px(1.0)), cx);
        }
        cx.notify();
    }

    fn stand(&mut self, cards: Size<Pixels>, cx: &mut Context<Self>) {
        self.stands = cards;
        let Some(native) = self.native.clone() else { return };
        if cards.height == px(0.0) {
            return panel::later(cx, move || native.hide());
        }
        let whole = cards.map(|v| v + room() * 2.0);
        let main = panel::beside(cx);
        panel::later(cx, move || native.place(Spot::BottomRight, whole, main.as_ref()));
    }

    /// The frost comes with a card, and goes as soon as the card begins to leave.
    fn frost(&mut self, cx: &mut Context<Self>) {
        let on = self.messages.read(cx).stands() || self.builds.read(cx).stands() || self.moments.as_ref().and_then(|_| Moments::global(cx)).is_some_and(|m| m.read(cx).stands());
        if self.frosted != on
            && let Some(frost) = self.frost.clone()
        {
            self.frosted = on;
            panel::later(cx, move || frost.fade(on, if on { 0.3 } else { 0.18 }));
        }
    }

    /// The most a card may take, with its room.
    fn width(&self) -> Pixels {
        px((ui::TEXT * WIDTH_EM.max(self.wide)).ceil()) + room() * 2.0
    }
}

/// Esc puts a message's, a friend's or a chat's card away. Such a card never has the keys itself: Esc is meant for it with the pointer
/// on it (`pointed`), or when nothing in the window that has them took it. In a terminal it stays the AI's.
fn esc(messages: &Entity<NoticeStack>, own: &Window, pointed: bool) -> impl FnMut(&KeystrokeEvent, &mut Window, &mut App) + use<> {
    let (messages, own) = (messages.downgrade(), own.window_handle());
    move |ev, _, cx| {
        let Some(m) = messages.upgrade() else { return };
        let there = if pointed { m.read(cx).pointed_at() } else { m.read(cx).stands() && ev.action.is_none() };
        if ev.keystroke.key != "escape" || ev.keystroke.modifiers.modified() || !there {
            return;
        }
        if pointed {
            cx.stop_propagation();
        }
        cx.defer(move |cx| drop(own.update(cx, |_, window, cx| m.update(cx, |m, cx| m.close(window, cx)))));
    }
}

/// The room round the cards for their glow.
fn room() -> Pixels {
    pt(ROOM).to_pixels(px(ui::TEXT))
}

impl Render for Corner {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The cards keep the usual size, whatever the text size setting says.
        let last = ui::scope::usual_size(window);
        self.frost(cx);
        let this = cx.entity().downgrade();
        let (width, stands) = (self.width(), self.stands);
        let measure = canvas(
            move |bounds, _, cx| {
                let cards = bounds.size.map(|v| v.ceil());
                let cards = if cards.height == px(0.0) { Size::default() } else { cards };
                if cards != stands {
                    cx.defer(move |cx| {
                        let _ = this.update(cx, |this, cx| this.stand(cards, cx));
                    });
                }
            },
            |_, _, _, _| {},
        );
        div().size_full().relative().text_color(c("txt")).text_size(em(1.0)).font_family(mono()).child(
            div().absolute().bottom_0().right_0().w(width).p(room()).flex().justify_end().child(
                div()
                    .relative()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_end()
                    .map(|d| match () {
                        _ if self.builds.read(cx).restarting() => d.child(self.builds.clone()),
                        _ if self.messages.read(cx).up() => d.child(self.messages.clone()),
                        _ => d.child(match self.moments.clone().filter(|_| self.wide > 0.0) {
                            Some(moments) => moments.into_any_element(),
                            None => self.builds.clone().into_any_element(),
                        }),
                    })
                    .child(measure.absolute().inset_0().size_full()),
            ),
        )
        .child(last)
    }
}
