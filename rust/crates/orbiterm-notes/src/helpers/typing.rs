//! Typing into a chat for Orbiterm itself (a note to the giver, a follow-up to a helper), more carefully than `send_prompt` does:
//! the box must be proved empty by the cursor, the same text must show twice in a row (nothing typed by the user meanwhile) right
//! before Enter, and when anything else shows up the user's text is never cleared: ours is taken back with backspaces only when the
//! box is exactly ours, else it is left as it is and Enter isn't pressed. Not on the window's thread.

use super::input_box::{self, InputBox, squeezed};
use crate::mcp::send::{Look, check, clean};
use crate::mcp::{Host, SHARED, Target};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

/// One line up to this many characters is typed; what is longer or has more lines goes in as one paste, for which the AI may show
/// a stand-in ("[Pasted text #1 +12 lines]").
const MAX_TYPED: usize = 800;
const MAX_PASTED: usize = 20_000;
/// A draft the user left alone for this many seconds holds a helper's news and messages no longer.
pub const DRAFT_HOLD: f64 = 60.0;

/// What the box holds of ours.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    No,
    Whole,
    /// The AI's stand-in for our paste.
    StandIn,
    /// The end of ours: a longer text scrolled in a small box.
    End,
}

pub struct Typist {
    host: Arc<dyn Host>,
    /// The drafts seen, by session: the text and since when (ms) it stood so.
    drafts: Mutex<HashMap<String, (String, f64)>>,
}

fn rest(seconds: f64) {
    std::thread::sleep(Duration::from_secs_f64(seconds));
}

fn width(s: &str) -> usize {
    s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum()
}

/// Plain text with its line breaks: `clean` for each line. Esc goes, so nothing in it can end the paste early.
fn clean_lines(text: &str) -> String {
    let line = |l: &str| {
        let indent: usize = l.chars().take_while(|c| matches!(c, ' ' | '\t')).map(|c| if c == '\t' { 4 } else { 1 }).sum();
        let c = clean(l);
        if c.is_empty() { c } else { " ".repeat(indent) + &c }
    };
    text.replace("\r\n", "\n").split(['\n', '\r', '\u{2028}', '\u{2029}']).map(line).collect::<Vec<_>>().join("\n").trim().to_owned()
}

/// What the AIs show in place of a paste, and nothing beside it: Claude's and Cursor's "[Pasted text #1 +12 lines]", Codex's
/// "[Pasted Content 1200 chars]" (without the spaces here). The size it names must be ours.
fn stands_for_paste(shown: &str, text: &str) -> bool {
    static STAND_IN: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
        fancy_regex::Regex::new(r"(?i)^\[Pasted(?:text|content)?:?(?:#\d+)?(?:[+:]?([\d.,]+)(lines?|chars?|characters?))?\]$").expect("stand-in pattern")
    });
    let Ok(Some(m)) = STAND_IN.captures(shown) else { return false };
    let (Some(n), Some(unit)) = (m.get(1), m.get(2)) else { return true };
    let Ok(size) = n.as_str().chars().filter(char::is_ascii_digit).collect::<String>().parse::<usize>() else { return false };
    let real = if unit.as_str().to_lowercase().starts_with("line") { text.split('\n').count() } else { text.chars().count() };
    size.abs_diff(real) <= (real / 50).max(1)
}

/// One text on its way into one session.
struct Typing<'a> {
    host: &'a dyn Host,
    to: &'a Target,
    text: String,
    paste: bool,
    /// What the user had left in the box, and the box with ours after it, both `squeezed`.
    draft: String,
    ours: String,
    /// What goes in when it is typed.
    typed: String,
    began: f64,
}

impl Typist {
    pub fn new(host: Arc<dyn Host>) -> Self {
        Self { host, drafts: Mutex::default() }
    }

    fn input_box(&self, t: &Target) -> Option<InputBox> {
        input_box::read(&self.host.screen(&t.screen)?, t.agent.own_caret)
    }

    /// How many characters' width the session's input box can show whole: a full-screen Claude gives it about half of the pane, and
    /// what doesn't show can't be compared, so it would stay there unsent.
    pub fn room(&self, t: &Target) -> usize {
        self.input_box(t).map_or(MAX_TYPED, |b| MAX_TYPED.min((b.rows / 2).saturating_sub(2).max(1) * b.cols.saturating_sub(6).max(1)))
    }

