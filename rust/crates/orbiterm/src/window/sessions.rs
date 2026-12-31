//! Opening, following, taking over, ending and deleting chats from the main window.
use super::*;
use crate::workspace::{Along, Card, end_ai};
use orbiterm_model::session::AI_SHOWS;
use orbiterm_term::Session;
use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::{Arc, Weak};

/// The other copy of the app whose terminal a process runs in, by the name its sessions start with.
pub(super) fn other_orbiterm(pid: i32) -> Option<String> {
    let mut cur = pid;
    for _ in 0..8 {
        if let Some(name) = proc::environment_variable(cur, "ORBITERM_SESSION") {
            return (!name.starts_with(&orbiterm_model::session::prefix())).then(|| {
                if name.starts_with("atls-") {
                    t("system.owner.staging")
                } else if name.starts_with("atld-") {
                    t("system.owner.dev")
                } else {
                    "Orbiterm".into()
                }
            });
        }
        cur = proc::parent(cur).filter(|p| *p > 1)?;
    }
    None
}

/// A saved chat on its way back: the terminal it is resumed in, once that is there, and what forgets it.
pub(super) struct Resuming {
    terminal: Rc<OnceCell<Weak<Session>>>,
    _until: Task<()>,
}

impl MainWindow {
    /// A chat of the list: shown where it runs, else resumed in a new terminal.
    pub fn open_chat(&mut self, id: &str, fork: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Another AI has no conversation to take over from its terminal: that comes to the front.
        if !fork && id.starts_with("ai:") && show_outside(id, cx) {
            return;
        }
        let model = &self.hub.read(cx).chats;
        let brief = model.briefs.get(id).cloned();
        let live = model.briefs.values().find(|b| b.live && b.conv_id.as_deref() == Some(id)).cloned();
        let item = model.items.iter().find(|i| i.id == id).cloned();
        let running = live.as_ref().or(brief.as_ref()).filter(|b| b.live);
        let own = running.and_then(|b| b.tab.clone().or_else(|| b.pid.and_then(session::hosting).map(|s| s.name())));
        let hosting = match (&own, running.and_then(|b| b.pid)) {
            (Some(name), _) if desk::has(name, cx) => Hosting::Shown,
            (None, Some(pid)) if other_orbiterm(pid).is_some() => Hosting::OtherBuildOwn,
            _ => Hosting::Elsewhere,
        };
        let cwd = item.as_ref().map(|i| &i.cwd).filter(|c| !c.is_empty()).or(running.map(|b| &b.cwd)).cloned().unwrap_or_default();
        let facts = OpenFacts { hosting, window_open: false, cwd_exists: std::path::Path::new(&cwd).is_dir(), answer: None };
        let plan = launch::plan_open(id, fork, item.as_ref(), brief.as_ref(), live.as_ref(), &facts);
        self.follow(plan, own, running.and_then(|b| b.pid), window, cx);
    }

