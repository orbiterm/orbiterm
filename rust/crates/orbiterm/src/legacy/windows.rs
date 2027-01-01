//! What the Electron app left: its session host, a program outside the app's folder, keeps the terminals running through the
//! installer's change of the app. It is asked what runs and what each showed, over its pipe; which windows they were in is in
//! settings.json (`terminalLayout`, the windows with more than one terminal, and `tabNames`). This app can't show the host's own
//! terminals, so they end there once they are written down here, and start again in this app's host.

use super::{Node, Plan, Win, ai_under, given};
use anyhow::Context;
use orbiterm_base::paths;
use orbiterm_base::proc::{self, Pid};
use orbiterm_model::session::{Ai, Entry, OWN_PREFIX};
use orbiterm_term::vt::Vt;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A terminal the old host runs.
pub struct Held {
    id: String,
    pid: Pid,
    /// What the old app wrote down of it: cwd, title, account.
    meta: Value,
    /// What it printed last, as a terminal reads it.
    replay: String,
}

/// The line to the host: one JSON object per line each way, an answer known by its `rid`.
struct Line<S>(BufReader<S>, u32);

impl<S: Read + Write> Line<S> {
    fn new(stream: S) -> Self {
        Line(BufReader::new(stream), 0)
    }

    fn tell(&mut self, message: Value) -> anyhow::Result<()> {
        let stream = self.0.get_mut();
        stream.write_all(format!("{message}\n").as_bytes())?;
        Ok(stream.flush()?)
    }

    fn ask(&mut self, mut message: Value) -> anyhow::Result<Value> {
        self.1 += 1;
        let rid = self.1.to_string();
        message["rid"] = json!(rid);
        self.tell(message)?;
        loop {
            let mut line = Vec::new();
            anyhow::ensure!(self.0.read_until(b'\n', &mut line)? > 0, "the old session host went away");
            // What a terminal prints meanwhile comes on the same line.
            if let Ok(answer) = serde_json::from_slice::<Value>(&line)
                && answer["rid"] == rid
            {
                return Ok(answer);
            }
        }
    }

    fn sessions(&mut self) -> anyhow::Result<Vec<Value>> {
        Ok(self.ask(json!({ "t": "list" }))?["sessions"].as_array().cloned().unwrap_or_default())
    }
}

/// Everything the host runs, with what each terminal showed.
pub fn held<S: Read + Write>(stream: S) -> anyhow::Result<Vec<Held>> {
    let mut line = Line::new(stream);
    let mut out = Vec::new();
    for s in line.sessions()? {
        let (Some(id), Some(pid)) = (s["id"].as_str(), s["pid"].as_i64()) else { continue };
        let replay = line.ask(json!({ "t": "attach", "id": id }))?["d"].as_str().unwrap_or("").to_owned();
        line.tell(json!({ "t": "detach", "id": id }))?;
        out.push(Held { id: id.into(), pid: pid as Pid, meta: serde_json::from_str(s["meta"].as_str().unwrap_or("{}")).unwrap_or_default(), replay });
    }
    Ok(out)
}

/// Ends these terminals of the host, gently first, and waits until they are gone: two of the same AI conversation would run on apart.
pub fn end<S: Read + Write>(stream: S, ids: &[String]) -> anyhow::Result<()> {
    let mut line = Line::new(stream);
    // (A host older than 0.24 knows only "kill".)
    let gently = line.ask(json!({ "t": "hello" }))?["end"] == 1;
    for how in [if gently { "end" } else { "kill" }, "kill"] {
        for id in ids {
            line.tell(json!({ "t": how, "id": id }))?;
        }
        let until = Instant::now() + Duration::from_secs(6);
        while Instant::now() < until {
            if !line.sessions()?.iter().any(|s| ids.iter().any(|id| s["id"] == **id)) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    anyhow::bail!("some of the old terminals don't end")
}

pub fn find(settings: impl Fn() -> anyhow::Result<Map<String, Value>>) -> anyhow::Result<Option<(Plan, Box<dyn FnOnce()>)>> {
    if paths::legacy_data().is_none() {
        return Ok(None);
    }
    // A pipe's read has no end of its own.
    let Some(all) = within(Duration::from_secs(20), || connect()?.map(held).transpose())?.filter(|all| !all.is_empty()) else {
        clear_away();
        return Ok(None);
    };
    let settings = settings().unwrap_or_else(|e| {
        tracing::warn!("cannot read the installed app's tabs: {e:#}");
        Map::new()
    });
    let (ids, shells): (Vec<String>, Vec<Pid>) = all.iter().map(|h| (h.id.clone(), h.pid)).unzip();
    let over = move || {
        let ended = within(Duration::from_secs(20), move || connect()?.map(|line| end(line, &ids)).transpose());
        if let Err(e) = ended {
            tracing::warn!("the installed app's session host doesn't end its terminals: {e:#}");
            proc::end_sessions(&shells);
        }
        clear_away();
    };
    Ok(Some((convert(all, &settings), Box::new(over))))
}

/// What `f` finds, unless it takes longer than that. (Its thread is left to it then.)
fn within<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> anyhow::Result<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(f()));
    rx.recv_timeout(limit).context("the old session host doesn't answer")?
}

