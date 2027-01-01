//! The end of what a session printed, kept so a window that attaches later starts from what was on screen, with the
//! terminal modes the program set (cursor keys, bracketed paste, the mouse, the alternate screen): their sequences may
//! have been cut off long ago.

/// A megabyte: every attach copies it. Past it, the oldest quarter goes.
const MAX: usize = 1 << 20;
const KEPT: usize = 768 << 10;
/// The modes put back, in this order: the alternate screen first, the rest belong to it.
const RESTORED: [u32; 12] = [1049, 1, 25, 1000, 1002, 1003, 1004, 1005, 1006, 1015, 2004, 9001];

/// The terminal modes a program set, as far as its output was looked at.
#[derive(Default)]
pub struct Modes([Option<bool>; RESTORED.len()]);

impl Modes {
    /// `ESC [ ? n ; n h` and `… l`, and `ESC c`, which puts everything back.
    pub fn scan(&mut self, seen: &[u8]) {
        let mut i = 0;
        while let Some(at) = seen[i..].iter().position(|b| *b == 0x1b) {
            i += at + 1;
            if seen.get(i) == Some(&b'c') {
                *self = Modes::default();
            }
            let Some(rest) = seen[i..].strip_prefix(b"[?") else { continue };
            let end = rest.iter().position(|b| !b.is_ascii_digit() && *b != b';').unwrap_or(rest.len());
            let on = match rest.get(end) {
                Some(b'h') => true,
                Some(b'l') => false,
                _ => continue,
            };
            for n in rest[..end].split(|b| *b == b';') {
                let mode = std::str::from_utf8(n).ok().and_then(|n| n.parse::<u32>().ok());
                if let Some(at) = RESTORED.iter().position(|m| Some(*m) == mode) {
                    self.0[at] = Some(on);
                }
            }
        }
    }

    /// The sequences that set them again.
    pub fn sequences(&self) -> Vec<u8> {
        RESTORED.iter().zip(self.0).filter_map(|(mode, on)| Some(format!("\x1b[?{mode}{}", if on? { 'h' } else { 'l' }))).collect::<String>().into_bytes()
    }
}

/// Where output that has to lose its first `cut` bytes can start: at a line's or an escape sequence's start near there, so it
/// never begins inside a sequence, nor inside a character.
pub fn clean_cut(bytes: &[u8], cut: usize) -> usize {
    let near = &bytes[cut..(cut + 4096).min(bytes.len())];
    if let Some(i) = near.iter().position(|b| *b == b'\n') {
        return cut + i + 1;
    }
    cut + near.iter().position(|b| *b == 0x1b).unwrap_or_else(|| near.iter().take_while(|b| (**b & 0xC0) == 0x80).count())
}

#[derive(Default)]
pub struct Ring {
    tail: Vec<u8>,
    /// The modes as they were where `tail` starts: what is in it sets the rest by itself.
    before: Modes,
}

impl Ring {
    pub fn push(&mut self, bytes: &[u8]) {
        self.tail.extend_from_slice(bytes);
        if self.tail.len() > MAX {
            let cut = clean_cut(&self.tail, self.tail.len() - KEPT);
            self.before.scan(&self.tail[..cut]);
            self.tail.drain(..cut);
        }
    }

    /// What a window attaching now needs to show the session as it is. It ends exactly where the output stands, which can be
    /// in the middle of a character or a sequence: the rest of it is the next data. `answered`: something was typed into the
    /// session, so what the programs asked the terminal has been answered.
    pub fn replay(&self, answered: bool) -> Vec<u8> {
        let mut out = self.before.sequences();
        if answered { quiet(&self.tail, &mut out) } else { out.extend_from_slice(&self.tail) }
        out
    }

    pub fn len(&self) -> usize {
        self.tail.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tail.is_empty()
    }
}

/// `from` without what must not happen a second time: a question to the terminal (its answer would be typed into the program
/// that runs now), the bell, a notification, a copy to the clipboard.
fn quiet(from: &[u8], out: &mut Vec<u8>) {
    let mut i = 0;
    while let Some(at) = from[i..].iter().position(|b| matches!(b, 0x1b | 0x07 | 0x05)) {
        out.extend_from_slice(&from[i..i + at]);
        i += at;
        if from[i] != 0x1b {
            i += 1;
            continue;
        }
        let Some(end) = sequence(&from[i..]) else { break };
        if !once(&from[i..i + end]) {
            out.extend_from_slice(&from[i..i + end]);
        }
        i += end;
    }
    out.extend_from_slice(&from[i..]);
}

/// How long the escape sequence at the start of `s` is; None when its end has not come yet.
fn sequence(s: &[u8]) -> Option<usize> {
    match *s.get(1)? {
        b'[' => {
            let end = 2 + s[2..].iter().position(|b| !(0x20..0x40).contains(b))?;
            // Cut off by something else (another escape): that one starts there.
            Some(if (0x40..0x7f).contains(&s[end]) { end + 1 } else { end })
        }
        b']' | b'P' | b'_' | b'^' | b'X' => {
            let end = 2 + s[2..].iter().position(|b| matches!(b, 0x07 | 0x1b))?;
            match s[end] {
                0x07 => Some(end + 1),
                _ => Some(if *s.get(end + 1)? == b'\\' { end + 2 } else { end }),
            }
        }
        0x1b => Some(1),
        _ => Some(2),
    }
}

fn once(s: &[u8]) -> bool {
    let [_, kind, body @ ..] = s else { return false };
    let number = |b: &[u8]| std::str::from_utf8(&b[..b.iter().take_while(|c| c.is_ascii_digit()).count()]).ok().and_then(|n| n.parse::<u32>().ok());
    match kind {
        b'Z' => true,
        b'[' => {
            let Some((last, args)) = body.split_last() else { return false };
            let (private, middle) = (args.first().copied().unwrap_or(0), args.last().copied().unwrap_or(0));
            match last {
                // Where the cursor is, what the terminal is, its name, its modes, its keyboard, its size.
                b'c' => true,
                b'n' => private != b'>',
                b'q' => private == b'>',
                b'p' => middle == b'$',
                b'u' | b'm' | b'S' => private == b'?',
                b'y' => middle == b'*',
                b't' => matches!(number(args), Some(11 | 13..=16 | 18..=21)),
                _ => false,
            }
        }
        // A colour asked for, the clipboard, a notification (9;4 is a progress bar, 9;9 the folder).
        b']' => match number(body) {
            Some(4 | 5 | 10..=19 | 21) => body.contains(&b'?'),
            Some(9) => !body.starts_with(b"9;4") && !body.starts_with(b"9;9"),
            Some(52 | 99 | 777) => true,
            _ => false,
        },
        b'P' => body.starts_with(b"$q") || body.starts_with(b"+q"),
        _ => false,
    }
}
