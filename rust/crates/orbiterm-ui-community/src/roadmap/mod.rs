//! The Roadmap (the activity bar's rocket): the poll on what to build next, the Build board of tasks anyone can ask to take, a
//! task in full with its updates, and the reward when yours is merged. Ports roadmap.js and roadmap.css.
//!
//! The app: `open(window, cx)` shows the page; `store(cx)` is the data the page and the rocket's badge share (`badge(cx)`
//! says what the badge shows). The app calls `store(cx).update(cx, |s, cx| { s.load(cx); s.load_board(cx) })` about 1.5 s
//! after the start and every 10 minutes, and `set_hooks` once so the page can reach the feedback window, a profile and the
//! GitHub sign-in.

mod art;
mod model;
mod sheet;
mod store;
mod view;

pub use model::*;
pub use store::{Store, StoreEvent, badge, store};

use crate::common::{error_text, in_front};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEvent, TextareaState};
use orbiterm_base::{prefs, t, tp};
use orbiterm_cloud::client::ApiError;
use orbiterm_cloud::roadmap as api;
use orbiterm_ui::online;
use orbiterm_ui::pages::{self, Page};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The tab's key.
pub const KEY: &str = "roadmap";
/// While the page is in front it asks again this often.
const REFRESH: Duration = Duration::from_secs(30);
/// An update's longest text.
pub const MAX: usize = api::UPDATE_MAX;

/// What the page asks of the app around it. (The reward's badge is drawn by the inbox's `badge_art` hook.)
#[derive(Clone)]
pub struct Hooks {
    /// "Send an idea": the feedback window.
    pub idea: Rc<dyn Fn(&mut Window, &mut App)>,
    /// A builder's name: their profile.
    pub profile: Rc<dyn Fn(&str, &mut Window, &mut App)>,
    /// "Connect GitHub": the account's GitHub sign-in (the page looks again until it is connected).
    pub github: Rc<dyn Fn(&mut Window, &mut App)>,
}

struct HooksGlobal(Hooks);
impl Global for HooksGlobal {}

pub fn set_hooks(hooks: Hooks, cx: &mut App) {
    cx.set_global(HooksGlobal(hooks));
}

/// Opens the roadmap in a tab.
pub fn open(window: &mut Window, cx: &mut App) {
    pages::show(KEY, window, cx, |window, cx| cx.new(|cx| Roadmap::new(window, cx)));
}

/// How an update list stands.
#[derive(Clone, PartialEq)]
pub enum Ups {
    Loading,
    Failed,
    Ready(Vec<Update>),
}

