//! Whether the user is working right now, sent with every heartbeat for XP (docs/xp-plan.md): someone at the keyboard (input
//! on this computer in the last five minutes) and a sign of work in the last five minutes: a Claude session busy, a job in
//! one of the app's terminals using the CPU, or typing in a chat or terminal window. Any tool counts (Claude, Codex, Gemini,
//! a build) as long as it runs where the app sees it; a video or a mouse jiggler alone doesn't. Ports Activity.swift.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The AI tools the API counts hours with for their badges (its badges.ts).
pub const TOOLS: [&str; 5] = ["claude", "codex", "gemini", "antigravity", "cursor"];

struct Book {
    last_work: Option<Instant>,
    tools_at: HashMap<&'static str, Instant>,
}

fn book() -> &'static Mutex<Book> {
    static BOOK: OnceLock<Mutex<Book>> = OnceLock::new();
    BOOK.get_or_init(|| Mutex::new(Book { last_work: None, tools_at: HashMap::new() }))
}

/// Something that counts as work just happened.
pub fn work() {
    book().lock().last_work = Some(Instant::now());
}

/// At the keyboard in the last five minutes, and a sign of work in the last five.
pub fn active(idle_seconds: f64) -> bool {
    idle_seconds < 300.0 && book().lock().last_work.is_some_and(|t| t.elapsed() < Duration::from_secs(300))
}

/// A session of `tool` (a brief's name: "Codex", "Gemini", "Antigravity"...; Claude's sessions are Claude) is busy. The
/// caller says whether the process is the tool's own program (Vendor.genuine): a program renamed after it earns its badge
/// nothing.
pub fn tool_at_work(tool: &str, genuine: bool) {
    if !genuine {
        return;
    }
    let lower = tool.to_lowercase();
    let Some(key) = TOOLS.iter().find(|k| **k == lower) else { return };
    book().lock().tools_at.insert(key, Instant::now());
}

/// The tools at work since the last heartbeat (a minute and a half, for slack), sorted.
pub fn tools() -> Vec<String> {
    let mut v: Vec<String> =
        book().lock().tools_at.iter().filter(|(_, at)| at.elapsed() < Duration::from_secs(90)).map(|(k, _)| (*k).to_owned()).collect();
    v.sort();
    v
}