    pub(super) fn follow(&mut self, plan: OpenPlan, own: Option<String>, pid: Option<i32>, window: &mut Window, cx: &mut Context<Self>) {
        match plan {
            OpenPlan::Nothing => {}
            OpenPlan::Show { .. } | OpenPlan::ReopenParked | OpenPlan::Attach { .. } => {
                if let Some(name) = own {
                    desk::show(&name, window, cx);
                }
            }
            OpenPlan::Start { cwd, args, session_id, title, account, origin_pid } => {
                if session_id.as_ref().is_some_and(|id| self.resumes(id, window, cx)) {
                    return;
                }
                let terminal = Rc::new(OnceCell::new());
                let given = terminal.clone();
                let from = origin_pid.and_then(outside::original);
                let started = self.start(&cwd, Some(args), &account, window, cx, move |name, _, cx| {
                    desk::call(name, title, cx);
                    if let Some(session) = session::named(name) {
                        let _ = given.set(Arc::downgrade(&session));
                    }
                    if let Some(from) = from
                        && let Some(view) = desk::view_of(name, cx)
                    {
                        outside::copied(view.entity_id(), from, cx);
                    }
                });
                let Some(id) = session_id else { return started.detach() };
                let (key, opened) = (id.clone(), terminal.clone());
                let until = cx.spawn(async move |this, cx| {
                    started.await;
                    // Its shell runs: the engine says by itself that the chat is live once the AI shows there.
                    if opened.get().and_then(Weak::upgrade).is_some_and(|s| !s.failed()) {
                        cx.background_executor().timer(Duration::from_millis(AI_SHOWS as u64)).await;
                    }
                    let _ = this.update(cx, |this, _| this.resuming.remove(&key));
                });
                self.resuming.insert(id, Resuming { terminal, _until: until });
            }
            OpenPlan::FolderMissing { text, .. } => {
                come_up(window, false, cx);
                ask::system(Look::Warning).say(t("dialog.projectFolderNotFound"), text, window, cx);
            }
            OpenPlan::OtherApp { title, pid } => {
                come_up(window, false, cx);
                let owner = other_orbiterm(pid).unwrap_or_else(|| "Orbiterm".into());
                let buttons = vec![(t("dialog.otherApp.show"), Kind::Main), (t("common.cancel"), Kind::Plain)];
                ask::system(Look::Info).ask(tp("dialog.otherApp.title", &[("title", &title), ("owner", &owner)]), t("dialog.otherApp.body"), buttons, window, cx, move |answer, _, _| {
                    if answer == Some(0) {
                        outside::show(pid);
                    }
                });
            }
            OpenPlan::AskElsewhere { title, busy, move_start, copy } => {
                come_up(window, false, cx);
                let (text, _) = launch::elsewhere_text(busy);
                let labels = launch::elsewhere_buttons(busy);
                let buttons = labels.into_iter().enumerate().map(|(i, l)| (l, if i == 0 { Kind::Main } else { Kind::Plain })).collect();
                let this = cx.weak_entity();
                ask::system(Look::Info).ask(tp("dialog.elsewhere.title", &[("title", &title)]), text, buttons, window, cx, move |answer, window, cx| {
                    let answer = answer.map_or("cancel", |i| launch::elsewhere_answer(busy, i));
                    let _ = this.update(cx, |this, cx| match (answer, move_start, pid) {
                        ("move", Some(start), Some(pid)) => this.take_over(pid, *start, *copy, window, cx),
                        ("copy", ..) => this.follow(*copy, None, None, window, cx),
                        _ => {}
                    });
                });
            }
        }
    }

    /// Whether this chat is on its way back already (a double click, or a press while it takes long): its terminal comes to the
    /// front, once there is one. Two terminals would write to one conversation.
    fn resumes(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(r) = self.resuming.get(id) else { return false };
        let Some(terminal) = r.terminal.get() else { return true };
        // One that failed or ended meanwhile is in nobody's way.
        terminal.upgrade().is_some_and(|s| !s.failed() && !s.finished() && desk::show(&s.name(), window, cx))
    }