/// The host's pipe: `\\.\pipe\atalay-terminal-host-v1-<user>`, the user's name with each UTF-16 unit but the ASCII word characters,
/// dots and dashes as "_" (the old app's JavaScript made it). None: no host runs.
fn connect() -> anyhow::Result<Option<std::fs::File>> {
    const NOT_FOUND: i32 = 2;
    const BUSY: i32 = 231;
    let user: String = user_name().encode_utf16().map(|u| char::from_u32(u.into()).filter(|c| c.is_ascii_alphanumeric() || "_.-".contains(*c)).unwrap_or('_')).collect();
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\atalay-terminal-host-v1-{user}")) {
            Ok(line) => return Ok(Some(line)),
            Err(e) if e.raw_os_error() == Some(NOT_FOUND) => return Ok(None),
            Err(e) if e.raw_os_error() == Some(BUSY) && Instant::now() < until => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e).context("cannot reach the old session host"),
        }
    }
}

fn user_name() -> String {
    #[cfg(windows)]
    {
        let mut name = [0u16; 257];
        let mut len = name.len() as u32;
        if unsafe { windows_sys::Win32::System::WindowsProgramming::GetUserNameW(name.as_mut_ptr(), &mut len) } != 0 {
            return String::from_utf16_lossy(&name[..(len as usize).saturating_sub(1)]);
        }
    }
    std::env::var("USERNAME").unwrap_or_default()
}

/// The host's folder goes once it has left (20 s after its last terminal): its program can't be deleted while it runs.
fn clear_away() {
    let folder = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("atalay-terminal-host")).filter(|d| d.is_dir());
    let Some(folder) = folder else { return };
    std::thread::spawn(move || {
        for _ in 0..12 {
            if std::fs::remove_dir_all(&folder).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}

/// The windows with several terminals as the layout says; a terminal it doesn't know gets a window of its own.
pub fn convert(all: Vec<Held>, settings: &Map<String, Value>) -> Plan {
    let mut left: HashSet<String> = all.iter().map(|h| h.id.clone()).collect();
    let mut windows: Vec<Win> = Vec::new();
    for w in settings.get("terminalLayout").and_then(Value::as_array).into_iter().flatten() {
        let tabs: Vec<Node> = w["tabs"].as_array().into_iter().flatten().filter_map(|t| node(t, &mut left)).collect();
        if !tabs.is_empty() {
            let active = (w["active"].as_u64().unwrap_or(0) as usize).min(tabs.len() - 1);
            windows.push(Win { tabs, active });
        }
    }
    windows.extend(all.iter().filter(|h| left.contains(&h.id)).map(|h| Win::of(renamed(&h.id))));
    let names = given(settings, |id| all.iter().any(|h| h.id == id).then(|| renamed(id)));
    let texts = all.iter().map(|h| (renamed(&h.id), format!("0\n{}", shown(&h.replay)).into_bytes())).collect();
    Plan { reason: "update".into(), sessions: all.iter().map(entry).collect(), windows, names, texts }
}

fn renamed(id: &str) -> String {
    format!("{OWN_PREFIX}{id}")
}

fn entry(h: &Held) -> Entry {
    let said = |key: &str| h.meta[key].as_str().filter(|v| !v.is_empty()).map(str::to_owned);
    let ai = ai_under(h.pid);
    // The folder the AI is in; the shell's own is where it was started, all that Windows' old app knows of it.
    let cwd = ai.as_ref().and_then(|a| a.cwd.clone()).or_else(|| said("cwd")).unwrap_or_else(|| paths::home().to_string_lossy().into_owned());
    let title = said("title").unwrap_or_else(|| cwd.rsplit(['\\', '/']).next().unwrap_or("").to_owned());
    Entry { name: renamed(&h.id), cwd, title, ai: ai.map(|a| Ai { tool: a.tool.into(), id: a.id }), account: said("account") }
}

/// What a terminal that printed this shows, as text.
fn shown(printed: &str) -> String {
    let mut vt = Vt::new(120, 40);
    vt.write(printed.as_bytes());
    vt.text()
}

/// A tab's tree in the old settings (`{ dir: "row"|"col", kids, sizes }`, or a terminal's id), kept to the terminals that run.
fn node(v: &Value, left: &mut HashSet<String>) -> Option<Node> {
    if let Some(id) = v.as_str() {
        return left.remove(id).then(|| Node::Leaf(renamed(id)));
    }
    let column = v["dir"] == "col";
    let share = |i: usize| v["sizes"][i].as_f64().filter(|s| s.is_finite()).unwrap_or(0.5).max(0.01);
    let mut parts: Vec<(Node, f64)> = v["kids"].as_array()?.iter().enumerate().filter_map(|(i, k)| Some((node(k, left)?, share(i)))).collect();
    let total: f64 = parts.iter().map(|p| p.1).sum();
    parts.iter_mut().for_each(|p| p.1 /= total);
    match parts.len() {
        0 => None,
        1 => parts.pop().map(|p| p.0),
        _ => Some(Node::Split { column, parts }),
    }
}
