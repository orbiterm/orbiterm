//! The main window: the top bar, the chats on the left, the terminals in the middle.

use crate::activity::Activity;
use crate::chats::{ChatsEvent, ChatsView};
use crate::home::Home;
use crate::home::layout::Layout;
use crate::hub::{Hub, HubEvent, Shell};
use crate::look;
use crate::pages::{Frame, Handle};
use crate::restore::{self, Keeper};
use crate::top::{self, TopBar};
use crate::ui::{self, ask, ask::Kind, c, ca, em, fmt, mono};
use crate::workspace::{Workspace, WorkspaceEvent};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{paths, proc, t, tp};
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::launch::{self, AccountPick, Hosting, OpenFacts, OpenPlan};
use orbiterm_model::trash::Roots;
use orbiterm_term::session::{self, Launch};
use std::path::{Path, PathBuf};
use std::time::Duration;

actions!(app, [ToggleChats, BiggerText, SmallerText, DefaultText]);

/// The main window, for the screens that ask something of it.
struct Main(WeakEntity<MainWindow>);
impl Global for Main {}

/// Something for the main window to do.
pub fn with_main(window: &mut Window, cx: &mut App, f: impl FnOnce(&mut MainWindow, &mut Window, &mut Context<MainWindow>)) {
    if let Some(main) = cx.try_global::<Main>().and_then(|m| m.0.upgrade()) {
        main.update(cx, |w, cx| f(w, window, cx));
    }
}

/// The same from where no window is at hand.
pub fn with_main_app(cx: &mut App, f: impl FnOnce(&mut MainWindow, &mut Context<MainWindow>)) {
    if let Some(main) = cx.try_global::<Main>().and_then(|m| m.0.upgrade()) {
        main.update(cx, f);
    }
}

pub fn main_window(cx: &App) -> Option<AnyWindowHandle> {
    let main = cx.try_global::<Main>()?.0.upgrade()?;
    Some(main.read(cx).handle)
}

/// What a restart would cut off for good: the programs in the terminals that no AI chat brings back.
pub fn interrupted(cx: &App) -> Vec<String> {
    let Some(main) = cx.try_global::<Main>().and_then(|m| m.0.upgrade()) else { return Vec::new() };
    main.read(cx).hub.read(cx).chats.terminals.iter().filter(|t| !t.job.is_empty()).map(|t| t.job.clone()).collect()
}

/// What the screens reach of this window. They ask while something of theirs is being updated, so the answer waits its turn
/// where it changes the window itself.
struct Tabs(WeakEntity<Workspace>);

impl Tabs {
    fn with<R>(&self, cx: &mut App, f: impl FnOnce(&mut Workspace, &mut Context<Workspace>) -> R) -> Option<R> {
        self.0.update(cx, f).ok()
    }
}

impl Frame for Tabs {
    fn show_page(&self, key: &str, window: &mut Window, cx: &mut App) -> bool {
        self.with(cx, |w, cx| w.show_page(key, window, cx)).unwrap_or(false)
    }

    fn open_page(&self, page: Handle, window: &mut Window, cx: &mut App) {
        self.with(cx, |w, cx| w.open_page(page, window, cx));
    }

    fn drop_page(&self, key: &str, window: &mut Window, cx: &mut App) {
        self.with(cx, |w, cx| w.drop_page(key, window, cx));
    }

    fn front_page(&self, cx: &App) -> Option<SharedString> {
        self.0.upgrade()?.read(cx).front_page()
    }

    fn open_chat(&self, id: &str, window: &mut Window, cx: &mut App) {
        let id = id.to_owned();
        window.defer(cx, move |window, cx| with_main(window, cx, |w, window, cx| w.open_chat(&id, false, window, cx)));
    }

    fn open_terminal(&self, cwd: &Path, command: Option<Vec<String>>, window: &mut Window, cx: &mut App) {
        let cwd = cwd.to_path_buf();
        window.defer(cx, move |window, cx| {
            with_main(window, cx, |w, window, cx| {
                w.workspace.update(cx, |w, cx| w.open(Launch { cwd, command, account_dir: None }, false, window, cx));
            });
        });
    }

