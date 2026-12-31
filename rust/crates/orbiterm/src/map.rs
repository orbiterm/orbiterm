//! The orbit map (`orbiterm-map`) and what only the app can tell it: its terminals, what closed ones left running, the
//! programs that burn a core. Nothing is measured while the map is closed.

use crate::hub::Hub;
use crate::{cleanup, desk};
use gpui::*;
use orbiterm_base::{paths, proc};
use orbiterm_cloud::platform;
use orbiterm_engine::runaways::Left;
use orbiterm_base::folders::tildify;
use orbiterm_map::map::{self, TermIn};
use orbiterm_ui::front;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

thread_local! {
    /// Only one feeds: the map closed and opened again within two seconds would keep the one before.
    static FEED: RefCell<Option<Task<()>>> = const { RefCell::new(None) };
    static FEEDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct ForMap;

impl map::Host for ForMap {
    fn open_terminal(&self, id: &str, window: &mut Window, cx: &mut App) {
        desk::show(id, window, cx);
    }

    fn open_danger(&self, pid: Option<i64>, left: bool, cx: &mut App) {
        let pid = pid.unwrap_or(0) as i32;
        crate::window::in_main(cx, move |_, cx| if left { cleanup::open_left(pid, cx) } else { cleanup::open_runaway(pid, cx) });
    }

    fn covered(&self, window: &Window, cx: &mut App) -> bool {
        // The front to back order is only told on the Mac.
        let (Some(desk), Some(stack)) = (desk::Desk::try_global(cx), cx.window_stack()) else { return false };
        let chats = desk.read(cx).terminal_windows();
        let (me, mine, screen) = (window.window_handle(), window.bounds(), window.display(cx).map(|d| d.id()));
        let area = |b: Bounds<Pixels>| f32::from(b.size.width) * f32::from(b.size.height);
        // Not in it, it isn't on the screen: nothing lies over it.
        let Some(at) = stack.iter().position(|w| *w == me) else { return false };
        stack.into_iter().take(at).filter(|w| chats.iter().any(|c| c.0 == *w)).any(|w| {
            w.update(cx, |_, w, cx| w.is_visible() && w.display(cx).map(|d| d.id()) == screen && area(w.bounds().intersect(&mine)) >= area(mine) * 0.95)
                .unwrap_or(false)
        })
    }
}

/// The dashboard's decorations rest where the map draws less.
impl front::Host for ForMap {
    fn covered(&self, cx: &mut App) -> Option<AnyWindowHandle> {
        let main = crate::window::main_window(cx)?;
        main.update(cx, |_, window, cx| map::Host::covered(self, window, cx)).ok()?.then_some(main)
    }
}

pub fn init(cx: &mut App) {
    map::set_host(Rc::new(ForMap), cx);
    front::set_host(Rc::new(ForMap), cx);
    cleanup::on_runaways(map::set_runaways, cx);
}

/// The map is on the screen (the dashboard's panel draws it): the terminals and the runaways are looked at while it is.
pub fn watch(cx: &mut App) {
    if FEEDING.replace(true) {
        return;
    }
    map::set_runaways(&cleanup::found(cx).0, cx);
    feed(cx);
}

/// Every two seconds while the map is open: the terminals without an AI (one with an AI is a session on the orbit) and how long
/// nobody has touched the computer.
fn feed(cx: &mut App) {
    FEED.set(Some(cx.spawn(async move |cx| {
        let (mut before, mut told) = (Use::new(), None);
        while cx.update(|cx| map::shown(cx)) {
            let (shells, left) = cx.update(|cx| (plain_shells(cx), cleanup::found(cx).1));
            let (now, cars, idle) = cx.background_spawn(async move { measure(shells, left, before) }).await;
            before = now;
            cx.update(|cx| {
                if told.as_ref() != Some(&cars) {
                    map::set_terminals(cars.clone(), cx);
                }
                map::set_idle(idle, cx);
            });
            told = Some(cars);
            cx.background_executor().timer(Duration::from_secs(2)).await;
        }
        FEEDING.set(false);
    })));
}

/// The names and shells of the terminals no AI runs in, the closed ones that go on too.
fn plain_shells(cx: &mut App) -> Vec<(String, proc::Pid, String)> {
    let hub = Hub::global(cx);
    let hub = hub.read(cx);
    hub.chats.terminals.iter().filter_map(|t| Some((t.id.clone(), hub.shell(&t.id)?.pid?, t.cwd.clone()))).collect()
}

type Use = HashMap<proc::Pid, (u64, Instant)>;

/// The map's cars, and what each program had used of the processor by now.
fn measure(shells: Vec<(String, proc::Pid, String)>, left: Vec<Left>, before: Use) -> (Use, Vec<TermIn>, f64) {
    let mut now = Use::new();
    // Percent of a core since the last look.
    let mut busy = |key: proc::Pid, all: &[proc::Pid]| {
        let used: u64 = all.iter().filter_map(|p| proc::info(*p)).map(|i| i.cpu_time).sum();
        let at = Instant::now();
        now.insert(key, (used, at));
        before.get(&key).filter(|b| used >= b.0).map_or(0.0, |b| (used - b.0) as f64 / at.duration_since(b.1).as_nanos().max(1) as f64 * 100.0).round()
    };
    let folder = |cwd: &str| Path::new(cwd).file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut cars: Vec<TermIn> = Vec::new();
    for (id, shell, cwd) in shells {
        let cwd = proc::cwd(shell).map_or(cwd, |p| p.to_string_lossy().into_owned());
        let cwd = if cwd.is_empty() { paths::home().to_string_lossy().into_owned() } else { cwd };
        let jobs = proc::descendants(shell, 8);
        let cpu = if jobs.is_empty() { 0.0 } else { busy(shell, &jobs) as f32 };
        let cmd = jobs.first().and_then(|p| proc::arguments(*p)).map(label).unwrap_or_default();
        cars.push(TermIn { id, cwd: tildify(&cwd), dir: folder(&cwd), cmd, running: !jobs.is_empty(), cpu, ..Default::default() });
    }
    for l in left {
        let all: Vec<proc::Pid> = std::iter::once(l.pid).chain(proc::descendants(l.pid, 8)).collect();
        let cpu = busy(l.pid, &all);
        cars.push(TermIn {
            id: format!("left:{}:{}", l.pid, l.started as i64),
            cwd: tildify(&l.cwd),
            dir: folder(&l.cwd),
            cmd: label(l.args),
            running: true,
            cpu: cpu as f32,
            left: true,
            pid: Some(l.pid.into()),
        });
    }
    cars.sort_by(|a, b| a.id.cmp(&b.id));
    (now, cars, platform::idle_seconds())
}

/// A command line as a car's sign: programs without their folders, `node` before a script left out, 48 characters.
fn label(args: Vec<String>) -> String {
    // A process that renamed itself (npm: "npm exec remotion studio") pads its arguments with spaces.
    let mut parts: Vec<&str> = args.iter().map(|a| a.trim()).filter(|a| !a.is_empty()).map(|a| a.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or(a)).collect();
    if parts.len() > 1 && ["node", "nodejs", "node.exe"].contains(&parts[0]) {
        parts.remove(0);
    }
    let all = parts.join(" ");
    if all.chars().count() > 48 { all.chars().take(47).chain(['…']).collect() } else { all }
}
