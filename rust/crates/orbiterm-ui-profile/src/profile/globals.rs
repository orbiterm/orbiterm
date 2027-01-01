//! Opening a profile and the handlers the app plugs in.
use super::*;

/// The pages that are open, by their tab's key, and the last answers, by the person's id ("me" for yours).
#[derive(Default)]
pub(super) struct Open {
    pub(super) pages: HashMap<SharedString, WeakEntity<ProfilePage>>,
    pub(super) kept: HashMap<String, (Instant, Value)>,
}

impl Global for Open {}

/// The way down to the comments. What comes later over them (the badges, the tokens) pushes them away, so for some seconds the
/// page goes after them, until somebody scrolls.
pub(super) struct Reveal {
    asked: Instant,
    /// Where it sent the page last.
    goal: Cell<Option<Pixels>>,
    left: Cell<bool>,
}

impl Reveal {
    pub(super) fn new() -> Reveal {
        Reveal { asked: Instant::now(), goal: Cell::default(), left: Cell::new(false) }
    }

    pub(super) fn ended(&self) -> bool {
        self.left.get() || self.asked.elapsed() > Duration::from_secs(6)
    }

    /// Laid over the comments: moves the page until their upper edge is at its own.
    pub(super) fn down(self: Rc<Self>, scroll: ScrollHandle) -> impl IntoElement {
        let look = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            window.defer(cx, move |_, cx| {
                let at = scroll.offset();
                let last = self.goal.get();
                if last.is_some_and(|last| !scroll.is_gliding() && (last - at.y).abs() > px(1.0)) {
                    return self.left.set(true);
                }
                let goal = (at.y + scroll.bounds().top() - bounds.top() + px(12.0)).clamp(-scroll.max_offset().y, px(0.0));
                if last.is_none_or(|last| (last - goal).abs() > px(1.0)) {
                    self.goal.set(Some(goal));
                    scroll.glide(point(at.x, goal), cx);
                }
            })
        };
        canvas(look, |_, _, _, _| ()).absolute().size_full()
    }
}

/// A person's page in a tab (`"me"` for yours).
pub fn open(id: &str, window: &mut Window, cx: &mut App) {
    open_with(id, Opts::default(), window, cx);
}

pub fn open_with(id: &str, opts: Opts, window: &mut Window, cx: &mut App) {
    show(id, opts, false, window, cx);
}

/// Your own profile at its comments (their notification, the notice of a new one). Their notifications are read with that.
pub fn open_comments(window: &mut Window, cx: &mut App) {
    show("me", Opts::default(), true, window, cx);
    let Some(inbox) = orbiterm_ui_community::inbox::Model::existing(cx) else { return };
    let notes = |m: &orbiterm_ui_community::inbox::Model| m.notes.iter().flat_map(|n| &n.notifications).filter(|n| !n.read && n.kind.as_deref() == Some("profile_comment")).map(|n| n.id).take(200).collect::<Vec<i64>>();
    let ids = notes(inbox.read(cx));
    if ids.is_empty() {
        return;
    }
    let task = online::ask(cx, move |c| orbiterm_cloud::feed::mark_read(c, Some(&ids)));
    cx.spawn(async move |cx| {
        if task.await.is_ok() {
            inbox.update(cx, |m, cx| m.load_notes(cx));
        }
    })
    .detach();
}

/// The pages the Back button can name, each by its key and by main's name for it (`profile.back.*`).
pub(super) const PLACES: [(&str, &str); 6] =
    [(crate::leaderboard::KEY, "board"), ("friends", "friends"), ("themes", "themes"), (orbiterm_ui_community::inbox::KEY, "notifications"), (orbiterm_ui_community::roadmap::KEY, "roadmap"), ("notes", "notes")];

pub(super) fn show(id: &str, mut opts: Opts, comments: bool, window: &mut Window, cx: &mut App) {
    if opts.from.is_none() {
        let front = pages::frame(cx).and_then(|f| f.front_page(cx));
        opts.from = PLACES.iter().find(|(key, _)| front.as_ref().is_some_and(|f| f == key)).map(|(_, name)| (*name).into());
    }
    let own = Messages::global(cx).is_some_and(|m| m.read(cx).me.id == id);
    let id = if id.is_empty() || own { "me" } else { id }.to_owned();
    let key = SharedString::from(format!("profile:{id}"));
    let was = cx.default_global::<Open>().pages.get(&key).and_then(WeakEntity::upgrade);
    let first = opts.clone();
    pages::show(key.clone(), window, cx, move |window, cx| cx.new(|cx| ProfilePage::new(id, first, window, cx)));
    let now = cx.default_global::<Open>().pages.get(&key).and_then(WeakEntity::upgrade);
    if let Some(page) = now {
        page.update(cx, |p, cx| {
            if was.is_some_and(|w| w.entity_id() == cx.entity_id()) {
                p.again(opts, window, cx);
            }
            if comments {
                p.reveal = Some(Rc::new(Reveal::new()));
                cx.notify();
            }
        });
    }
}

pub(super) type CallFn = Rc<dyn Fn(&str, &mut Window, &mut App)>;

pub(super) struct MessageHandler(pub(super) CallFn);

impl Global for MessageHandler {}

/// What "Message" does: the app opens the conversation with this person (by id).
pub fn on_message(handler: impl Fn(&str, &mut Window, &mut App) + 'static, cx: &mut App) {
    cx.set_global(MessageHandler(Rc::new(handler)));
}

pub(super) struct OwnMascot(pub(super) Option<i64>);

impl Global for OwnMascot {}

/// Viktoria on this computer: `Some(-1)` off, `Some(0..=3)` her mischief level, `None` not known (the server's copy shows).
pub fn set_own_mascot(level: Option<i64>, cx: &mut App) {
    cx.set_global(OwnMascot(level));
}

pub(super) struct AttackHandler(pub(super) CallFn);

impl Global for AttackHandler {}

/// What "Fire" does on a friend's page, where it isn't `orbiterm_ui_moments::attack::press`.
pub fn on_attack(handler: impl Fn(&str, &mut Window, &mut App) + 'static, cx: &mut App) {
    cx.set_global(AttackHandler(Rc::new(handler)));
}

pub(crate) fn fire_at(id: &str, window: &mut Window, cx: &mut App) {
    match cx.try_global::<AttackHandler>().map(|h| h.0.clone()) {
        Some(h) => h(id, window, cx),
        None => orbiterm_ui_moments::attack::press(id, cx),
    }
}