    /// Types `raw` in and presses Enter; also into an AI at work, whose box takes the text for its running turn or right after it,
    /// never into one that waits for an approval. A draft in the box waits only `DRAFT_HOLD` seconds from the user's last key; then
    /// one line of ours goes in at its end and both are sent. Err: why nothing was sent.
    pub fn send(&self, t: &Target, raw: &str) -> Result<(), String> {
        let lines = clean_lines(raw);
        let paste = lines.contains('\n') || lines.encode_utf16().count() > MAX_TYPED;
        let text = if paste { lines } else { clean(raw) };
        if text.is_empty() {
            return Err("The prompt is empty.".into());
        }
        if text.encode_utf16().count() > MAX_PASTED {
            return Err(format!("The text is longer than {MAX_PASTED} characters. Put it in a file and send its path."));
        }
        if text.starts_with(['/', '!']) {
            return Err("A prompt can't start with / or !.".into());
        }
        let own_caret = t.agent.own_caret;
        if own_caret {
            self.host.report_focus(&t.screen, true);
            rest(0.3);
        }
        let sent = self.typed(t, text, paste);
        if own_caret {
            self.host.report_focus(&t.screen, false);
        }
        sent
    }

    fn typed(&self, t: &Target, text: String, paste: bool) -> Result<(), String> {
        let host = &*self.host;
        let began = orbiterm_base::now_ms();
        let (front, draft) = self.ready(t, &text, paste)?;
        let typed = if draft.is_empty() { text.clone() } else { format!(" {text}") };
        if !paste && width(&typed) + width(&draft) > self.room(t) {
            return Err("The session's pane is too small to show the whole text. Send a shorter one, or put it in a file and send its path.".into());
        }
        if paste && !host.screen(&t.screen).is_some_and(|s| s.takes_paste) {
            return Err(format!("The AI doesn't take pasted text. Send one line of at most {MAX_TYPED} characters, or put it in a file and send its path."));
        }
        let ours = draft.clone() + &squeezed(&text);
        Typing { host, to: t, text, paste, draft, ours, typed, began }.run(front)
    }

    /// The process in front, and the draft ours goes after (empty for an empty box); Err when nothing may be typed now.
    fn ready(&self, t: &Target, text: &str, paste: bool) -> Result<(i32, String), String> {
        let look = Look { bypass_ok: true, shown_ok: true, while_working: true, ..Look::default() };
        // The text alone can't tell a draft that starts like a placeholder, or whose first line is empty, from an empty box: the
        // cursor does (typed text moves it off the prompt mark). Not proved: not typed.
        let empty = || match check(&*self.host, t, look) {
            (None, front) if self.input_box(t).is_some_and(|b| b.empty) => Ok(front),
            (None, _) => Err("The input box can't be proved empty. Nothing was typed.".to_owned()),
            (Some(why), _) => Err(why),
        };
        let mut before = empty();
        // An AI at work redraws all the time, and a look can fall in the middle of it: a few looks before giving up.
        for _ in 0..5 {
            if before.is_ok() {
                break;
            }
            rest(0.15);
            before = empty();
        }
        match before {
            Ok(front) => Ok((front, String::new())),
            Err(why) => {
                let left = if paste { None } else { self.left_draft(t) };
                let after = left.and_then(|draft| match check(&*self.host, t, Look { text: Some(text), ..look }) {
                    (None, front) => Some((front, draft)),
                    _ => None,
                });
                after.ok_or(why)
            }
        }
    }

    /// The draft the user left in the box (`squeezed`): not touched for `DRAFT_HOLD` seconds, the caret at its end. Since their last
    /// key, or, when this app never saw one (typed before it started), since the box was first found like that.
    fn left_draft(&self, t: &Target) -> Option<String> {
        let b = self.input_box(t).filter(|b| !b.empty && b.after.is_empty() && !b.before.is_empty() && !b.before.starts_with(['/', '!', '[']))?;
        let now = orbiterm_base::now_ms();
        let mut drafts = self.drafts.lock();
        let since = match drafts.get(&t.screen) {
            Some((text, since)) if *text == b.before => *since,
            _ => {
                drafts.retain(|name, _| self.host.shell_pid(name).is_some());
                drafts.insert(t.screen.clone(), (b.before.clone(), now));
                now
            }
        };
        (now - since.max(self.host.typed_at(&t.screen)) >= DRAFT_HOLD * 1000.0).then_some(b.before)
    }
}