    fn front_dir(&self, cx: &App) -> PathBuf {
        self.0.upgrade().map_or_else(|| paths::home().to_path_buf(), |w| w.read(cx).front_dir(cx))
    }

    fn open_file(&self, path: &Path, _: &mut Window, cx: &mut App) {
        cx.open_with_system(path);
    }
}

/// The line between the chats and the tabs.
struct ChatsLine;
impl Render for ChatsLine {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub struct MainWindow {
    pub workspace: Entity<Workspace>,
    chats: Entity<ChatsView>,
    top: Entity<TopBar>,
    activity: Entity<Activity>,
    layout: Entity<Layout>,
    hub: Entity<Hub>,
    handle: AnyWindowHandle,
    keeper: Keeper,
    _subs: Vec<Subscription>,
}

impl MainWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        let workspace = cx.new(Workspace::new);
        let chats = cx.new(|cx| ChatsView::new(window, cx));
        crate::pages::set_frame(std::rc::Rc::new(Tabs(workspace.downgrade())), cx);
        cx.set_global(Main(cx.weak_entity()));
        let (top, activity) = (cx.new(|cx| TopBar::new(window, cx)), cx.new(|cx| Activity::new(&workspace, cx)));
        let layout = Layout::global(cx);
        window.focus(&workspace.focus_handle(cx), cx);
        Home::open(window, cx);
        let subs = vec![
            cx.subscribe(&workspace, |this, _, event: &WorkspaceEvent, cx| {
                if matches!(event, WorkspaceEvent::Changed | WorkspaceEvent::Front) {
                    this.tell_shells(cx);
                    this.keep(cx);
                }
            }),
            cx.subscribe(&hub, |this, _, event: &HubEvent, cx| {
                if matches!(event, HubEvent::State) {
                    this.name_tabs(cx);
                    this.tell_shells(cx);
                    this.keep(cx);
                }
            }),
            cx.subscribe_in(&chats, window, Self::on_chats),
            cx.observe(&layout, |_, _, cx| cx.notify()),
        ];
        let this = cx.weak_entity();
        let handle = window.window_handle();
        window.defer(cx, move |_, cx| {
            restore::read(cx, move |restored, tabs, cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.keeper.begin();
                        this.workspace.update(cx, |w, cx| w.restore(restored, tabs, window, cx));
                    });
                });
            });
        });
        MainWindow { workspace, chats, top, activity, layout, hub, handle, keeper: Keeper::default(), _subs: subs }
    }

    fn keep(&mut self, cx: &mut Context<Self>) {
        self.keeper.keep(&self.workspace, &self.hub, cx);
    }

    /// The app quits: what comes back is written down, or forgotten.
    pub fn leave(&mut self, for_update: bool, cx: &mut Context<Self>) {
        self.keeper.leave(for_update, &self.workspace, &self.hub, cx);
    }

    /// The engine and the chats list learn which terminals the app has.
    fn tell_shells(&mut self, cx: &mut Context<Self>) {
        let w = self.workspace.read(cx);
        let shell = |p: &crate::workspace::Pane, shown: bool| {
            let s = p.view.read(cx).session();
            Shell { name: s.name(), pid: s.pid(), cwd: s.cwd().to_string_lossy().into_owned(), shown }
        };
        let shells = w.panes.iter().map(|p| shell(p, true)).chain(w.parked.iter().map(|p| shell(p, false))).collect();
        let front = w.front().map(|p| p.view.read(cx).session().name());
        self.hub.update(cx, |hub, cx| hub.set_shells(shells, front, cx));
    }

    /// Each tab's name and status from the AI in it.
    fn name_tabs(&mut self, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let w = self.workspace.read(cx);
        let briefs: Vec<_> = w.panes.iter().chain(&w.parked).map(|p| (p.view.entity_id(), hub.brief_in(&p.view.read(cx).session().name()).cloned())).collect();
        self.workspace.update(cx, |w, cx| {
            for (id, brief) in briefs {
                w.set_brief(id, brief, cx);
            }
        });
    }

    fn on_chats(&mut self, _: &Entity<ChatsView>, event: &ChatsEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ChatsEvent::Open { id, fork } => self.open_chat(id, *fork, window, cx),
            ChatsEvent::ShowTerminal(name) => {
                self.workspace.update(cx, |w, cx| w.show(name, window, cx));
            }
            ChatsEvent::EndTerminal(name) => self.end_terminal(name.clone(), window, cx),
            ChatsEvent::NewTerminal(cwd) => self.start(cwd, None, &AccountPick::NoAccount, window, cx),
            ChatsEvent::OpenFolder => self.pick_folder(window, cx),
            ChatsEvent::EndSession(id) => self.ask_end(id.clone(), window, cx),
            ChatsEvent::Delete(ids) => self.ask_delete(ids, window, cx),
        }
    }

    /// A new terminal in a folder, with an AI's command line (Claude's as what follows `claude`).
    fn start(&mut self, cwd: &str, args: Option<Vec<String>>, account: &AccountPick, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((title, text)) = launch::folder_problem(cwd) {
            return ask::say(title, text, window, cx);
        }
        let account = args.as_ref().and_then(|a| launch::account_for(account, a, cwd));
        let command = args.map(|a| if launch::is_other_ai(&a) { a } else { std::iter::once("claude".to_owned()).chain(a).collect() });
        let dir = account.and_then(|id| ClaudeAccounts::account(Some(&id))).and_then(|a| a.env_dir().map(PathBuf::from));
        let launch = Launch { cwd: cwd.into(), command, account_dir: dir };
        self.workspace.update(cx, |w, cx| w.open(launch, false, window, cx));
    }

    fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(t("dialog.openFolder.prompt").into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let cwd = path.to_string_lossy().into_owned();
            let _ = this.update_in(cx, |this, window, cx| {
                this.hub.update(cx, |hub, cx| hub.edit(cx, |m| m.pin(&cwd)));
                this.start(&cwd, None, &AccountPick::NoAccount, window, cx);
            });
        })
        .detach();
    }

    /// A chat of the list: shown where it runs, else resumed in a new terminal.
    pub fn open_chat(&mut self, id: &str, fork: bool, window: &mut Window, cx: &mut Context<Self>) {
        let model = &self.hub.read(cx).chats;
        let brief = model.briefs.get(id).cloned();
        let live = model.briefs.values().find(|b| b.live && b.conv_id.as_deref() == Some(id)).cloned();
        let item = model.items.iter().find(|i| i.id == id).cloned();
        let running = live.as_ref().or(brief.as_ref()).filter(|b| b.live);
        let own = running.and_then(|b| b.tab.clone().or_else(|| b.pid.and_then(session::hosting).map(|s| s.name())));
        let hosting = match (&own, running.and_then(|b| b.pid)) {
            (Some(name), _) if self.workspace.read(cx).by_session(name, cx).is_some() => Hosting::Shown,
            (None, Some(pid)) if other_orbiterm(pid).is_some() => Hosting::OtherBuildOwn,
            _ => Hosting::Elsewhere,
        };
        let cwd = item.as_ref().map(|i| &i.cwd).filter(|c| !c.is_empty()).or(running.map(|b| &b.cwd)).cloned().unwrap_or_default();
        let facts = OpenFacts { hosting, window_open: false, cwd_exists: std::path::Path::new(&cwd).is_dir(), answer: None };
        let plan = launch::plan_open(id, fork, item.as_ref(), brief.as_ref(), live.as_ref(), &facts);
        self.follow(plan, own, running.and_then(|b| b.pid), window, cx);
    }

    fn follow(&mut self, plan: OpenPlan, own: Option<String>, pid: Option<i32>, window: &mut Window, cx: &mut Context<Self>) {
        match plan {
            OpenPlan::Nothing => {}
            OpenPlan::Show { .. } | OpenPlan::ReopenParked | OpenPlan::Attach { .. } => {
                if let Some(name) = own {
                    self.workspace.update(cx, |w, cx| w.show(&name, window, cx));
                }
            }
            OpenPlan::Start { cwd, args, account, .. } => self.start(&cwd, Some(args), &account, window, cx),
            OpenPlan::FolderMissing { text, .. } => ask::say(t("dialog.projectFolderNotFound"), text, window, cx),
            OpenPlan::OtherApp { title, pid } => {
                let owner = other_orbiterm(pid).unwrap_or_else(|| "Orbiterm".into());
                ask::say(tp("dialog.otherApp.title", &[("title", &title), ("owner", &owner)]), t("dialog.otherApp.body"), window, cx);
            }
            OpenPlan::AskElsewhere { title, busy, move_start, copy } => {
                let (text, _) = launch::elsewhere_text(busy);
                let labels = launch::elsewhere_buttons(busy);
                let buttons = labels.into_iter().enumerate().map(|(i, l)| (l, if i == 0 { Kind::Main } else { Kind::Plain })).collect();
                let this = cx.weak_entity();
                ask::ask(tp("dialog.elsewhere.title", &[("title", &title)]), text, buttons, window, cx, move |answer, window, cx| {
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

    /// A chat that runs in another terminal goes on here: its Claude is asked to end first, so two never write to one
    /// conversation.
    fn take_over(&mut self, pid: i32, start: OpenPlan, copy: OpenPlan, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let ended = cx
                .background_spawn(async move {
                    let seen = proc::tree(pid).into_iter().next();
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
                ask::ask(t("dialog.elsewhere.failed"), t("dialog.elsewhere.failed.body"), buttons, window, cx, move |answer, window, cx| {
                    if answer == Some(0) {
                        let _ = me.update(cx, |this, cx| this.follow(copy, None, None, window, cx));
                    }
                });
            });
        })
        .detach();
    }

    fn end_terminal(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.workspace.read(cx).by_session(&name, cx) else { return };
        let runs = session::named(&name).and_then(|s| s.pid()).is_some_and(|p| !proc::children(p).is_empty());
        let workspace = self.workspace.clone();
        let end = move |window: &mut Window, cx: &mut App| workspace.update(cx, |w, cx| w.close(id, window, cx));
        if runs {
            ask::confirm(t("chat.endTerminal.title"), t("chat.runsStops"), t("chat.endTerminal.ok"), window, cx, end);
        } else {
            end(window, cx);
        }
    }

    /// The red light of a card: a session that has ended leaves the list, a live one is asked about.
    fn ask_end(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let Some(s) = hub.sessions().iter().find(|s| s.id == id) else { return };
        if !s.live {
            return hub.engine.dismiss(&id, None);
        }
        let own = s.host.as_deref() == Some("app");
        let tty = s.tty.as_deref().map(|t| format!(" ({})", t.replace("/dev/", ""))).unwrap_or_default();
        let place = if own { t("app.end.where.win") } else { tp("app.end.where.term", &[("tty", &tty)]) };
        let busy = match s.status.as_str() {
            "busy" => t("app.end.busy"),
            "waiting" => t("app.end.waiting"),
            _ => String::new(),
        };
        let title = tp("app.end.title", &[("name", &fmt::clip(if s.title.is_empty() { &s.name } else { &s.title }, 60))]);
        let this = cx.weak_entity();
        ask::confirm(title, tp("app.end.text", &[("where", &place), ("busy", &busy)]), t("app.end.ok"), window, cx, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.end_session(&id, window, cx));
        });
    }

    fn chats_line(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("chats-line")
            .group("chats-line")
            .flex_none()
            .w(px(8.0))
            .h_full()
            .px(px(3.0))
            .cursor_col_resize()
            .tooltip(ui::tip(format!("{} · {}", t("layout.grid.sess"), t("layout.grid.reset"))))
            .on_drag(ChatsLine, |_, _, _, cx| cx.new(|_| ChatsLine))
            .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                if ev.click_count() == 2 {
                    let screen = window.viewport_size();
                    this.layout.update(cx, |l, cx| l.set_chats_width(None, screen, cx));
                }
            }))
            .child(div().size_full().bg(ca("accent", 0.75)).invisible().group_hover("chats-line", |s| s.visible()))
    }

    fn end_session(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let brief = self.hub.read(cx).chats.briefs.get(id).filter(|b| b.live).cloned();
        let pid = brief.as_ref().and_then(|b| b.pid);
        let own = brief.as_ref().and_then(|b| b.tab.clone()).and_then(|name| self.workspace.read(cx).by_session(&name, cx));
        if let Some(pane) = own {
            self.workspace.update(cx, |w, cx| w.close(pane, window, cx));
        } else if let Some(pid) = pid {
            // Another AI ends with all it started: Codex's launcher left its own program running.
            let all: Vec<i32> = if id.starts_with("ai:") { proc::descendants(pid, 6).into_iter().rev().chain([pid]).collect() } else { vec![pid] };
            for p in all {
                proc::end_one(p, false);
            }
        }
        self.hub.read(cx).engine.dismiss(id, pid);
    }

    /// Chats to the trash, where they stay 30 days. Running ones stay: they are ended first.
    fn ask_delete(&mut self, ids: &[String], window: &mut Window, cx: &mut Context<Self>) {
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
                return ask::say(t("dialog.nothingToDelete"), t("dialog.noSavedChats"), window, cx);
            }
            let count = if running + others == 1 { "1" } else { "2" };
            let text = if others == 0 { tp("dialog.running", &[("count", count)]) } else { stay.join("\n") };
            return ask::say(tp("dialog.cantDelete", &[("count", count)]), text, window, cx);
        }
        let count = chats.len().to_string();
        let title = tp("dialog.delete.title", &[("count", &count), ("title", &fmt::clip(&model.title_of(&chats[0]), 60))]);
        let body = if cfg!(windows) { "dialog.delete.winBody" } else { "dialog.delete.body" };
        let mut text = tp(body, &[("count", &count)]);
        if !stay.is_empty() {
            text = format!("{text}\n\n{}", stay.join("\n"));
        }
        let hub = self.hub.clone();
        ask::confirm(title, text, t("dialog.delete.confirm"), window, cx, move |_, cx| {
            hub.update(cx, |hub, cx| hub.edit(cx, |m| m.delete(&chats, &roots)));
        });
    }
}

