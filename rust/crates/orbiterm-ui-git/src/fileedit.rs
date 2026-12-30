//! The files open in Source Control's card, over the tab model `orbiterm_git::editor::Editor`. The model does no work of its
//! own; this file runs its jobs on threads, carries out its events, and wakes it when it says it is due. They stay open while
//! the page is closed.

use crate::fileview::FileView;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_git::editor::{CloseAnswer, Editor, Event, Next, Place};
use orbiterm_git::files as disk;
use orbiterm_ui::ask::{self, Kind, Look};
use orbiterm_ui::code::Kept;
use orbiterm_ui::layer;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A file is to be shown: Source Control picks its tab.
pub struct Shown {
    pub id: u64,
    pub new: bool,
}

pub struct Files {
    pub editor: Editor,
    views: HashMap<u64, Entity<FileView>>,
    /// The file in front, and the find bar as one that was closed left it: the next one goes on with it.
    front: Option<u64>,
    bar: Option<Kept>,
    /// The files whose app was asked for.
    named: HashSet<u64>,
    /// Which wake-up is the current one.
    turn: u64,
    /// The jobs on their threads, and who waits until there are none.
    jobs: usize,
    idle: Vec<async_channel::Sender<()>>,
    quitting: bool,
    /// What the model said meanwhile, for when it doesn't come to that.
    later: Vec<Event>,
}

impl EventEmitter<Shown> for Files {}

struct GlobalFiles(Entity<Files>);
impl Global for GlobalFiles {}

/// The one `Files` of the app.
pub fn files(cx: &mut App) -> Entity<Files> {
    if let Some(g) = cx.try_global::<GlobalFiles>() {
        return g.0.clone();
    }
    let e = cx.new(|_| Files { editor: Editor::new(), views: HashMap::new(), front: None, bar: None, named: HashSet::new(), turn: 0, jobs: 0, idle: vec![], quitting: false, later: vec![] });
    cx.set_global(GlobalFiles(e.clone()));
    e
}

/// A file the user clicked in a terminal (`terminal`: it may be written), or asked for from a page inside one of `roots`.
pub fn open_file(path: &str, line: Option<u32>, roots: &[String], terminal: bool, cwd: &str, window: &mut Window, cx: &mut App) {
    files(cx).update(cx, |f, cx| {
        if !terminal {
            return f.ask(path, line, None, roots, cwd, window, cx);
        }
        let next = f.editor.open(path, line.map(|line| Place { line, column: 1 }), cwd);
        f.run(next, window.window_handle(), cx);
    });
}

/// A new file without a name.
pub fn new_file(window: &mut Window, cx: &mut App) {
    files(cx).update(cx, |f, cx| {
        let next = f.editor.new_file();
        f.run(next, window.window_handle(), cx);
    });
}

/// Whether a file has changes that aren't on the disk.
pub fn dirty(cx: &App) -> bool {
    cx.try_global::<GlobalFiles>().is_some_and(|g| g.0.read(cx).editor.tabs().iter().any(|t| t.dirty()))
}

/// The app quits: saves every file and keeps the new ones' text. Done once all of it came back, with the names of the files
/// whose changes would still be lost. Shows nothing itself.
pub fn quit(window: &mut Window, cx: &mut App) -> Task<Vec<String>> {
    let Some(files) = cx.try_global::<GlobalFiles>().map(|g| g.0.clone()) else { return Task::ready(vec![]) };
    files.update(cx, |f, cx| {
        if f.editor.tabs().is_empty() && f.jobs == 0 {
            return Task::ready(vec![]);
        }
        f.quitting = true;
        let win = window.window_handle();
        let next = f.editor.quit();
        f.run(next, win, cx);
        let (tell, done) = async_channel::bounded(1);
        if f.jobs > 0 {
            f.idle.push(tell);
        }
        cx.spawn(async move |this, cx| {
            // Closed at once when there is nothing to wait for.
            let _ = done.recv().await;
            this.update(cx, |f, cx| {
                f.quitting = false;
                let events = std::mem::take(&mut f.later);
                f.run(Next { jobs: vec![], events }, win, cx);
                f.editor.unsaved().into_iter().map(|t| t.name.clone()).collect()
            })
            .unwrap_or_default()
        })
    })
}

