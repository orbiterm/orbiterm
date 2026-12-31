//! The clipboard beside GPUI's: whether it changed, its text, and all that is on it kept aside while a program uses it, in every format.
//! What a password manager put there (`org.nspasteboard.ConcealedType`, on Windows the marks for clipboard histories) is neither read nor
//! kept.

use super::system::clipboard as system;

/// Grows with every change of the clipboard.
pub use system::changes;

/// What one look at the clipboard finds.
pub enum Found {
    Items(system::Items),
    Secret,
    /// Another program has it, changed it meanwhile, or gives none of it away.
    Busy,
}

/// Its text, but no secret.
pub fn text() -> Option<String> {
    match system::take(true).1 {
        Found::Items(items) => system::text(&items),
        _ => None,
    }
}

/// Whether a screen shows the beginning or the end of a text, however it is wrapped there.
pub fn shows(screen: &str, text: &str) -> bool {
    let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<Vec<char>>();
    let (screen, text) = (bare(screen), bare(text));
    let n = text.len().min(12);
    n > 0 && screen.windows(n).any(|part| part == &text[..n] || part == &text[text.len() - n..])
}

/// The same words, however their lines end.
fn same(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

/// What was on the clipboard at some moment. `items` None: a secret, which is never put back.
struct Kept {
    changes: isize,
    items: Option<system::Items>,
}

impl Kept {
    fn take() -> Option<Kept> {
        match system::take(false) {
            (changes, Found::Items(items)) => Some(Kept { changes, items: Some(items) }),
            (changes, Found::Secret) => Some(Kept { changes, items: None }),
            (_, Found::Busy) => None,
        }
    }
}

/// A copy a program was asked for.
struct Asked {
    number: usize,
    /// What it copies, once it said so.
    text: Option<String>,
    /// Till then: what its screen shows, and whether somebody waits for it.
    screen: String,
    waits: bool,
    /// It came onto the clipboard.
    landed: Option<String>,
}

/// The clipboard while programs are asked to copy something for the app: it is as the user left it after each.
pub struct Loan {
    kept: Kept,
    asked: Vec<Asked>,
    next: usize,
    /// What came onto it since, while nobody knows whose it is.
    came: Option<Kept>,
    /// Putting it back failed, with this change on it.
    failed: Option<isize>,
}

impl Loan {
    /// None: what is on it can't be kept now.
    pub fn new() -> Option<Loan> {
        Some(Loan { kept: Kept::take()?, asked: Vec::new(), next: 0, came: None, failed: None })
    }

    /// Whether what the user has on it is kept, so that another copy may be asked for.
    pub fn ready(&mut self, active: bool) -> bool {
        self.look(active);
        self.failed.is_none() && (changes() == self.kept.changes || self.came.is_some())
    }

    /// A program with this on its screen is asked now: the copy's number.
    pub fn ask(&mut self, screen: String) -> usize {
        self.next += 1;
        self.asked.push(Asked { number: self.next, text: None, screen, waits: true, landed: None });
        self.next
    }

    fn of(&mut self, number: usize) -> Option<&mut Asked> {
        self.asked.iter_mut().find(|a| a.number == number)
    }

    /// The program said what it copies.
    pub fn told(&mut self, number: usize, text: &str) {
        if let Some(a) = self.of(number) {
            a.text = Some(text.to_owned());
        }
    }

    pub fn wait_no_more(&mut self, number: usize) {
        if let Some(a) = self.of(number) {
            a.waits = false;
        }
    }

    pub fn landed(&mut self, number: usize) -> Option<String> {
        self.of(number)?.landed.clone()
    }

    pub fn failing(&self) -> bool {
        self.failed.is_some()
    }

    /// Nobody looks for that copy any more. Whether it was the last.
    pub fn end(&mut self, number: usize) -> bool {
        self.asked.retain(|a| a.number != number);
        self.asked.is_empty()
    }

    /// The user copied this in the app: it stays, also when a program was asked for the same.
    pub fn users(&mut self, text: &str) {
        self.asked.retain(|a| a.landed.is_some() || !a.text.as_ref().map_or_else(|| shows(&a.screen, text), |t| same(t, text)));
    }

    /// Looks what came onto the clipboard: a copy a program was asked for goes off it again, anything else is the user's from now on.
    /// `active`: the app is in front. In another one the user may copy what the screen here shows too.
    pub fn look(&mut self, active: bool) {
        let now = changes();
        if self.failed.is_some_and(|at| at == now) {
            return self.put_back();
        }
        self.failed = None;
        if now == self.kept.changes {
            self.came = None;
            return;
        }
        if self.came.as_ref().is_none_or(|c| c.changes != now) {
            // Empty: whoever writes there isn't through yet.
            self.came = Kept::take().filter(|k| k.items.as_ref().is_none_or(|i| !i.is_empty()));
        }
        let Some(came) = &self.came else { return };
        let text = came.items.as_ref().and_then(system::text);
        let mut open: Vec<&mut Asked> = self.asked.iter_mut().filter(|a| a.landed.is_none()).collect();
        let its = text.as_ref().and_then(|text| {
            let known = open.iter().position(|a| a.text.as_ref().is_some_and(|t| same(t, text)));
            known.or_else(|| open.iter().position(|a| a.text.is_none() && (a.waits || active) && shows(&a.screen, text)))
        });
        if let Some(i) = its {
            open[i].landed = text;
            self.came = None;
            self.put_back();
        } else if open.iter().all(|a| a.text.is_some())
            && let Some(came) = self.came.take()
        {
            self.kept = came;
        }
    }

    fn put_back(&mut self) {
        let done = self.kept.items.as_ref().is_none_or(system::put);
        if done {
            self.kept.changes = changes();
        }
        self.failed = (!done).then(changes);
    }
}