    /// A chat that runs in another terminal goes on here: its Claude is asked to end first, so two never write to one
    /// conversation.
    pub(super) fn take_over(&mut self, pid: i32, start: OpenPlan, copy: OpenPlan, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let ended = cx
                .background_spawn(async move {
                    let seen = proc::seen(pid);
                    proc::end_one(pid, false);
                    for step in 0..40 {
                        if !seen.as_ref().is_some_and(proc::Seen::alive) {
                            std::thread::sleep(Duration::from_millis(300));
                            return true;
                        }
                        if step == 15 {
                            proc::end_one(pid, false);
                        }
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    false
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if ended {
                    return this.follow(start, None, None, window, cx);
                }
                let me = cx.weak_entity();
                let buttons = vec![(t("dialog.elsewhere.copy"), Kind::Main), (t("common.cancel"), Kind::Plain)];
                ask::system(Look::Info).ask(t("dialog.elsewhere.failed"), t("dialog.elsewhere.failed.body"), buttons, window, cx, move |answer, window, cx| {
                    if answer == Some(0) {
                        let _ = me.update(cx, |this, cx| this.follow(copy, None, None, window, cx));
                    }
                });
            });
        })
        .detach();
    }

    pub(super) fn end_terminal(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let mut before = None;
        desk::with(&name, window, cx, |w, id, _, cx| before = Some(w.before_end(id, cx)));
        let Some((along, question)) = before else { return };
        let end = move |window: &mut Window, cx: &mut App| {
            desk::with(&name, window, cx, |w, id, window, cx| _ = w.end_told(id, along, window, cx));
        };
        match question {
            Some([title, text, yes]) => ask::system(Look::Warning).confirm(title, text, yes, window, cx, end),
            None => end(window, cx),
        }
    }

    /// The red light of a card: a session that has ended leaves the list, a live one is asked about.
    pub(super) fn ask_end(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let Some(s) = hub.sessions().iter().find(|s| s.id == id) else { return };
        if !s.live {
            hub.engine.dismiss(&id, None);
            return self.chats.update(cx, |chats, cx| chats.end_card(&id, cx));
        }
        let own = s.host.as_deref() == Some("app");
        let tty = s.tty.as_deref().map(|t| format!(" ({})", t.replace("/dev/", ""))).unwrap_or_default();
        let place = if own { t("app.end.where.win") } else { tp("app.end.where.term", &[("tty", &tty)]) };
        let busy = match s.status.as_str() {
            "busy" => t("app.end.busy"),
            "waiting" => t("app.end.waiting"),
            _ => String::new(),
        };
        let (name, called) = if modes::names_on() { (modes::name(&s.name), streamer::fake("title", &s.title)) } else { (s.name.clone(), s.title.clone()) };
        let title = tp("app.end.title", &[("name", &fmt::clip(if called.is_empty() { &name } else { &called }, 60))]);
        let terminal = hub.chats.briefs.get(&id).and_then(|b| b.tab.clone());
        let (mut along, mut copied) = (Along::default(), None);
        if let Some(name) = terminal {
            desk::with(&name, window, cx, |w, id, _, cx| (along, copied) = w.before_card(id, cx));
        }
        let text = copied.unwrap_or_else(|| tp("app.end.text", &[("where", &place), ("busy", &busy)])) + &along.told();
        let this = cx.weak_entity();
        ask::confirm(title, text, t("app.end.ok"), window, cx, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.end_session(&id, along, window, cx));
        });
    }

    pub(super) fn end_session(&mut self, id: &str, along: Along, window: &mut Window, cx: &mut Context<Self>) {
        let brief = self.hub.read(cx).chats.briefs.get(id).filter(|b| b.live).cloned();
        let pid = brief.as_ref().and_then(|b| b.pid);
        let own = brief.as_ref().and_then(|b| b.tab.clone());
        // In another program's terminal only the AI ends too.
        let mut card = Card::OnlyAi;
        if let Some(name) = own {
            desk::with(&name, window, cx, |w, at, window, cx| card = w.end_card(at, along, window, cx));
        }
        match (card, pid) {
            (Card::Held, _) => return,
            (Card::OnlyAi, Some(pid)) => end_ai(id, pid),
            _ => {}
        }
        self.hub.read(cx).engine.dismiss(id, pid);
        self.chats.update(cx, |chats, cx| chats.end_card(id, cx));
    }

    /// Chats to the trash, where they stay 30 days. Running ones stay: they are ended first.
    pub(super) fn ask_delete(&mut self, ids: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let roots = Roots::for_user();
        let model = &self.hub.read(cx).chats;
        let (chats, running, others) = model.deletable(ids, &roots);
        let mut stay = Vec::new();
        if running > 0 {
            stay.push(tp("dialog.stay.running", &[("count", &running.to_string())]));
        }
        if others > 0 {
            stay.push(tp("dialog.stay.unsaved", &[("count", &others.to_string())]));
        }
        if chats.is_empty() {
            if running + others == 0 {
                return ask::system(Look::Plain).say(t("dialog.nothingToDelete"), t("dialog.noSavedChats"), window, cx);
            }
            let count = if running + others == 1 { "1" } else { "2" };
            let text = if others == 0 { tp("dialog.running", &[("count", count)]) } else { stay.join("\n") };
            return ask::system(Look::Plain).say(tp("dialog.cantDelete", &[("count", count)]), text, window, cx);
        }
        let count = chats.len().to_string();
        let title = tp("dialog.delete.title", &[("count", &count), ("title", &fmt::clip(&model.title_of(&chats[0]), 60))]);
        let body = if cfg!(windows) { "dialog.delete.winBody" } else { "dialog.delete.body" };
        let mut text = tp(body, &[("count", &count)]);
        if !stay.is_empty() {
            text = format!("{text}\n\n{}", stay.join("\n"));
        }
        let hub = self.hub.clone();
        ask::system(Look::Warning).confirm(title, text, t("dialog.delete.confirm"), window, cx, move |_, cx| {
            hub.update(cx, |hub, cx| hub.edit(cx, |m| m.delete(&chats, &roots)));
        });
    }
}