/// A part of the window that is drawn again only when something in it changed.
fn still<V: Render>(view: &Entity<V>, size: impl FnOnce(StyleRefinement) -> StyleRefinement) -> impl IntoElement {
    AnyView::from(view.clone()).cached(size(StyleRefinement::default()))
}

/// The other copy of the app whose terminal a process runs in, by the name its sessions start with.
fn other_orbiterm(pid: i32) -> Option<String> {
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

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(ui::TEXT * look::ui_scale()));
        let chats_w = self.layout.read(cx).chats_width(window.viewport_size());
        div()
            .key_context("Main")
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<ChatsLine>, window, cx| {
                let screen = window.viewport_size();
                // The icons' bar and the gaps are before it.
                let w = (ev.event.position.x - px(68.0)).clamp(px(180.0), screen.width * 0.45);
                this.layout.update(cx, |l, cx| l.set_chats_width(Some(w), screen, cx));
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(c("bg"))
            .text_color(c("txt"))
            .text_size(em(1.0))
            .font_family(mono())
            .on_action(cx.listener(|this, _: &ToggleChats, _, cx| this.chats.update(cx, |v, cx| v.toggle_saved(cx))))
            .on_action(|_: &BiggerText, window, _| look::text_size(Some(1.0), window))
            .on_action(|_: &SmallerText, window, _| look::text_size(Some(-1.0), window))
            .on_action(|_: &DefaultText, window, _| look::text_size(None, window))
            .child(still(&self.top, |s| s.h(top::height()).w_full().flex_none()))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .p(px(8.0))
                    .child(still(&self.activity, |s| s.w(px(48.0)).h_full().flex_none()))
                    .child(div().w(px(8.0)).flex_none())
                    .child(still(&self.chats, |s| s.w(chats_w).h_full().flex_none()))
                    .child(self.chats_line(cx))
                    .child(div().flex_1().min_w_0().h_full().border_1().border_color(ui::line()).child(still(&self.workspace, |s| s.size_full()))),
            )
            .children(ui::layer::layers(window, cx))
            .children(ask::layer(window, cx))
    }
}