impl Files {
    /// Does what the model asks: its jobs on threads, its events in the window.
    pub(crate) fn run(&mut self, next: Next, win: AnyWindowHandle, cx: &mut Context<Self>) {
        for job in next.jobs {
            self.jobs += 1;
            cx.spawn(async move |this, cx| {
                let done = cx.background_executor().spawn(async move { job.run() }).await;
                let _ = this.update(cx, |this, cx| {
                    let next = this.editor.finish(done);
                    this.run(next, win, cx);
                    this.jobs -= 1;
                    if this.jobs == 0 {
                        this.idle.clear();
                    }
                });
            })
            .detach();
        }
        if self.quitting {
            // Nothing is asked now: what isn't saved is named to the app, which asks.
            for e in next.events {
                match e {
                    Event::Confirm { id, .. } => drop(self.editor.confirmed(id, false)),
                    e => self.later.push(e),
                }
            }
        } else if !next.events.is_empty() {
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = win.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        for e in next.events {
                            this.event(e, window, cx);
                        }
                    });
                });
            });
        }
        self.wake(win, cx);
        cx.notify();
    }

    /// Wakes the model when it says it is due; with nothing to do there is no timer.
    fn wake(&mut self, win: AnyWindowHandle, cx: &mut Context<Self>) {
        self.turn += 1;
        let turn = self.turn;
        let Some(at) = self.editor.due() else { return };
        let wait = (at - orbiterm_base::now_ms()).max(30.0);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(wait as u64)).await;
            let _ = this.update(cx, |this, cx| {
                if this.turn == turn {
                    let next = this.editor.tick();
                    this.run(next, win, cx);
                }
            });
        })
        .detach();
    }

    /// Whether Source Control is in front, in a window that can be seen: the model looks at the disk only then, and what was typed is
    /// saved when it no longer is.
    pub(crate) fn set_shown(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.editor.set_shown(shown);
        let next = if shown { next } else { next.and(self.editor.save_all()) };
        if !next.jobs.is_empty() || !next.events.is_empty() {
            self.run(next, window.window_handle(), cx);
        } else {
            self.wake(window.window_handle(), cx);
        }
    }

    pub(crate) fn edited(&mut self, id: u64, text: &str, win: AnyWindowHandle, cx: &mut Context<Self>) {
        let was = self.editor.tab(id).map(|t| t.dirty());
        self.editor.edited(id, text);
        self.wake(win, cx);
        if self.editor.tab(id).map(|t| t.dirty()) != was {
            cx.notify();
        }
    }

    /// Reads the files' dates now rather than at the next turn.
    pub(crate) fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.editor.look();
        self.run(next, window.window_handle(), cx);
    }

    pub(crate) fn save_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.editor.save_all();
        self.run(next, window.window_handle(), cx);
    }

    pub(crate) fn close(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.editor.close(id);
        self.run(next, window.window_handle(), cx);
    }

    /// A file a page asked for: a link in the Markdown tab `from`, or one inside `roots`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ask(&mut self, path: &str, line: Option<u32>, from: Option<u64>, roots: &[String], cwd: &str, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.editor.ask(path, line, from, roots, cwd);
        self.run(next, window.window_handle(), cx);
    }

    /// The save key: a new file asks where it goes.
    pub(crate) fn save_key(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.editor.save_key(id);
        self.run(next, window.window_handle(), cx);
    }

    /// A tab's text on the screen, while it is open.
    pub fn view(&self, id: u64) -> Option<Entity<FileView>> {
        self.views.get(&id).cloned()
    }

    /// The tab is in front now, with the keyboard.
    pub(crate) fn show(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.editor.show(id);
        let Some(tab) = self.editor.tab(id) else { return };
        let view = match self.views.get(&id) {
            Some(v) => v.clone(),
            None => {
                let (name, text) = (tab.path.clone().unwrap_or_else(|| tab.name.clone()), tab.text().clone());
                let me = cx.entity();
                let view = cx.new(|cx| FileView::new(id, &name, &text, me, window, cx));
                self.views.insert(id, view.clone());
                view
            }
        };
        self.find_app(id, cx);
        let before = self.front.replace(id).filter(|f| *f != id).and_then(|f| self.view(f));
        let bar = self.bar.take();
        // It reads this again.
        window.defer(cx, move |window, cx| {
            let bar = before.map(|b| b.update(cx, |b, cx| b.give_bar(cx))).or(bar);
            view.update(cx, |v, cx| {
                if let Some(bar) = bar {
                    v.take_bar(bar, window, cx);
                }
                if let Some(place) = place {
                    v.go_to(place, window, cx);
                }
                v.focus(window, cx);
            });
        });
        cx.notify();
    }

    /// The app the file opens in otherwise, for its button's name.
    fn find_app(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(path) = self.editor.tab(id).and_then(|t| t.path.clone()) else { return };
        if !self.named.insert(id) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let app = cx.background_executor().spawn(async move { disk::app_name(&path) }).await;
            let _ = this.update(cx, |this, cx| {
                this.editor.set_app(id, app);
                cx.notify();
            });
        })
        .detach();
    }

    /// In its app, once saved.
    pub(crate) fn open_outside(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.editor.save(id);
        let Some(path) = self.editor.tab(id).and_then(|t| t.path.clone()) else { return };
        self.run(next, window.window_handle(), cx);
        let (tell, done) = async_channel::bounded(1);
        if self.jobs > 0 {
            self.idle.push(tell);
        }
        cx.spawn(async move |_, cx| {
            let _ = done.recv().await;
            cx.update(|cx| cx.open_with_system(Path::new(&path)))
        })
        .detach();
    }

    fn event(&mut self, e: Event, window: &mut Window, cx: &mut Context<Self>) {
        let win = window.window_handle();
        match e {
            Event::Show(id) => {
                let new = self.editor.tab(id).is_some_and(|t| t.untitled());
                let this = cx.weak_entity();
                // The page reads this when it opens.
                window.defer(cx, move |window, cx| {
                    crate::show_page(window, cx);
                    let _ = this.update(cx, |_, cx| cx.emit(Shown { id, new }));
                });
            }
            Event::Text(id) => {
                if let (Some(view), Some(tab)) = (self.view(id), self.editor.tab(id)) {
                    let text = tab.text().clone();
                    window.defer(cx, move |window, cx| view.update(cx, |v, cx| v.set_text(&text, window, cx)));
                }
            }
            Event::Say(m) => layer::toast(m, cx),
            Event::Confirm { id, path, from } => {
                let (dir, name) = path.rsplit_once(['/', '\\']).unwrap_or(("", &path));
                let home = orbiterm_base::paths::home().to_string_lossy();
                let dir = dir.strip_prefix(&*home).map_or(dir.to_string(), |rest| format!("~{rest}"));
                let (title, text) = (tp("chat.file.save.title", &[("name", name)]), tp("chat.file.save.text", &[("from", &from.text()), ("folder", &dir)]));
                let this = cx.weak_entity();
                ask::system(Look::Plain).ask(title, text, vec![(t("common.cancel"), Kind::Plain), (t("editor.save"), Kind::Main)], window, cx, move |answer, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let next = this.editor.confirmed(id, answer == Some(1));
                        this.run(next, win, cx);
                    });
                });
            }
            Event::SaveAs { id, name } => self.save_as(id, &name, win, cx),
            Event::AskClose { id, name } => {
                let this = cx.weak_entity();
                // Enter takes the first that isn't plain: Save.
                let buttons = vec![(t("common.cancel"), Kind::Plain), (t("editor.dontSave"), Kind::Plain), (t("editor.save"), Kind::Main)];
                ask::system(Look::Warning).sheet().ask(tp("editor.saveAsk.title", &[("name", &name)]), t("editor.saveAsk.detail"), buttons, window, cx, move |answer, _, cx| {
                    let answer = match answer {
                        Some(1) => CloseAnswer::DontSave,
                        Some(2) => CloseAnswer::Save,
                        _ => CloseAnswer::Cancel,
                    };
                    let _ = this.update(cx, |this, cx| {
                        let next = this.editor.close_answer(id, answer);
                        this.run(next, win, cx);
                    });
                });
            }
            Event::Closed(id) => {
                let view = self.views.remove(&id);
                if self.front == Some(id) {
                    self.front = None;
                    self.bar = view.map(|v| v.update(cx, |v, cx| v.give_bar(cx)));
                }
                self.named.remove(&id);
                if let Some(page) = crate::scm::open_page(cx) {
                    window.defer(cx, move |window, cx| page.update(cx, |p, cx| p.after_close(window, cx)));
                }
            }
            // An app or a script is shown in its folder: a click on a path never starts one.
            Event::Outside(path) if orbiterm_cloud::safeopen::runs(Path::new(&path)) => cx.reveal_path(Path::new(&path)),
            Event::Outside(path) => cx.open_with_system(Path::new(&path)),
        }
        cx.notify();
    }

    /// The system's own save panel for a new file.
    fn save_as(&mut self, id: u64, name: &str, win: AnyWindowHandle, cx: &mut Context<Self>) {
        let dir = self.editor.tab(id).map(|t| t.cwd.clone()).filter(|d| Path::new(d).is_dir()).map_or_else(|| orbiterm_base::paths::home().to_path_buf(), PathBuf::from);
        let picked = cx.prompt_for_new_path(&dir, Some(name));
        cx.spawn(async move |this, cx| {
            let picked = picked.await.ok().and_then(|r| r.ok()).flatten();
            let _ = this.update(cx, |this, cx| match picked {
                Some(p) => {
                    let next = this.editor.save_as(id, &p.to_string_lossy());
                    this.named.remove(&id);
                    this.run(next, win, cx);
                }
                None => this.editor.not_saved(id),
            });
        })
        .detach();
    }
}