impl Typing<'_> {
    fn focus(&self) {
        if self.to.agent.own_caret {
            self.host.report_focus(&self.to.screen, true);
        }
    }

    fn write(&self, text: &str) -> bool {
        self.host.write_session(&self.to.screen, text)
    }

    /// The box as it shows now: from the prompt mark to the caret exactly our text, and nothing after the caret up to the box's end.
    fn shown(&self) -> Shown {
        let screen = self.host.screen(&self.to.screen);
        let Some(b) = screen.and_then(|s| input_box::read(&s, self.to.agent.own_caret)).filter(|b| b.after.is_empty()) else { return Shown::No };
        if b.before == self.ours {
            return Shown::Whole;
        }
        if !self.paste {
            return Shown::No;
        }
        if stands_for_paste(&b.before, &self.text) {
            return Shown::StandIn;
        }
        // Its end shows, and nobody typed since the box was proved empty.
        let end = b.before.chars().count() >= 24 && self.ours.ends_with(&b.before) && self.host.typed_at(&self.to.screen) < self.began;
        if end { Shown::End } else { Shown::No }
    }

    /// Only under the same proof: our own characters come back out (a stand-in goes with one backspace), the user's text never.
    fn take_back(&self, why: &str) -> Result<(), String> {
        // The user may have left the pane meanwhile, and its caret with that.
        if self.to.agent.own_caret {
            self.focus();
            rest(0.2);
        }
        match self.shown() {
            Shown::Whole | Shown::End => _ = self.write(&"\u{7f}".repeat(self.typed.chars().count())),
            Shown::StandIn => _ = self.write("\u{7f}"),
            Shown::No => {}
        }
        Err(why.to_owned())
    }

    /// Our text, once it shows the same twice in a row.
    fn steady(&self) -> Shown {
        for _ in 0..if self.paste { 16 } else { 8 } {
            self.focus();
            rest(0.2);
            let now = self.shown();
            if now == Shown::No {
                continue;
            }
            // A paste takes the AI a moment to take in, and an Enter in that moment would be a line break of it.
            rest(if self.paste { 0.4 } else { 0.15 });
            return if self.shown() == now { now } else { Shown::No };
        }
        Shown::No
    }

    fn run(&self, front: i32) -> Result<(), String> {
        let text = if self.paste { format!("\u{1b}[200~{}\u{1b}[201~", self.text) } else { self.typed.clone() };
        if !self.write(&text) {
            return self.take_back("Couldn't type the whole prompt into the session. Nothing was sent.");
        }
        let steady = self.steady();
        let look = Look { text: Some(&self.text), bypass_ok: true, shown_ok: self.paste || !self.draft.is_empty(), while_working: true, sent: false };
        let last = check(self.host, self.to, look);
        if steady == Shown::No || last != (None, front) || self.shown() != steady {
            return self.take_back("The input box changed while typing. Nothing was sent.");
        }
        if !self.write("\r") {
            return Err("Typed the prompt but couldn't press Enter.".into());
        }
        SHARED.mark_sent(&self.to.brief.id);
        if self.paste { self.see_it_go(steady, look) } else { Ok(()) }
    }

    /// The Enter after a paste can still have come too early: when the box goes on holding exactly our text, once more.
    fn see_it_go(&self, steady: Shown, look: Look) -> Result<(), String> {
        for _ in 0..2 {
            rest(0.6);
            self.focus();
            if self.shown() != steady {
                return Ok(());
            }
            rest(0.3);
            if self.shown() != steady || check(self.host, self.to, Look { sent: true, ..look }).0.is_some() {
                return Ok(());
            }
            self.write("\r");
        }
        rest(0.5);
        if self.shown() == steady { Err("Typed the prompt but the AI didn't take the Enter. It is still in the input box.".into()) } else { Ok(()) }
    }
}
