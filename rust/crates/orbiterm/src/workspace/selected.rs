//! What an AI selected in its own view, for the speed reader: the terminal can't see that, the AI has to say it.

use super::Workspace;
use crate::native::clipboard::{self, Loan};
use async_channel::{Receiver, TryRecvError};
use orbiterm_term::terminal::TerminalView;
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use gpui::*;

const LOOK: Duration = Duration::from_millis(30);
/// How long Claude has to answer, and an AI to copy by itself.
const ANSWER: Duration = Duration::from_millis(600);
const COPIES: Duration = Duration::from_secs(1);
/// How long after the question Claude's own copy may still land on the clipboard: Windows starts PowerShell for it.
const LANDS: Duration = Duration::from_millis(if cfg!(windows) { 4000 } else { 1500 });

thread_local! {
    /// The clipboard while Claude uses it, one for all windows: what the user had on it is kept once.
    static LOAN: RefCell<Option<Loan>> = const { RefCell::new(None) };
    /// Somebody waits for Claude's answer: one question at a time.
    static WAITS: Cell<bool> = const { Cell::new(false) };
}

fn loan<R>(f: impl FnOnce(&mut Loan) -> R) -> Option<R> {
    LOAN.with_borrow_mut(|l| l.as_mut().map(f))
}

/// What is selected in the AI's view; none when it doesn't say, no answer at all when the question was given up. Claude is asked with
/// its copy key, and the clipboard is as it was after. No other AI gets that key (Codex quits on it): what it copied by itself counts.
pub(super) fn in_ai(view: &Entity<TerminalView>, cx: &mut App) -> Receiver<Option<String>> {
    let (tell, told) = async_channel::bounded(1);
    if !view.read(cx).claude_front() {
        let _ = tell.try_send(view.read(cx).copied_by_ai());
        return told;
    }
    if WAITS.replace(true) {
        return told;
    }
    let view = view.downgrade();
    // Goes on when the window or the terminal closes: the clipboard is put back all the same.
    cx.spawn(async move |cx| {
        let mut asked = None;
        // Another program may hold the clipboard for a moment. What can't be kept is not put at risk: Claude isn't asked then.
        for _ in 0..10 {
            asked = view.update(cx, ask).ok().flatten();
            if asked.is_some() || tell.is_closed() {
                break;
            }
            cx.background_executor().timer(LOOK).await;
        }
        let Some((number, answers)) = asked else {
            WAITS.set(false);
            let _ = tell.try_send(None);
            return;
        };
        let (since, mut tell, mut heard) = (Instant::now(), Some(tell), None::<String>);
        loop {
            cx.background_executor().timer(LOOK).await;
            // Claude answers with OSC 52, and copies with the system's own program too: either may be first, or the only one.
            let mut given_up = false;
            match answers.try_recv() {
                Ok(text) => {
                    loan(|l| l.told(number, &text));
                    heard = Some(text);
                }
                // The user went on in that terminal, or it closed.
                Err(TryRecvError::Closed) => given_up = heard.is_none(),
                Err(TryRecvError::Empty) => {}
            }
            let active = cx.update(|cx| cx.active_window().is_some());
            let (landed, failing) = loan(|l| {
                l.look(active);
                (l.landed(number), l.failing())
            })
            .unwrap_or_default();
            let text = heard.as_ref().or(landed.as_ref());
            let late = since.elapsed() >= ANSWER;
            if let Some(waiting) = tell.take_if(|t| given_up || text.is_some() || late || t.is_closed()) {
                WAITS.set(false);
                loan(|l| l.wait_no_more(number));
                if text.is_some() || !given_up {
                    let _ = waiting.try_send(text.cloned());
                }
                if text.is_none() && late {
                    // Claude lets go of its selection as it copies: with none left it isn't asked, and waited for, again.
                    let _ = view.update(cx, |v, _| v.drop_picked());
                }
            }
            let over = since.elapsed() >= LANDS || heard.is_some() && landed.is_some();
            if over && (!failing || since.elapsed() >= LANDS * 2) {
                break;
            }
        }
        LOAN.with_borrow_mut(|l| l.take_if(|l| l.end(number)));
    })
    .detach();
    told
}

/// Asks Claude, once what is on the clipboard is kept: the copy's number, and where the answer comes.
fn ask(view: &mut TerminalView, cx: &mut Context<TerminalView>) -> Option<(usize, Receiver<String>)> {
    let active = cx.active_window().is_some();
    let number = LOAN.with_borrow_mut(|l| {
        if l.is_none() {
            *l = Loan::new();
        }
        l.as_mut().and_then(|l| l.ready(active).then(|| l.ask(view.screen_text())))
    })?;
    Some((number, view.ask_selection()))
}

/// The user copied this in a terminal: it stays on the clipboard.
pub(super) fn users_copy(text: &str) {
    loan(|l| l.users(text));
}

impl Workspace {
    /// A selection ended in an AI's view: what it puts on the clipboard by itself now is that selection (Codex does it).
    pub(super) fn watch_picked(&mut self, view: &Entity<TerminalView>, at: f64, cx: &mut Context<Self>) {
        // Claude is asked when the reader opens.
        if view.read(cx).claude_front() {
            return;
        }
        let (mut seen, view) = (self.clipboard_at, view.downgrade());
        cx.spawn(async move |_, cx| {
            let began = Instant::now();
            while began.elapsed() < COPIES {
                cx.background_executor().timer(LOOK).await;
                let now = clipboard::changes();
                if now != seen
                    && let Some(text) = clipboard::text()
                {
                    seen = now;
                    // Text the screen doesn't show was copied somewhere else.
                    let its = view.read_with(cx, |v, _| clipboard::shows(&v.screen_text(), &text)).unwrap_or(false);
                    if its {
                        let _ = view.update(cx, |v, _| v.picked_text(at, text));
                        return;
                    }
                }
            }
        })
        .detach();
    }
}
