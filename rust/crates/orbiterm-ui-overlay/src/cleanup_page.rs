//! The Clean Up page (cleanup.js, cleanup.css): what an idle AI chat, a terminal's leftover program or a finished worktree
//! holds, ticked and ended on one click after a summary that names every item. The engine (`orbiterm_engine::cleanup`) decides
//! what is listed and ticked and ends things; this page draws its list, keeps the ticks and sends the click.

use crate::cleanup_summary::Summary;
use crate::host::host;
use crate::icons;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, t, tp};
use orbiterm_engine::cleanup::{Cleanup, RunItem};
use orbiterm_ui::{layer, pages};
use parking_lot::Mutex;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub(crate) const GIB: f64 = 1_073_741_824.0;
const MIB: f64 = 1_048_576.0;
const M: f64 = 60e3;
const H: f64 = 3600e3;
const D: f64 = 24.0 * H;

// ---------- what the engine sends (Cleanup.list_json) ----------

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub(crate) struct Mem {
    pub(crate) ram: f64,
    pub(crate) swap: f64,
    pub(crate) pressure: String,
    pub(crate) appc: f64,
    pub(crate) free: f64,
    pub(crate) orb: f64,
    pub(crate) oth: f64,
    pub(crate) sys: f64,
    pub(crate) others: Vec<(String, f64)>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub(crate) struct Chat {
    pub(crate) id: String,
    pub(crate) ai: String,
    #[serde(rename = "aiKey")]
    pub(crate) ai_key: String,
    pub(crate) title: String,
    pub(crate) folder: String,
    pub(crate) status: String,
    #[serde(rename = "idleMs")]
    pub(crate) idle_ms: f64,
    pub(crate) mem: f64,
    pub(crate) kids: Vec<(String, f64)>,
    pub(crate) pre: bool,
    pub(crate) wt: Option<String>,
    pub(crate) blocker: Option<String>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub(crate) struct Prog {
    pub(crate) id: String,
    pub(crate) mem: f64,
    pub(crate) pre: bool,
    pub(crate) cpu: f64,
    #[serde(rename = "quietMs")]
    pub(crate) quiet_ms: f64,
    pub(crate) kind: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) busy: Option<bool>,
    pub(crate) folder: Option<String>,
    pub(crate) chat: Option<String>,
    pub(crate) ports: Vec<u16>,
    pub(crate) note: Option<String>,
    pub(crate) extra: Option<String>,
    pub(crate) pid: Option<i64>,
    pub(crate) left: Option<String>,
    pub(crate) burn: Option<bool>,
    #[serde(rename = "where")]
    pub(crate) where_: Option<String>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub(crate) struct Warn {
    pub(crate) files: i64,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub(crate) struct Wt {
    pub(crate) id: String,
    pub(crate) branch: String,
    pub(crate) repo: String,
    #[serde(rename = "lastMs")]
    pub(crate) last_ms: Option<f64>,
    pub(crate) size: Option<f64>,
    pub(crate) state: String,
    pub(crate) st: Option<String>,
    pub(crate) pre: Option<bool>,
    pub(crate) detail: Option<String>,
    pub(crate) users: Vec<String>,
    pub(crate) warn: Option<Warn>,
    pub(crate) files: Option<i64>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub(crate) struct Data {
    pub(crate) mem: Mem,
    pub(crate) chats: Vec<Chat>,
    pub(crate) programs: Vec<Prog>,
    pub(crate) worktrees: Vec<Wt>,
    pub(crate) measuring: bool,
    pub(crate) running: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct Step {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) state: String,
    pub(crate) text: String,
    pub(crate) freed: f64,
    pub(crate) trashed: f64,
    pub(crate) summary: Option<Totals>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct Totals {
    pub(crate) freed: Option<f64>,
    pub(crate) trashed: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Phase {
    Pick,
    Run,
    Done,
}

pub(crate) struct Shown {
    pub(crate) state: String,
    pub(crate) text: String,
}

pub struct CleanupPage {
    pub(crate) focus: FocusHandle,
    pub(crate) scroll: ScrollHandle,
    pub(crate) engine: Option<Arc<Cleanup>>,
    pub(crate) data: Option<Data>,
    held: Option<Data>,
    pub(crate) sheet: bool,
    pub(crate) phase: Phase,
    pub(crate) sel: HashSet<String>,
    /// Rows the user ticked or unticked: the engine's tick-by-itself never touches them again.
    manual: HashSet<String>,
    auto: HashSet<String>,
    pub(crate) steps: HashMap<String, Shown>,
    kinds: HashMap<String, &'static str>,
    pub(crate) plan: Vec<String>,
    pub(crate) freed: f64,
    pub(crate) trashed: f64,
    /// The last thing said to a screen reader.
    pub(crate) said: String,
    /// The engine looks and sends for this page: its tab is in front.
    looking: bool,
    /// How it is drawn: when it came, when it was done, the pointer's last move, the page's width, the ticked part of the bar.
    pub(crate) opened: Instant,
    pub(crate) done_at: Instant,
    pub(crate) moved: Instant,
    pub(crate) width: Pixels,
    pub(crate) pick: (f32, f32, Instant),
    pub(crate) tick: Option<Task<()>>,
    _watch: Task<()>,
}

impl Drop for CleanupPage {
    fn drop(&mut self) {
        if self.looking {
            look(self.engine.clone(), false);
        }
    }
}

/// Tells the engine whether the page is looked at. On a thread, since the engine may be in the middle of a round; of several
/// at once each says what holds last.
fn look(engine: Option<Arc<Cleanup>>, on: bool) {
    static ON: AtomicBool = AtomicBool::new(false);
    static ONE: Mutex<()> = Mutex::new(());
    let Some(engine) = engine else { return };
    ON.store(on, Ordering::SeqCst);
    std::thread::spawn(move || {
        let one = ONE.lock();
        engine.view_changed(ON.load(Ordering::SeqCst));
        drop(one);
        crate::watch::look_now();
    });
}

/// A page whose tab was closed while it cleaned: opened again, it shows how far it is.
struct Kept(Entity<CleanupPage>);
impl Global for Kept {}

/// Opens Clean Up as a page of the main window (or brings it forward).
pub fn open_cleanup(window: &mut Window, cx: &mut App) {
    pages::show("cleanup", window, cx, |window, cx| {
        let page = if cx.has_global::<Kept>() { cx.remove_global::<Kept>().0 } else { cx.new(CleanupPage::new) };
        crate::feed::attach(&page, cx);
        page.update(cx, |p, _| p.look(true));
        let focus = page.read(cx).focus.clone();
        window.focus(&focus, cx);
        page
    });
}

impl pages::Page for CleanupPage {
    fn title(&self, _: &App) -> SharedString {
        t("cleanup.tag").into()
    }

    fn icon(&self) -> &'static str {
        icons::SPARKLE
    }

    fn may_close(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.phase == Phase::Run {
            self.look(false);
            cx.set_global(Kept(cx.entity()));
        }
        true
    }
}

impl Focusable for CleanupPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

// ---------- words and numbers ----------

pub(crate) fn num(v: f64) -> String {
    let s = format!("{v:.1}");
    if i18n::lang() == "tr" { s.replace('.', ",") } else { s }
}

/// 1.4 GB, 320 MB: memory by 1024s, disk by 1000s (as Finder counts).
pub(crate) fn fmt(b: f64, disk: bool) -> String {
    let g = if disk { b / 1e9 } else { b / GIB };
    if g >= 1.0 {
        return format!("{} GB", if g >= 10.0 { format!("{}", g.round()) } else { num(g) });
    }
    let m = if disk { b / 1e6 } else { b / MIB };
    format!("{} MB", m.round().max(1.0))
}

pub(crate) fn span(ms: f64) -> String {
    let n = |x: f64| (x.round() as i64).to_string();
    if ms >= 2.0 * D {
        tp("cleanup.span.days", &[("count", &n(ms / D))])
    } else if ms >= D {
        t("cleanup.span.day")
    } else if ms >= 2.0 * H {
        tp("cleanup.span.hours", &[("count", &n(ms / H))])
    } else if ms >= H {
        t("cleanup.span.hour")
    } else {
        let m = (ms / M).round();
        if m <= 1.0 { t("cleanup.span.minute") } else { tp("cleanup.span.minutes", &[("count", &n(m))]) }
    }
}

pub(crate) fn ago(ms: f64) -> String {
    let n = |x: f64| (x.round() as i64).to_string();
    if ms >= 14.0 * D {
        tp("cleanup.ago.weeks", &[("count", &n(ms / (7.0 * D)))])
    } else if ms >= 2.0 * D {
        tp("cleanup.ago.days", &[("count", &n(ms / D))])
    } else if ms >= D {
        t("cleanup.ago.yesterday")
    } else if ms >= 2.0 * H {
        tp("cleanup.ago.hours", &[("count", &n(ms / H))])
    } else {
        t("cleanup.ago.hour")
    }
}

pub(crate) fn trash() -> String {
    t(if cfg!(windows) { "cleanup.trash.win" } else { "cleanup.trash.mac" })
}

/// A sentence that names the computer has a Windows and a Mac form.
pub(crate) fn tm(key: &str, params: &[(&str, &str)]) -> String {
    tp(&format!("{key}.{}", if cfg!(windows) { "win" } else { "mac" }), params)
}

// ---------- state ----------

impl CleanupPage {
    fn new(cx: &mut Context<Self>) -> Self {
        // Worktrees are looked at again every minute while the page is in front.
        let watch = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(60)).await;
                let Ok(engine) = this.update(cx, |p, cx| p.in_front(cx).then(|| p.engine.clone()).flatten()) else { break };
                if let Some(e) = engine {
                    cx.background_spawn(async move { e.refresh_worktrees() }).await;
                }
            }
        });
        let now = Instant::now();
        CleanupPage {
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            engine: host(cx).cleanup(),
            data: None,
            held: None,
            sheet: false,
            phase: Phase::Pick,
            sel: HashSet::new(),
            manual: HashSet::new(),
            auto: HashSet::new(),
            steps: HashMap::new(),
            kinds: HashMap::new(),
            plan: Vec::new(),
            freed: 0.0,
            trashed: 0.0,
            said: String::new(),
            looking: false,
            opened: now,
            done_at: now,
            moved: now,
            width: px(0.0),
            pick: (0.0, 0.0, now),
            tick: None,
            _watch: watch,
        }
    }

    pub(crate) fn look(&mut self, on: bool) {
        if self.looking != on {
            self.looking = on;
            look(self.engine.clone(), on);
        }
    }

    /// Whether its tab is in front. Behind another the engine rests; drawn again, the page wakes it.
    fn in_front(&mut self, cx: &mut Context<Self>) -> bool {
        let here = pages::frame(cx).is_none_or(|f| f.front_page(cx).as_deref() == Some("cleanup"));
        self.look(here && !cx.has_global::<Kept>());
        self.looking
    }

    pub(crate) fn chats(&self) -> &[Chat] {
        self.data.as_ref().map_or(&[], |d| &d.chats)
    }
    pub(crate) fn progs(&self) -> &[Prog] {
        self.data.as_ref().map_or(&[], |d| &d.programs)
    }
    pub(crate) fn wts(&self) -> &[Wt] {
        self.data.as_ref().map_or(&[], |d| &d.worktrees)
    }
    pub(crate) fn chat(&self, id: &str) -> Option<&Chat> {
        self.chats().iter().find(|c| c.id == id)
    }

    // What can be ticked.
    pub(crate) fn chat_free(c: &Chat) -> bool {
        c.status == "idle" && c.blocker.is_none()
    }
    pub(crate) fn prog_locked(&self, p: &Prog) -> bool {
        p.chat.as_ref().is_some_and(|c| self.sel.contains(c))
    }
    pub(crate) fn wt_users(&self, w: &Wt) -> Vec<&Chat> {
        w.users.iter().filter_map(|u| self.chat(u)).collect()
    }
    pub(crate) fn wt_free(&self, w: &Wt) -> bool {
        !["checking", "unknown", "locked"].contains(&w.state.as_str()) && w.detail.is_none() && w.users.iter().filter(|u| self.chat(u).is_some()).all(|u| self.sel.contains(u))
    }
    pub(crate) fn wt_off(&self, w: &Wt) -> bool {
        ["checking", "unknown", "locked"].contains(&w.state.as_str()) || w.detail.is_some() || (!self.wt_users(w).is_empty() && !self.wt_free(w))
    }

    /// The engine's list came. A summary open holds it back (it names what it names).
    pub(crate) fn update(&mut self, json: &str, cx: &mut Context<Self>) {
        let Ok(data) = serde_json::from_str::<Data>(json) else { return };
        self.in_front(cx);
        if self.sheet {
            self.held = Some(data);
            return;
        }
        if self.phase == Phase::Run && data.running == Some(false) && self.plan.is_empty() {
            self.phase = Phase::Pick;
        }
        self.data = Some(data);
        self.adopt();
        cx.notify();
    }

    /// The engine's tick-by-itself rules (`pre`): a row gets it once, and what the user changed stays as they left it.
    fn adopt(&mut self) {
        let Some(d) = self.data.clone() else { return };
        let mut live: HashSet<&str> = HashSet::new();
        for x in &d.chats {
            live.insert(&x.id);
            self.kinds.insert(x.id.clone(), "chat");
        }
        for x in &d.programs {
            live.insert(&x.id);
            self.kinds.insert(x.id.clone(), "program");
        }
        for x in &d.worktrees {
            live.insert(&x.id);
            self.kinds.insert(x.id.clone(), "worktree");
        }
        self.sel.retain(|id| live.contains(id.as_str()));
        if self.phase != Phase::Pick {
            return;
        }
        for x in &d.chats {
            if x.status != "idle" && self.sel.remove(&x.id) {
                self.said = tp(if x.status == "busy" { "cleanup.unticked.busy" } else { "cleanup.unticked.waiting" }, &[("title", &x.title)]);
            }
            if x.pre && self.auto.insert(x.id.clone()) && !self.manual.contains(&x.id) && Self::chat_free(x) {
                self.sel.insert(x.id.clone());
            }
        }
        for x in &d.programs {
            if x.pre && self.auto.insert(x.id.clone()) && !self.manual.contains(&x.id) {
                self.sel.insert(x.id.clone());
            }
        }
        for x in &d.worktrees {
            if x.pre == Some(true) && self.auto.insert(x.id.clone()) && !self.manual.contains(&x.id) {
                self.sel.insert(x.id.clone());
            }
        }
        // A worktree whose chat is unticked goes back to "in use".
        let drop: Vec<String> = d.worktrees.iter().filter(|w| self.sel.contains(&w.id) && !self.wt_free(w)).map(|w| w.id.clone()).collect();
        for id in drop {
            self.sel.remove(&id);
        }
    }

    /// What is ticked and can be: memory, disk, how many items.
    pub(crate) fn totals(&self) -> (f64, f64, usize) {
        let (cs, ps, ws) = self.picked();
        let mem = cs.iter().map(|x| x.mem).sum::<f64>() + ps.iter().map(|x| x.mem).sum::<f64>();
        (mem, ws.iter().filter_map(|w| w.size).sum(), cs.len() + ps.len() + ws.len())
    }

    pub(crate) fn picked(&self) -> (Vec<&Chat>, Vec<&Prog>, Vec<&Wt>) {
        (
            self.chats().iter().filter(|x| self.sel.contains(&x.id) && Self::chat_free(x)).collect(),
            self.progs().iter().filter(|x| self.sel.contains(&x.id) && !self.prog_locked(x)).collect(),
            self.wts().iter().filter(|x| self.sel.contains(&x.id) && self.wt_free(x)).collect(),
        )
    }

    pub(crate) fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.phase != Phase::Pick {
            return;
        }
        self.manual.insert(id.to_owned());
        if !self.sel.remove(id) {
            self.sel.insert(id.to_owned());
        }
        // A worktree whose chat is no longer ticked is in use again.
        let drop: Vec<String> = self.wts().iter().filter(|w| !self.wt_free(w)).map(|w| w.id.clone()).collect();
        for id in drop {
            self.sel.remove(&id);
        }
        cx.notify();
    }

    pub(crate) fn toggle_group(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        if self.phase != Phase::Pick {
            return;
        }
        let all_on = ids.iter().all(|i| self.sel.contains(i));
        for id in ids {
            self.manual.insert(id.clone());
            if all_on { self.sel.remove(&id) } else { self.sel.insert(id) };
        }
        let drop: Vec<String> = self.wts().iter().filter(|w| !self.wt_free(w)).map(|w| w.id.clone()).collect();
        for id in drop {
            self.sel.remove(&id);
        }
        cx.notify();
    }

    /// A step of the run, from the engine.
    pub(crate) fn step(&mut self, json: &str, cx: &mut Context<Self>) {
        let Ok(s) = serde_json::from_str::<Step>(json) else { return };
        if s.kind == "done" {
            if let Some(sum) = s.summary {
                self.freed = sum.freed.unwrap_or(self.freed);
                self.trashed = sum.trashed.unwrap_or(self.trashed);
            }
            self.phase = Phase::Done;
            self.done_at = Instant::now();
            self.said = tp("cleanup.say.done", &[("size", &fmt(self.freed, false))]);
            // Done with its tab closed: opened again, the page starts anew.
            if cx.has_global::<Kept>() {
                cx.remove_global::<Kept>();
            }
        } else if s.state == "skip" {
            self.steps.remove(&s.id);
            self.sel.remove(&s.id);
            self.manual.insert(s.id.clone());
            self.plan.retain(|x| *x != s.id);
            if !s.text.is_empty() {
                self.said = s.text;
            }
        } else {
            if s.state == "done" {
                if s.kind != "worktree" {
                    self.freed += s.freed;
                } else {
                    self.trashed += s.trashed;
                }
                // A runaway and a closed terminal's leftover blow up on the orbit as they always did.
                if let Some(p) = self.progs().iter().find(|p| p.id == s.id) {
                    if p.burn == Some(true) && let Some(pid) = p.pid {
                        crate::feed::event(crate::Event::BlowUp(pid as i32), cx);
                    }
                    if let Some(l) = &p.left {
                        crate::feed::event(crate::Event::TerminalGone(l.clone()), cx);
                    }
                }
            }
            self.steps.insert(s.id, Shown { state: s.state, text: s.text });
        }
        cx.notify();
    }

    /// Ends what the summary named, and nothing else.
    pub(crate) fn run(&mut self, items: Vec<RunItem>, window: &mut Window, cx: &mut Context<Self>) {
        if items.is_empty() || self.phase != Phase::Pick {
            return;
        }
        self.plan = items.iter().map(|i| i.id.clone()).collect();
        self.steps.clear();
        (self.freed, self.trashed) = (0.0, 0.0);
        self.phase = Phase::Run;
        self.said = tp("cleanup.say.cleaning", &[("count", &items.len().to_string())]);
        self.close_sheet(window, cx);
        self.send(items);
        cx.notify();
    }

    fn send(&self, items: Vec<RunItem>) {
        let Some(e) = self.engine.clone() else { return };
        // Blocks until it is done (about 15 s at most for the chats): a thread of its own.
        std::thread::spawn(move || {
            if let Err(why) = e.run(&items) {
                tracing::warn!("clean up: {why:#}");
            }
            crate::watch::look_now();
        });
    }

    pub(crate) fn retry(&mut self, cx: &mut Context<Self>) {
        if self.phase != Phase::Done {
            return;
        }
        let failed: Vec<String> = self.plan.iter().filter(|id| self.steps.get(*id).is_some_and(|s| s.state == "bad" || s.state == "use")).cloned().collect();
        if failed.is_empty() {
            return;
        }
        let items = failed.iter().map(|id| RunItem { kind: self.kinds.get(id).copied().unwrap_or("program").into(), id: id.clone() }).collect();
        for id in &failed {
            self.steps.remove(id);
        }
        self.plan = failed;
        self.phase = Phase::Run;
        self.send(items);
        cx.notify();
    }

    fn reset(&mut self) {
        self.phase = Phase::Pick;
        self.steps.clear();
        self.sel.clear();
        self.manual.clear();
        self.auto.clear();
        self.plan.clear();
        (self.freed, self.trashed) = (0.0, 0.0);
    }

    /// Back to the dashboard: the page closes.
    pub(crate) fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset();
        pages::close("cleanup", window, cx);
    }

    pub(crate) fn close_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet {
            layer::close_sheet(window, cx);
        }
        self.sheet_closed(cx);
    }

    /// The summary went (by its buttons or by a click beside it): what came meanwhile is shown now.
    pub(crate) fn sheet_closed(&mut self, cx: &mut Context<Self>) {
        self.sheet = false;
        if let Some(d) = self.held.take() {
            self.data = Some(d);
            self.adopt();
        }
        cx.notify();
    }

    pub(crate) fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.phase != Phase::Pick || self.sheet || self.engine.as_ref().is_some_and(|e| e.running()) {
            return;
        }
        let (cs, ps, ws) = self.picked();
        let item = |kind: &str, id: &String| RunItem { kind: kind.into(), id: id.clone() };
        let items: Vec<RunItem> = ps.iter().map(|p| item("program", &p.id)).chain(cs.iter().map(|x| item("chat", &x.id))).chain(ws.iter().map(|w| item("worktree", &w.id))).collect();
        if items.is_empty() {
            return;
        }
        let (page, text) = (cx.weak_entity(), self.sheet_text(&cs, &ps, &ws));
        let view = cx.new(|cx| Summary::new(page, text, items, cx));
        self.sheet = true;
        // `.wt-alone`: rgba(0,0,0,.32) and a 3 px blur.
        layer::sheet_veiled(view, (0.32, 3.0), window, cx);
        cx.notify();
    }
}