pub struct Roadmap {
    pub(crate) store: Entity<Store>,
    pub(crate) focus: FocusHandle,
    /// The three statuses of the composer, for the arrow keys.
    pub(crate) segs: FocusHandle,
    /// A window as narrow as a phone (520).
    pub(crate) phone: bool,
    pub(crate) scroll: ScrollHandle,
    pub(crate) sheet_scroll: ScrollHandle,
    /// Where the columns and the poll's line were drawn, for the page to scroll to one.
    pub(crate) spots: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
    /// The column that lights up, and since when.
    pub(crate) flash: Option<(&'static str, Instant)>,
    /// The task whose sheet is open.
    pub(crate) sel: i64,
    /// The merged task whose reward is on screen.
    pub(crate) reward: i64,
    /// A fourth tap: the line says what to do.
    pub(crate) nudge: bool,
    /// How many there were: each one shakes the line again.
    pub(crate) nudges: usize,
    nudge_off: Option<Task<()>>,
    /// When the results came in for the first time: their bars grow.
    pub(crate) celebrate: Option<Instant>,
    pub(crate) busy: HashSet<i64>,
    /// "Give it back" was tapped once.
    pub(crate) sure_back: bool,
    sure_back_off: Option<Task<()>>,
    /// A request of the sheet is on its way.
    pub(crate) working: bool,
    pub(crate) ups: (i64, Ups),
    up_seq: u64,
    pub(crate) composer: Entity<TextareaState>,
    pub(crate) draft_for: i64,
    pub(crate) draft_status: String,
    pub(crate) posting: bool,
    pub(crate) sure_del: i64,
    sure_del_off: Option<Task<()>>,
    pub(crate) deleting: i64,
    /// The next sheet that opens puts the cursor in the composer.
    pub(crate) focus_compose: bool,
    armed: bool,
    asked: Instant,
    watching_github: bool,
    _subs: Vec<Subscription>,
}

impl Roadmap {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = store(cx);
        let composer = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx).placeholder(t("build.ups.placeholder"));
            s.set_auto_grow(3, 8, cx);
            s
        });
        let subs = vec![
            cx.observe(&store, |this, _, cx| {
                this.track(cx);
                if in_front(KEY, cx) {
                    this.mark_seen(cx);
                }
                cx.notify();
            }),
            cx.subscribe(&store, |this, _, event, cx| {
                // The board changed under an open sheet: its updates may have too, or the task just went into Building.
                if matches!(event, StoreEvent::Board) && this.sel != 0 && !this.posting && this.building(cx) {
                    this.load_updates(this.sel, true, cx);
                }
            }),
            cx.subscribe_in(&composer, window, |this, input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    let mut text = input.read(cx).value().to_string();
                    if text.encode_utf16().count() > MAX {
                        // The field stops taking text at the limit.
                        text = truncate_utf16(&text, MAX);
                        input.update(cx, |s, cx| s.set_value(text.clone(), window, cx));
                    }
                    this.save_draft(&text);
                    cx.notify();
                }
            }),
        ];
        let mut this = Roadmap {
            store,
            focus: cx.focus_handle(),
            segs: cx.focus_handle(),
            phone: false,
            scroll: ScrollHandle::new(),
            sheet_scroll: ScrollHandle::new(),
            spots: Rc::default(),
            flash: None,
            sel: 0,
            reward: 0,
            nudge: false,
            nudges: 0,
            nudge_off: None,
            celebrate: None,
            busy: HashSet::new(),
            sure_back: false,
            sure_back_off: None,
            working: false,
            ups: (0, Ups::Loading),
            up_seq: 0,
            composer,
            draft_for: 0,
            draft_status: "on_track".into(),
            posting: false,
            sure_del: 0,
            sure_del_off: None,
            deleting: 0,
            focus_compose: false,
            armed: false,
            asked: Instant::now(),
            watching_github: false,
            _subs: subs,
        };
        // The page is looked at: this round counts as seen, and the poll and the board come fresh.
        this.refresh(cx);
        this.track(cx);
        this
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.asked = Instant::now();
        self.store.update(cx, |s, cx| {
            s.load(cx);
            s.load_board(cx);
        });
        self.mark_seen(cx);
    }

    fn mark_seen(&self, cx: &App) {
        if let Some(p) = &self.store.read(cx).poll {
            prefs::set("roadmap.seen", p.round.n.to_string());
        }
    }

    /// While the page is drawn it asks again every 30 s. One that isn't drawn (another tab in front) lets it lapse; the next
    /// draw asks at once and arms it again.
    pub(crate) fn arm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.armed {
            return;
        }
        self.armed = true;
        if self.asked.elapsed() > REFRESH {
            cx.defer_in(window, |this, _, cx| this.refresh(cx));
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REFRESH).await;
            let _ = this.update(cx, |this, cx| {
                this.armed = false;
                if in_front(KEY, cx) {
                    this.refresh(cx);
                }
                // The "2 min ago"s move on, and a draw arms the next round.
                cx.notify();
            });
        })
        .detach();
    }

    /// Sets a flag back after a while; dropping the task (another one in its place) forgets it.
    fn later(&self, ms: u64, back: impl FnOnce(&mut Self) + 'static, cx: &mut Context<Self>) -> Option<Task<()>> {
        Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(ms)).await;
            let _ = this.update(cx, |this, cx| {
                back(this);
                cx.notify();
            });
        }))
    }

    // ----- your task and its reward -----

    /// Your task is remembered while you have one; when it turns up merged, its reward shows once.
    fn track(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let Some(b) = store.board.as_ref() else { return };
        if let Some(t) = &b.me.task {
            prefs::set("build.task", t.id);
        }
        let id = prefs::number("build.task").unwrap_or(0.0) as i64;
        let done = prefs::string("build.rewarded").unwrap_or_default();
        let hit = b.shipped.iter().find(|s| s.mine || (id != 0 && s.id == id));
        if let Some(hit) = hit
            && !done.split(',').any(|d| d == hit.id.to_string())
        {
            self.reward = hit.id;
        }
    }

    pub(crate) fn close_reward(&mut self, cx: &mut Context<Self>) {
        let id = self.reward;
        self.reward = 0;
        let mut done: Vec<String> = prefs::string("build.rewarded").unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect();
        done.push(id.to_string());
        let keep = done.len().saturating_sub(50);
        prefs::set("build.rewarded", done[keep..].join(","));
        if prefs::number("build.task").unwrap_or(0.0) as i64 == id {
            prefs::set("build.task", 0);
        }
        cx.notify();
    }

    // ----- the poll -----

    pub(crate) fn vote(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(poll) = self.store.read(cx).poll.clone() else { return };
        let Some(it) = poll.ballot.iter().find(|i| i.id == id) else { return };
        if self.busy.contains(&id) {
            return;
        }
        let add = !it.mine;
        if add && poll.left() <= 0 {
            // A fourth: the line says what to do, for a moment.
            self.nudge = true;
            self.nudges += 1;
            self.nudge_off = self.later(2600, |this| this.nudge = false, cx);
            self.reveal("status");
            return cx.notify();
        }
        self.nudge = false;
        self.busy.insert(id);
        if add {
            orbiterm_ui::sound::play("accept");
        }
        let shown = poll.revealed;
        self.store.update(cx, |s, cx| s.set_mine(id, add, cx));
        let ask = online::ask(cx, move |c| api::vote(c, &id.to_string(), add));
        cx.spawn_in(window, async move |this, cx| {
            let r = ask.await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.busy.remove(&id);
                let poll = r.as_ref().ok().and_then(|v| orbiterm_cloud::client::decode::<Poll>(v.clone()).ok());
                match (r, poll) {
                    (Ok(_), Some(p)) => {
                        if p.revealed && !shown {
                            this.celebrate = Some(Instant::now());
                        }
                        this.store.update(cx, |s, cx| s.take_poll(p, cx));
                    }
                    (r, _) => {
                        let msg = match r {
                            Err(e) if e.code == "closed" => t("roadmap.toast.closed"),
                            Err(e) => err_msg(&e, "roadmap.toast.voteFail"),
                            Ok(_) => t("roadmap.toast.voteFail"),
                        };
                        orbiterm_ui::layer::toast_error(msg, cx);
                        // As it was, even if the roadmap can't be reached either.
                        this.store.update(cx, |s, cx| {
                            s.set_mine(id, !add, cx);
                            s.load(cx);
                        });
                    }
                }
                this.mark_seen(cx);
            });
        })
        .detach();
    }

    // ----- for pictures and programs that only draw -----

    /// Puts an update list into the open sheet, as if the server had answered.
    pub fn preview_updates(&mut self, id: i64, list: Vec<Update>) {
        self.ups = (id, Ups::Ready(list));
    }

    /// Shows the reward of a merged task.
    pub fn preview_reward(&mut self, id: i64) {
        self.reward = id;
    }

    /// Shows the line of a fourth tap.
    pub fn preview_nudge(&mut self) {
        self.nudge = true;
    }

    // ----- the sheet -----

    /// Opens (or, with 0, closes) a task's sheet.
    pub fn pick(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.sel;
        self.sel = id;
        self.sure_back = false;
        self.sure_del = 0;
        if id != 0 {
            self.sheet_scroll.set_offset(point(px(0.0), px(0.0)));
            self.load_draft(id, window, cx);
            if self.building(cx) {
                self.load_updates(id, true, cx);
            }
            if self.focus_compose {
                self.focus_compose = false;
                let handle = self.composer.focus_handle(cx);
                window.focus(&handle, cx);
            } else {
                window.focus(&self.focus, cx);
            }
        } else if was != 0 {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Whether the open sheet's task is being built or reviewed (it has updates).
    fn building(&self, cx: &App) -> bool {
        self.store.read(cx).board.as_ref().and_then(|b| b.find(self.sel)).is_some_and(|(_, k)| matches!(k, Col::Build | Col::Review))
    }

    /// `quiet`: the list on screen stays while the new one comes; without one yet, it loads.
    pub(crate) fn load_updates(&mut self, id: i64, quiet: bool, cx: &mut Context<Self>) {
        if !quiet || self.ups.0 != id || !matches!(self.ups.1, Ups::Ready(_)) {
            self.ups = (id, Ups::Loading);
        }
        self.up_seq += 1;
        let n = self.up_seq;
        let ask = online::ask(cx, move |c| api::updates(c, &id.to_string()));
        cx.spawn(async move |this, cx| {
            let r = ask.await;
            let _ = this.update(cx, |this, cx| {
                // Another sheet, a closed one or a newer request: this answer is old.
                if n != this.up_seq || this.sel != id {
                    return;
                }
                match r.ok().and_then(|v| v.get("updates").cloned()).and_then(|v| orbiterm_cloud::client::decode::<Vec<Update>>(v).ok()) {
                    Some(list) => this.ups = (id, Ups::Ready(list)),
                    None => {
                        if !matches!(this.ups.1, Ups::Ready(_)) {
                            this.ups = (id, Ups::Failed);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A button of the sheet: one request, then the board as the server has it now.
    pub(crate) fn call(&mut self, fail: &'static str, ok: Option<&'static str>, ask: impl FnOnce(&orbiterm_cloud::Client) -> orbiterm_cloud::ApiResult<serde_json::Value> + Send + 'static, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        self.working = true;
        let task = online::ask(cx, ask);
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |this, cx| {
                this.working = false;
                match r {
                    Err(e) => orbiterm_ui::layer::toast_error(err_msg(&e, fail), cx),
                    Ok(_) => {
                        if let Some(ok) = ok {
                            orbiterm_ui::layer::toast(t(ok), cx);
                        }
                    }
                }
                this.store.update(cx, |s, cx| s.load_board(cx));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn ask_task(&mut self, cx: &mut Context<Self>) {
        let id = self.sel.to_string();
        self.call("build.toast.askFail", Some("build.toast.asked"), move |c| api::ask(c, &id, true), cx);
    }

    pub(crate) fn unask_task(&mut self, cx: &mut Context<Self>) {
        let id = self.sel.to_string();
        self.call("build.toast.unaskFail", None, move |c| api::ask(c, &id, false), cx);
    }

    pub(crate) fn extend_task(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.store.read(cx).board.as_ref().and_then(|b| b.me.task.as_ref().map(|t| t.id)) else { return };
        let id = id.to_string();
        self.call("build.toast.extendFail", Some("build.toast.extended"), move |c| api::extend(c, &id), cx);
    }

    pub(crate) fn follow_task(&mut self, cx: &mut Context<Self>) {
        let following = self.store.read(cx).board.as_ref().and_then(|b| b.find(self.sel)).is_some_and(|(t, _)| t.following);
        let id = self.sel.to_string();
        self.call("build.toast.followFail", None, move |c| api::follow(c, &id, !following), cx);
    }

    /// A first tap asks again, a second one gives it back: it can't be undone. A double click is one tap.
    pub(crate) fn give_back(&mut self, ev: &ClickEvent, cx: &mut Context<Self>) {
        if ev.click_count() > 1 {
            return;
        }
        let Some(id) = self.store.read(cx).board.as_ref().and_then(|b| b.me.task.as_ref().map(|t| t.id)) else { return };
        if !self.sure_back {
            self.sure_back = true;
            self.sure_back_off = self.later(3500, |this| this.sure_back = false, cx);
            return cx.notify();
        }
        self.sure_back = false;
        self.sel = 0;
        let id = id.to_string();
        self.call("build.toast.backFail", Some("build.toast.back"), move |c| api::give_back(c, &id), cx);
    }

    /// "Connect GitHub": the sign-in finishes in the browser; the board looks again until the account has GitHub.
    pub(crate) fn connect_github(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = cx.try_global::<HooksGlobal>().map(|h| h.0.clone()) else {
            return orbiterm_ui::layer::toast(t("build.gh.unavailable"), cx);
        };
        (h.github)(window, cx);
        if self.watching_github {
            return;
        }
        self.watching_github = true;
        cx.spawn_in(window, async move |this, cx| {
            // Every 3 s for up to 10 minutes, and only while this page is in front.
            for _ in 0..200 {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let Ok(connected) = this.update(cx, |this, cx| {
                    if in_front(KEY, cx) {
                        this.store.update(cx, |s, cx| s.load_board(cx));
                    }
                    this.store.read(cx).board.as_ref().is_some_and(|b| b.me.github)
                }) else {
                    return;
                };
                if connected {
                    let _ = this.update(cx, |this, cx| {
                        this.watching_github = false;
                        orbiterm_ui::layer::toast(t("build.gh.connected"), cx);
                    });
                    return;
                }
            }
            let _ = this.update(cx, |this, _| this.watching_github = false);
        })
        .detach();
    }

    /// Scrolls the page just as far as one of its `spots` needs to be seen.
    pub(crate) fn reveal(&self, spot: &str) {
        let Some(at) = self.spots.borrow().get(spot).copied() else { return };
        let view = self.scroll.bounds();
        let by = if at.top() < view.top() { at.top() - view.top() } else { (at.bottom() - view.bottom()).max(px(0.0)).min(at.top() - view.top()) };
        let mut to = self.scroll.offset();
        to.y = (to.y - by).min(px(0.0));
        self.scroll.set_offset(to);
    }

    /// A press on the people box (or "Vote on what's next"): the column comes into view and says it's the one.
    pub(crate) fn jump(&mut self, column: &'static str, cx: &mut Context<Self>) {
        self.reveal(column);
        self.flash = Some((column, Instant::now()));
        cx.notify();
    }

    pub(crate) fn copy(&self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        let msg = if text.chars().count() > 40 { t("build.copiedClip") } else { tp("build.copied", &[("text", &text)]) };
        orbiterm_ui::layer::toast(msg, cx);
    }

    pub(crate) fn open_profile(&self, id: &str, window: &mut Window, cx: &mut App) {
        if let Some(h) = cx.try_global::<HooksGlobal>().map(|h| h.0.clone()) {
            (h.profile)(id, window, cx);
        }
    }

    pub(crate) fn idea(&self, window: &mut Window, cx: &mut App) {
        if let Some(h) = cx.try_global::<HooksGlobal>().map(|h| h.0.clone()) {
            (h.idea)(window, cx);
        }
    }

    // ----- drafts and ticks: kept as the page's own notes -----

    fn draft_key(id: i64) -> String {
        format!("build.draft.{id}")
    }

    /// The composer takes the draft of the task now open.
    fn load_draft(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft_for == id {
            return;
        }
        self.draft_for = id;
        let d = prefs::get(&Self::draft_key(id));
        let text = d.as_ref().and_then(|d| d.get("text")).and_then(|t| t.as_str()).map(|t| truncate_utf16(t, MAX)).unwrap_or_default();
        self.draft_status = model::health(d.as_ref().and_then(|d| d.get("status")).and_then(|t| t.as_str()).unwrap_or("")).to_owned();
        self.composer.update(cx, |s, cx| s.set_value(text, window, cx));
    }

    fn save_draft(&self, text: &str) {
        let id = self.draft_for;
        if id == 0 {
            return;
        }
        if !text.is_empty() || self.draft_status != "on_track" {
            prefs::set(&Self::draft_key(id), serde_json::json!({ "text": text, "status": self.draft_status }));
        } else {
            prefs::remove(&Self::draft_key(id));
        }
    }

    pub(crate) fn set_status(&mut self, status: &str, cx: &mut Context<Self>) {
        self.draft_status = model::health(status).to_owned();
        let text = self.composer.read(cx).value().to_string();
        self.save_draft(&text);
        cx.notify();
    }

    pub(crate) fn ticked(id: i64) -> Vec<usize> {
        prefs::get(&format!("build.done.{id}")).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }

    pub(crate) fn tick(&mut self, id: i64, k: usize, cx: &mut Context<Self>) {
        let mut on = Self::ticked(id);
        if let Some(at) = on.iter().position(|x| *x == k) {
            on.remove(at);
        } else {
            on.push(k);
        }
        prefs::set(&format!("build.done.{id}"), serde_json::json!(on));
        cx.notify();
    }

    // ----- updates -----

    pub(crate) fn post_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.sel;
        if id == 0 || self.posting {
            return;
        }
        let text = self.composer.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let status = self.draft_status.clone();
        self.posting = true;
        window.focus(&self.focus, cx);
        cx.notify();
        let st = status.clone();
        let ask = online::ask(cx, move |c| api::post_update(c, &id.to_string(), &st, &text));
        cx.spawn_in(window, async move |this, cx| {
            let r = ask.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.posting = false;
                let update = r.as_ref().ok().and_then(|v| v.get("update").cloned()).and_then(|v| orbiterm_cloud::client::decode::<Update>(v).ok());
                let Some(u) = update else {
                    let msg = match r {
                        Err(e) => up_err(&e, "build.toast.postFail"),
                        Ok(_) => t("build.toast.postFail"),
                    };
                    orbiterm_ui::layer::toast_error(msg, cx);
                    if this.sel == id {
                        window.focus(&this.composer.focus_handle(cx), cx);
                    }
                    return cx.notify();
                };
                prefs::remove(&Self::draft_key(id));
                // Another task's sheet may be open by now, with its own draft in the field.
                if this.draft_for == id {
                    this.draft_status = "on_track".into();
                    this.composer.update(cx, |s, cx| s.set_value("", window, cx));
                    if this.sel == id {
                        window.focus(&this.composer.focus_handle(cx), cx);
                    }
                }
                let (s2, b2, a2) = (u.status.clone(), u.body.clone(), u.at.clone());
                this.store.update(cx, |s, cx| {
                    s.edit_task(
                        id,
                        |t| {
                            t.last_update = Some(LastUpdate { status: s2, body: b2, at: a2 });
                            t.updates += 1;
                        },
                        cx,
                    )
                });
                if this.ups.0 == id
                    && let Ups::Ready(list) = &mut this.ups.1
                {
                    list.retain(|x| x.id != u.id);
                    list.insert(0, u);
                }
                // The changed board has the open sheet ask for the list again: one asked for before the post may come without it.
                orbiterm_ui::layer::toast(t("build.toast.posted"), cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// A first tap asks again; a second one deletes. A double click is one tap.
    pub(crate) fn delete_update(&mut self, uid: i64, ev: &ClickEvent, cx: &mut Context<Self>) {
        if ev.click_count() > 1 || uid == 0 || self.deleting != 0 {
            return;
        }
        if self.sure_del != uid {
            self.sure_del = uid;
            self.sure_del_off = self.later(3500, |this| this.sure_del = 0, cx);
            return cx.notify();
        }
        self.sure_del = 0;
        self.deleting = uid;
        let id = self.sel;
        let ask = online::ask(cx, move |c| api::delete_update(c, &id.to_string(), &uid.to_string()));
        cx.spawn(async move |this, cx| {
            let r = ask.await;
            let _ = this.update(cx, |this, cx| {
                this.deleting = 0;
                // not_found: it was gone already, which is what was asked.
                if let Err(e) = &r
                    && e.code != "not_found"
                {
                    orbiterm_ui::layer::toast_error(up_err(e, "build.toast.deleteFail"), cx);
                    return cx.notify();
                }
                if this.ups.0 == id
                    && let Ups::Ready(list) = &mut this.ups.1
                {
                    list.retain(|x| x.id != uid);
                }
                orbiterm_ui::layer::toast(t("build.toast.deleted"), cx);
                this.store.update(cx, |s, cx| s.load_board(cx));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn truncate_utf16(s: &str, max: usize) -> String {
    let mut n = 0;
    let mut out = String::new();
    for ch in s.chars() {
        n += ch.len_utf16();
        if n > max {
            break;
        }
        out.push(ch);
    }
    out
}

/// An API error: this file's own words for the code, then the shared `errors.<code>`, then the fallback of the action.
pub(crate) fn err_msg(e: &ApiError, fallback: &str) -> String {
    for key in [format!("build.err.{}", e.code), format!("errors.{}", e.code)] {
        let text = t(&key);
        if !e.code.is_empty() && text != key {
            return text;
        }
    }
    if fallback.is_empty() { error_text(&e.code) } else { t(fallback) }
}

fn up_err(e: &ApiError, fallback: &str) -> String {
    if e.code != "feedback_banned" {
        return err_msg(e, fallback);
    }
    match e.until.as_deref().map(view::day) {
        Some(d) if !d.is_empty() => tp("build.err.bannedUntil", &[("date", &d)]),
        _ => t("build.err.banned"),
    }
}

impl Focusable for Roadmap {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Page for Roadmap {
    fn title(&self, _: &App) -> SharedString {
        t("roadmap.tag").into()
    }

    fn icon(&self) -> &'static str {
        orbiterm_ui::icons::ROCKET
    }
}