// ---------- the summary: every item by name, before anything happens ----------

pub(crate) struct Section {
    pub(crate) title: String,
    pub(crate) sum: String,
    pub(crate) items: Vec<(String, String, String)>,
    pub(crate) warn: Vec<bool>,
}

pub(crate) struct SheetText {
    pub(crate) title: String,
    pub(crate) sub: String,
    pub(crate) sections: Vec<Section>,
    pub(crate) notes: Vec<(&'static str, String, bool)>,
}

impl CleanupPage {
    fn sheet_text(&self, cs: &[&Chat], ps: &[&Prog], ws: &[&Wt]) -> SheetText {
        let (mem, disk, n) = self.totals();
        let trash = trash();
        let mut sections = Vec::new();
        if !cs.is_empty() {
            let mut items = Vec::new();
            for x in cs {
                items.push((x.title.clone(), format!("{} · {}", x.ai, x.folder), fmt(x.mem, false)));
                for p in self.progs().iter().filter(|p| p.chat.as_deref() == Some(&x.id)) {
                    items.push((p.name.clone().unwrap_or_default(), t("cleanup.sheet.stopsWith"), String::new()));
                }
            }
            sections.push(Section { title: tp("cleanup.sheet.endChats", &[("count", &cs.len().to_string())]), sum: fmt(cs.iter().map(|x| x.mem).sum(), false), warn: vec![false; items.len()], items });
        }
        if !ps.is_empty() {
            let items: Vec<_> = ps.iter().map(|p| (p.name.clone().unwrap_or_default(), p.chat.as_ref().and_then(|c| self.chat(c)).map(|c| c.folder.clone()).or_else(|| p.folder.clone()).unwrap_or_default(), fmt(p.mem, false))).collect();
            sections.push(Section { title: tp("cleanup.sheet.stopPrograms", &[("count", &ps.len().to_string())]), sum: fmt(ps.iter().map(|p| p.mem).sum(), false), warn: vec![false; items.len()], items });
        }
        let not_done: Vec<&Wt> = ws.iter().copied().filter(|w| w.state == "work" || (!self.wt_users(w).is_empty() && w.warn.is_some())).collect();
        if !ws.is_empty() {
            let items: Vec<_> = ws.iter().map(|w| (Self::wt_name(w), w.repo.clone(), w.size.map_or("…".into(), |s| fmt(s, true)))).collect();
            let sum = if ws.iter().any(|w| w.size.is_none()) { t("cleanup.sum.measuring") } else { fmt(ws.iter().map(|w| w.size.unwrap_or(0.0)).sum(), true) };
            let warn = ws.iter().map(|w| not_done.iter().any(|x| x.id == w.id)).collect();
            sections.push(Section { title: tp("cleanup.sheet.moveWts", &[("count", &ws.len().to_string()), ("trash", &trash)]), sum, items, warn });
        }
        let mut notes = Vec::new();
        if !cs.is_empty() {
            notes.push((icons::RESUME, tp("cleanup.sheet.chatsStay", &[("count", &cs.len().to_string())]), false));
        }
        if !ps.is_empty() {
            notes.push((icons::GEAR, tm("cleanup.sheet.programs", &[]), false));
        }
        if !ws.is_empty() {
            notes.push((icons::TRASH, tp("cleanup.sheet.worktrees", &[("trash", &trash)]), false));
        }
        for w in not_done {
            let files = w.files.filter(|f| *f > 0).or(w.warn.as_ref().map(|x| x.files)).unwrap_or(0);
            let name = Self::wt_name(w);
            let text = if files > 0 { tp("cleanup.sheet.wtDirty", &[("name", &name), ("count", &files.to_string()), ("trash", &trash)]) } else { tp("cleanup.sheet.wtCommits", &[("name", &name), ("branch", &if w.branch.is_empty() { t("cleanup.sheet.branchWord") } else { w.branch.clone() })]) };
            notes.push((icons::WARN, text, true));
        }
        let sub = [
            (mem > 0.0).then(|| tp("cleanup.sheet.freesAbout", &[("size", &fmt(mem, false))])),
            if disk > 0.0 { Some(tp("cleanup.sheet.wtsTrash", &[("size", &fmt(disk, true)), ("trash", &trash)])) } else if !ws.is_empty() { Some(tp("cleanup.bar.wtsMeasuring", &[("count", &ws.len().to_string()), ("trash", &trash)])) } else { None },
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        SheetText { title: tp("cleanup.sheet.title", &[("count", &n.to_string())]), sub, sections, notes }
    }

    pub(crate) fn wt_name(w: &Wt) -> String {
        if w.branch.is_empty() { w.id.rsplit(['/', '\\']).next().unwrap_or("").to_owned() } else { w.branch.clone() }
    }
}
