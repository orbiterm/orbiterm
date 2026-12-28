//! Speed reading (RSVP): the AI's last reply one word, or a few, at a time over one terminal. The rules are SwiftRead's legacy
//! reader's: the focus letter sits on the middle, the pace is words per minute and saved at once, the keys are the reader's
//! while it is open.

use crate::head;
use crate::hub::Hub;
use crate::ui::{self, c, icon, icons, online};
use fancy_regex::Regex;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t, tp};
use serde_json::{Value, json};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

const WPM: &str = "readerWpm";
const FONT: &str = "readerFontSize";
const CHUNK: &str = "readerChunk";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Style {
    Normal,
    Bold,
    Code,
    /// A block of code or a table: only named.
    Card,
}

#[derive(Clone, PartialEq, Debug)]
struct Word {
    text: SharedString,
    style: Style,
    /// The next word starts a new paragraph.
    ends: bool,
    /// A list's number: it never pauses.
    marker: bool,
}

/// What is shown at once: words `start..end`.
struct Unit {
    start: usize,
    end: usize,
    text: String,
    style: Style,
}

static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#{1,6}\s+").unwrap());
static BULLET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[-*+]\s+").unwrap());
static QUOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^>\s?").unwrap());
static NUMBERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+[.)]\s+").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").unwrap());
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+|www\.\S+|\[\d+\]").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+([.,]\d+)*$").unwrap());

/// What a pattern matches at the start of a line, and the rest of it.
fn cut<'a>(re: &Regex, s: &'a str) -> Option<(&'a str, &'a str)> {
    re.find(s).ok().flatten().map(|m| s.split_at(m.end()))
}

/// A reply's markdown as the words to show.
fn words(markdown: &str) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let end = |out: &mut Vec<Word>| {
        if let Some(w) = out.last_mut() {
            w.ends = true;
        }
    };
    let card = |out: &mut Vec<Word>, text: String| out.push(Word { text: text.into(), style: Style::Card, ends: true, marker: false });
    let mut lines = markdown.lines().map(str::trim).peekable();
    while let Some(line) = lines.next() {
        if line.starts_with("```") || line.starts_with("~~~") {
            let fence = &line[..3];
            let n = lines.by_ref().take_while(|l| !l.starts_with(fence)).count();
            end(&mut out);
            card(&mut out, tp("chat.reader.code", &[("count", &n.to_string())]));
            continue;
        }
        if line.is_empty() || line.len() >= 3 && line.chars().all(|c| "-*_= ".contains(c)) {
            end(&mut out);
            continue;
        }
        if line.starts_with('|') {
            let full = |l: &str| usize::from(!l.trim_matches(|c| "|: -\t".contains(c)).is_empty());
            let mut rows = full(line);
            while let Some(l) = lines.next_if(|l| l.starts_with('|')) {
                rows += full(l);
            }
            end(&mut out);
            card(&mut out, tp("chat.reader.table", &[("count", &rows.to_string())]));
            continue;
        }
        let (mut body, mut bold) = (line, false);
        if let Some((_, rest)) = cut(&HEADING, line) {
            end(&mut out);
            (body, bold) = (rest, true);
        } else if let Some((_, rest)) = cut(&BULLET, line) {
            end(&mut out);
            body = rest;
        } else if let Some((_, rest)) = cut(&QUOTE, line) {
            body = rest;
        } else if let Some((number, rest)) = cut(&NUMBERED, line) {
            end(&mut out);
            out.push(Word { text: number.trim().to_owned().into(), style: Style::Normal, ends: false, marker: true });
            body = rest;
        }
        inline(body, bold, &mut out);
        if bold {
            end(&mut out);
        }
    }
    out
}

/// One line's words: emphasis, code marks and links' addresses taken off, bold kept.
fn inline(s: &str, mut bold: bool, out: &mut Vec<Word>) {
    let text = LINK.replace_all(s, "$1");
    let text = ADDRESS.replace_all(&text, "");
    let (mut code, mut word) = (false, String::new());
    fn flush(word: &mut String, code: bool, bold: bool, out: &mut Vec<Word>) {
        let taken = std::mem::take(word);
        let w = if code { taken.as_str() } else { taken.trim_matches(|c| "*_~".contains(c)) };
        if !w.is_empty() {
            let style = if code { Style::Code } else if bold { Style::Bold } else { Style::Normal };
            out.push(Word { text: w.to_owned().into(), style, ends: false, marker: false });
        }
    }
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '`' {
            flush(&mut word, code, bold, out);
            code = !code;
        } else if ch.is_whitespace() {
            flush(&mut word, code, bold, out);
        } else if !code && matches!(ch, '*' | '_') && chars.peek() == Some(&ch) {
            chars.next();
            flush(&mut word, code, bold, out);
            bold = !bold;
        } else {
            word.push(ch);
        }
    }
    flush(&mut word, code, bold, out);
}

/// The words `chunk` at a time; the end of a paragraph ends a group early, a card is alone.
fn units(words: &[Word], chunk: usize) -> Vec<Unit> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let mut j = i + 1;
        if words[i].style != Style::Card {
            while j - i < chunk && !words[j - 1].ends && j < words.len() && words[j].style != Style::Card {
                j += 1;
            }
        }
        let text = words[i..j].iter().map(|w| w.text.as_ref()).collect::<Vec<_>>().join(" ");
        out.push(Unit { start: i, end: j, text, style: if j - i == 1 { words[i].style } else { Style::Normal } });
        i = j;
    }
    out
}

/// The text before the letter on the middle line, that letter, and what follows: the middle one of the letters.
fn focus(text: &str) -> (&str, &str, &str) {
    let letters: Vec<(usize, char)> = text.char_indices().filter(|(_, c)| !c.is_whitespace()).collect();
    let Some((at, ch)) = letters.get(letters.len() / 2) else { return (text, "", "") };
    (&text[..*at], &text[*at..at + ch.len_utf8()], &text[at + ch.len_utf8()..])
}

pub struct Closed;

pub struct Reader {
    hub: Entity<Hub>,
    /// The session whose reply is read, and its AI.
    session: String,
    ai: String,
    focus: FocusHandle,
    words: Vec<Word>,
    units: Vec<Unit>,
    index: usize,
    playing: bool,
    wpm: i64,
    /// The word's size; 0: from the terminal's size.
    font: i64,
    chunk: i64,
    /// The size shown now, what bigger and smaller step from.
    shown_font: i64,
    hint: Option<(SharedString, Task<()>)>,
    /// The AI is still writing.
    busy: bool,
    at_end: bool,
    empty: bool,
    over_top: bool,
    over_bottom: bool,
    wheel: f32,
    next: Option<Task<()>>,
    closing: Option<Task<()>>,
    reading: Option<Task<()>>,
    _look: Task<()>,
    area: Rc<Cell<Bounds<Pixels>>>,
    opened: Instant,
    /// The furthest word shown.
    furthest: usize,
    told: bool,
}

impl EventEmitter<Closed> for Reader {}

impl Focusable for Reader {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn kept(key: &str, default: i64, least: i64, most: i64) -> i64 {
    prefs::number(key).map(|n| n as i64).filter(|n| *n != 0).map_or(default, |n| n.clamp(least, most))
}

impl Reader {
    pub fn new(session: String, cx: &mut Context<Self>) -> Self {
        let look = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let looked = this.update(cx, |r: &mut Reader, cx| {
                    let wpm = kept(WPM, 275, 25, 2000);
                    if wpm != r.wpm {
                        r.wpm = wpm;
                        cx.notify();
                    }
                    if r.busy || r.words.is_empty() {
                        r.read(cx);
                    }
                });
                if looked.is_err() {
                    break;
                }
            }
        });
        let ai = session.strip_prefix("ai:").and_then(|s| s.split(':').next()).unwrap_or("claude").to_owned();
        let mut reader = Reader {
            hub: Hub::global(cx),
            session,
            ai,
            focus: cx.focus_handle(),
            words: Vec::new(),
            units: Vec::new(),
            index: 0,
            playing: true,
            wpm: kept(WPM, 275, 25, 2000),
            font: kept(FONT, 0, 10, 200),
            chunk: kept(CHUNK, 1, 1, 6),
            shown_font: 60,
            hint: None,
            busy: false,
            at_end: false,
            empty: false,
            over_top: false,
            over_bottom: false,
            wheel: 0.0,
            next: None,
            closing: None,
            reading: None,
            _look: look,
            area: Rc::default(),
            opened: Instant::now(),
            furthest: 0,
            told: false,
        };
        reader.read(cx);
        reader
    }

    // ---------- the text ----------

    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            return;
        }
        let hub = self.hub.read(cx);
        let Some(brief) = hub.chats.briefs.get(&self.session) else { return self.take(None, false, cx) };
        if let Some(name) = self.session.starts_with("ai:").then(|| brief.name.to_lowercase()) {
            self.ai = name;
        }
        let (busy, reply) = (brief.status == "busy", head::last_reply(hub, brief));
        self.reading = Some(cx.spawn(async move |this, cx| {
            let words = cx.background_spawn(async move { reply().map(|t| words(&t)) }).await;
            let _ = this.update(cx, |r, cx| {
                r.reading = None;
                r.take(words, busy, cx);
            });
        }));
    }

    fn unit_of(&self, word: usize) -> usize {
        self.units.iter().position(|u| word < u.end).unwrap_or(self.units.len().saturating_sub(1))
    }

    fn take(&mut self, new: Option<Vec<Word>>, busy: bool, cx: &mut Context<Self>) {
        self.busy = busy;
        cx.notify();
        let new = new.unwrap_or_default();
        if new.is_empty() {
            // Nothing yet: while the AI is writing it waits; otherwise it says so and leaves.
            if self.words.is_empty() && !busy && !self.empty {
                self.empty = true;
                self.close_in(1200, cx);
            }
            return;
        }
        if self.words.is_empty() {
            self.units = units(&new, self.chunk as usize);
            self.words = new;
            self.show(0);
            return self.wait(true, cx);
        }
        if new != self.words {
            let (old, at) = (self.words.len(), self.units.get(self.index).map_or(0, |u| u.start));
            self.units = units(&new, self.chunk as usize);
            self.words = new;
            self.show(self.unit_of(at.min(self.words.len() - 1)));
            if self.at_end && self.words.len() > old {
                // New words after the last one shown: on from there.
                self.at_end = false;
                self.closing = None;
                if self.playing {
                    self.show(self.unit_of(old));
                    self.wait(false, cx);
                }
                return;
            }
        }
        if self.at_end && !busy && self.playing && self.closing.is_none() {
            self.close_in(600, cx);
        }
    }

    // ---------- time ----------

    /// How much longer than the plain pace a unit stays: +1.1 after . ! ?, +0.9 after , ; : ) or before a "(", +0.5 for a
    /// number of three figures or more (then nothing else for the word), +0.5 for each 8 letters of a long one, +1.1 when a new
    /// paragraph comes. Nothing at a very slow pace.
    fn stays(&self, u: &Unit) -> f64 {
        if self.chunk * self.wpm <= 100 {
            return 1.0;
        }
        let mut m = 1.0;
        let last = &self.words[u.end - 1];
        if last.ends {
            m += 1.1;
        }
        if u.style == Style::Card {
            return m;
        }
        let figures: usize = self.words[u.start..u.end].iter().filter(|w| NUMBER.is_match(w.text.as_ref()).unwrap_or(false)).map(|w| w.text.chars().count()).sum();
        if figures > 0 {
            return if figures >= 3 { m + 0.5 } else { m };
        }
        if !last.marker {
            if last.text.contains(['.', '!', '?']) {
                m += 1.1;
            } else if last.text.contains([',', ';', ':', ')']) || self.words.get(u.end).is_some_and(|w| w.text.contains('(')) {
                m += 0.9;
            }
        }
        let (length, usual) = (u.text.chars().count() as f64 + 1.0, 8.0 * self.chunk as f64);
        if length > usual {
            m += 0.5 * (length / usual).ceil();
        }
        m
    }

    /// `plain`: what is on the screen stays for the plain pace (when it opens, and after a pause).
    fn wait(&mut self, plain: bool, cx: &mut Context<Self>) {
        self.next = None;
        let Some(u) = self.units.get(self.index).filter(|_| self.playing) else { return };
        let seconds = 60.0 / self.wpm as f64 * if plain { 1.0 } else { self.stays(u) };
        self.next = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs_f64(seconds)).await;
            let _ = this.update(cx, |r, cx| {
                if r.index + 1 < r.units.len() {
                    r.show(r.index + 1);
                    r.wait(false, cx);
                } else {
                    r.at_end = true;
                    if !r.busy {
                        r.close_in(600, cx);
                    }
                }
                cx.notify();
            });
        }));
    }

    fn show(&mut self, i: usize) {
        self.index = i;
        if let Some(u) = self.units.get(i) {
            self.furthest = self.furthest.max(u.end - 1);
        }
    }

    fn close_in(&mut self, ms: u64, cx: &mut Context<Self>) {
        self.closing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(ms)).await;
            let _ = this.update(cx, |r, cx| r.close(cx));
        }));
    }

    /// Leaves; how much was read goes to the reading statistics, once.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.next = None;
        if !self.told && !self.words.is_empty() {
            self.told = true;
            let words = self.words.len().min(100_000);
            let body = json!({
                "ai": self.ai, "words": words, "wordsRead": words.min(self.furthest + 1), "wpm": self.wpm,
                "ms": self.opened.elapsed().as_millis().min(86_400_000) as u64, "finished": self.furthest + 1 >= self.words.len(),
            });
            online::ask(cx, move |api| api.post::<Value>("v1/reader/sessions", &body)).detach();
        }
        cx.emit(Closed);
    }

    // ---------- the controls ----------

    fn pause(&mut self) {
        self.playing = false;
        self.next = None;
        self.closing = None;
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.units.is_empty() {
            return;
        }
        if self.playing {
            self.pause();
        } else {
            self.playing = true;
            self.at_end = false;
            self.wait(true, cx);
        }
        cx.notify();
    }

    fn go(&mut self, to: usize, cx: &mut Context<Self>) {
        if self.units.is_empty() {
            return;
        }
        self.show(to.min(self.units.len() - 1));
        self.at_end = false;
        self.closing = None;
        self.wait(false, cx);
        cx.notify();
    }

    /// Seconds back or on at this pace; out of the text nothing happens.
    fn skip(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let step = (self.wpm as f64 / 60.0 / self.chunk as f64 * seconds).floor() as i64;
        let to = self.index as i64 + step;
        if (0..self.units.len() as i64).contains(&to) {
            self.go(to as usize, cx);
        }
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        self.pause();
        self.go(0, cx);
    }

    fn seek(&mut self, share: f64, cx: &mut Context<Self>) {
        if self.units.len() > 1 {
            self.go((share.clamp(0.0, 1.0) * (self.units.len() - 1) as f64).round() as usize, cx);
        }
    }

    fn pace(&mut self, by: i64, cx: &mut Context<Self>) {
        let v = (self.wpm + by).clamp(25, 2000);
        if v != self.wpm {
            self.wpm = v;
            prefs::set(WPM, v);
            self.say(format!("{} WPM ({v} WPM)", if by > 0 { "+" } else { "\u{2212}" }), cx);
        }
    }

    fn size(&mut self, by: i64, cx: &mut Context<Self>) {
        let v = (if self.font == 0 { self.shown_font } else { self.font } + by).clamp(10, 200);
        if v != self.font {
            self.font = v;
            prefs::set(FONT, v);
            cx.notify();
        }
    }

    /// Words at a time; it stays on the word it was on.
    fn at_once(&mut self, by: i64, cx: &mut Context<Self>) {
        let v = (self.chunk + by).clamp(1, 6);
        if v == self.chunk {
            return;
        }
        let at = self.units.get(self.index).map_or(0, |u| u.start);
        self.chunk = v;
        prefs::set(CHUNK, v);
        self.units = units(&self.words, v as usize);
        self.go(self.unit_of(at), cx);
        self.say(format!("{} {v}", t("chat.reader.chunk")), cx);
    }

    fn say(&mut self, text: String, cx: &mut Context<Self>) {
        let gone = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1200)).await;
            let _ = this.update(cx, |r, cx| {
                r.hint = None;
                cx.notify();
            });
        });
        self.hint = Some((orbiterm_ui::shape::upper(&text).into(), gone));
        cx.notify();
    }

    /// None of the keys reach the terminal, except those with the Command key, which the menus take.
    fn key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if k.modifiers.platform || cfg!(not(target_os = "macos")) && k.modifiers.control {
            return;
        }
        cx.stop_propagation();
        match k.key.as_str() {
            "space" => self.toggle(cx),
            "left" | "j" => self.skip(-2.0, cx),
            "right" | "l" => self.skip(2.0, cx),
            "up" => self.pace(25, cx),
            "down" => self.pace(-25, cx),
            ";" => self.restart(cx),
            "=" | "+" => self.size(5, cx),
            "-" => self.size(-5, cx),
            "[" => self.at_once(-1, cx),
            "]" => self.at_once(1, cx),
            n if n.len() == 1 && n.as_bytes()[0].is_ascii_digit() => {
                let n = (n.as_bytes()[0] - b'0') as f64;
                self.seek((if n == 0.0 { 9.0 } else { n - 1.0 }) * 0.1, cx);
            }
            "shift" | "alt" | "control" | "function" => {}
            _ => self.close(cx),
        }
    }

    fn scrolled(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.wheel += match ev.delta {
            ScrollDelta::Pixels(p) => f32::from(p.y) / 10.0,
            ScrollDelta::Lines(l) => l.y,
        };
        let steps = self.wheel.trunc();
        if steps == 0.0 || self.units.is_empty() {
            return;
        }
        self.wheel -= steps;
        self.pause();
        self.go((self.index as i64 + steps as i64).max(0) as usize, cx);
    }

    // ---------- drawing ----------

    fn face(style: Style) -> Font {
        match style {
            Style::Code => font(ui::mono()),
            Style::Bold => font("Georgia").bold(),
            _ => font("Georgia"),
        }
    }

    fn width(text: &str, size: Pixels, style: Style, window: &Window) -> Pixels {
        if text.is_empty() {
            return px(0.0);
        }
        let run = TextRun { len: text.len(), font: Self::face(style), color: black(), background_color: None, underline: None, strikethrough: None };
        window.text_system().shape_line(text.to_owned().into(), size, &[run], None).width
    }

    fn step(id: &'static str, up: bool, help: &'static str, act: fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .w(px(18.0))
            .h(px(10.0))
            .cursor_pointer()
            .hover(|s| s.bg(ui::ca("accent", 0.2)))
            .tooltip(ui::tip(t(help)))
            .on_click(cx.listener(move |r, _, _, cx| {
                cx.stop_propagation();
                act(r, cx);
            }))
            .child(icon(if up { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN }, 0.7, c("txt3")))
    }

    fn button(id: &'static str, svg: &'static str, help: &'static str, act: fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>) -> Stateful<Div> {
        ui::icon_button(id, svg, t(help)).on_click(cx.listener(move |r, _, _, cx| {
            cx.stop_propagation();
            act(r, cx);
        }))
    }

    fn top_bar(&self, w: f32, cx: &mut Context<Self>) -> Div {
        let minutes = self.units.get(self.index).map_or(0.0, |u| (self.words.len() - u.end) as f64 / self.wpm as f64);
        let left = if minutes < 1.0 { t("chat.reader.lessThanMin") } else { tp("chat.reader.minutes", &[("n", &format!("{minutes:.0}"))]) };
        let value = |label: &str, value: i64| {
            div().flex().flex_none().items_center().gap(px(6.0)).child(div().text_color(c("dim")).child(t(label))).child(value.to_string())
        };
        let pair = |a: Stateful<Div>, b: Stateful<Div>| div().flex().flex_col().child(a).child(b);
        div()
            .absolute()
            .top(px(26.0))
            .left(px(24.0))
            .right(px(24.0))
            .h(px(28.0))
            .flex()
            .items_center()
            .gap(px(18.0))
            .text_size(px(13.0))
            .text_color(c("txt"))
            .when(w >= 300.0, |d| d.child(div().flex_none().italic().text_color(c("dim")).child(left)))
            .child(value("chat.reader.wpm", self.wpm).child(pair(
                Self::step("faster", true, "chat.reader.faster", |r, cx| r.pace(25, cx), cx),
                Self::step("slower", false, "chat.reader.slower", |r, cx| r.pace(-25, cx), cx),
            )))
            .when(w >= 440.0, |d| {
                d.child(value("chat.reader.chunk", self.chunk).child(pair(
                    Self::step("more", true, "chat.reader.moreWords", |r, cx| r.at_once(1, cx), cx),
                    Self::step("fewer", false, "chat.reader.fewerWords", |r, cx| r.at_once(-1, cx), cx),
                )))
            })
            .when(w >= 580.0, |d| {
                d.child(value("chat.reader.fontSize", self.shown_font).child(pair(
                    Self::step("bigger", true, "chat.reader.bigger", |r, cx| r.size(5, cx), cx),
                    Self::step("smaller", false, "chat.reader.smaller", |r, cx| r.size(-5, cx), cx),
                )))
            })
            .when(self.busy && w >= 720.0, |d| d.child(div().flex_none().text_color(c("accent")).child(t("chat.reader.writing"))))
            .child(div().flex_1())
            .child(Self::button("close-reader", icons::CLOSE, "chat.reader.close", |r, cx| r.close(cx), cx))
    }

    fn bottom_bar(&self, w: f32, cx: &mut Context<Self>) -> Div {
        let side = (w * 0.1).min(70.0);
        let track = (w - side * 2.0).max(1.0);
        let share = if self.units.len() > 1 { self.index as f32 / (self.units.len() - 1) as f32 } else { 0.0 };
        let area = self.area.clone();
        let to = move |at: Point<Pixels>| f64::from((f32::from(at.x - area.get().left()) - side) / track);
        let (press, slide) = (to.clone(), to);
        div()
            .absolute()
            .bottom(px(8.0))
            .left(px(side))
            .w(px(track))
            .child(
                div()
                    .id("place")
                    .relative()
                    .h(px(24.0))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, cx.listener(move |r, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        r.seek(press(ev.position), cx);
                    }))
                    .on_mouse_move(cx.listener(move |r, ev: &MouseMoveEvent, _, cx| {
                        if ev.pressed_button == Some(MouseButton::Left) {
                            r.seek(slide(ev.position), cx);
                        }
                    }))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(div().absolute().top(px(11.0)).w_full().h(px(2.0)).bg(c("dim")))
                    .child(div().absolute().top(px(11.0)).w(px(track * share)).h(px(2.0)).bg(c("txt")))
                    .child(div().absolute().top(px(6.0)).left(px(track * share - 6.0)).size(px(12.0)).rounded_full().bg(c("txt"))),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(14.0))
                    .child(Self::button("play", if self.playing { icons::PAUSE } else { icons::PLAY }, "chat.reader.play", |r, cx| r.toggle(cx), cx))
                    .child(Self::button("back", icons::REWIND, "chat.reader.back", |r, cx| r.skip(-2.0, cx), cx))
                    .child(Self::button("on", icons::FORWARD, "chat.reader.forward", |r, cx| r.skip(2.0, cx), cx))
                    .child(Self::button("restart", icons::RESTART, "chat.reader.restart", |r, cx| r.restart(cx), cx)),
            )
    }

    /// A word of the pause screen: a click goes to it.
    fn around(&self, i: usize, size: Pixels, cx: &mut Context<Self>) -> Stateful<Div> {
        let word = &self.words[i];
        div()
            .id(("word", i))
            .flex_none()
            .whitespace_nowrap()
            .font(Self::face(word.style))
            .text_size(size)
            .text_color(c("txt").opacity(0.5))
            .cursor_pointer()
            .hover(|s| s.text_color(c("hi")))
            .on_click(cx.listener(move |r, _, _, cx| {
                cx.stop_propagation();
                r.go(r.unit_of(i), cx);
            }))
            .child(word.text.clone())
    }

    fn flow(&self, words: std::ops::Range<usize>, cx: &mut Context<Self>) -> Div {
        let mut out = div().flex().flex_wrap().w_full().gap_x(px(5.0));
        for i in words {
            out = out.child(self.around(i, px(16.0), cx).line_height(px(24.0)));
            if self.words[i].ends {
                out = out.child(div().w_full().h(px(0.0)));
            }
        }
        out
    }
}

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = self.area.get();
        let (w, h) = (f32::from(area.size.width), f32::from(area.size.height));
        let base = if self.font > 0 { self.font as f32 } else { (w * 0.08).min(h * 0.18).clamp(18.0, 60.0) };
        self.shown_font = base.round() as i64;
        let (show_top, show_bottom) = (h >= 160.0, h >= 220.0);
        // The words sit between the bars, whose room is kept while they are hidden: the word never jumps.
        let (top, bottom) = (if show_top { 64.0 } else { 8.0 }, if show_bottom { h - 110.0 } else { h - 8.0 });
        let middle = (top + bottom) / 2.0;
        let (known, this) = (self.area.clone(), cx.entity_id());
        let measure = canvas(
            move |bounds, _, cx| {
                if known.replace(bounds) != bounds {
                    cx.defer(move |cx| cx.notify(this));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let at = |x: Pixels, size: Pixels| div().absolute().left(x).top(px(middle) - size * 0.7).line_height(size * 1.4).whitespace_nowrap().text_size(size);

        let mut out = div()
            .id("reader")
            .track_focus(&self.focus)
            .key_context("Reader")
            .absolute()
            .size_full()
            .overflow_hidden()
            .occlude()
            .bg(c("code-bg").opacity(1.0))
            .text_color(c("txt"))
            .on_key_down(cx.listener(|r, ev, _, cx| r.key(ev, cx)))
            .on_scroll(cx.listener(|r, ev, _, cx| r.scrolled(ev, cx)))
            .on_click(cx.listener(|r, _, window, cx| {
                r.focus.focus(window, cx);
                r.toggle(cx);
            }))
            .on_mouse_move(cx.listener(move |r, ev: &MouseMoveEvent, _, cx| {
                let y = f32::from(ev.position.y - r.area.get().top());
                let over = (y < 64.0, y > h - 110.0);
                if over != (r.over_top, r.over_bottom) {
                    (r.over_top, r.over_bottom) = over;
                    cx.notify();
                }
            }))
            .child(measure);
        if w == 0.0 {
            return out;
        }
        if self.empty {
            return out.child(div().absolute().top(px(middle - 20.0)).w_full().text_center().font_family("Georgia").text_size(px((base * 0.55).max(12.0))).text_color(c("dim")).child(t("chat.reader.empty")));
        }
        let Some(u) = self.units.get(self.index) else {
            return out.when(self.busy, |d| d.child(div().absolute().top(px(middle - base * 0.7)).w_full().text_center().font_family("Georgia").text_size(px(base)).child("\u{2026}")));
        };

        // The word: its focus letter on the middle, smaller when it wouldn't fit.
        let card = u.style == Style::Card;
        let face = if card { Style::Normal } else { u.style };
        let (pre, mid, post) = if card { (u.text.as_str(), "", "") } else { focus(&u.text) };
        let measured = |s: &str, size: f32| f32::from(Self::width(s, px(size), face, window));
        let mut size = if card { (base * 0.6).max(14.0) } else { base };
        if !card {
            let over = (measured(pre, size) + measured(mid, size) / 2.0).max(measured(mid, size) / 2.0 + measured(post, size));
            if over > w * 0.46 {
                size = (base * w * 0.46 / over).max(10.0);
            }
        }
        let total = measured(&u.text, size);
        let left = if card { w / 2.0 - total / 2.0 } else { w / 2.0 - measured(pre, size) - measured(mid, size) / 2.0 };
        let ink = if card || u.style == Style::Code { c("accent") } else { c("txt") };
        let word = at(px(left), px(size))
            .font(Self::face(face))
            .text_color(ink)
            .flex()
            .child(pre.to_owned())
            .child(div().text_color(c("accent")).child(mid.to_owned()))
            .child(post.to_owned())
            .when(self.at_end && self.busy, |d| d.child(" \u{2026}"));

        if !self.playing {
            let space = measured("n", size) * 0.5;
            let size = px(size);
            let (mut first, mut last) = (u.start, u.end);
            let (mut x, mut near) = (left - space, Vec::new());
            while first > 0 {
                let wide = f32::from(Self::width(&self.words[first - 1].text, size, self.words[first - 1].style, window));
                if x - wide < 30.0 {
                    break;
                }
                first -= 1;
                near.push((first, x - wide));
                x -= wide + space;
            }
            x = left + total + space;
            while last < self.words.len() {
                let wide = f32::from(Self::width(&self.words[last].text, size, self.words[last].style, window));
                if x + wide > w - 30.0 {
                    break;
                }
                near.push((last, x));
                x += wide + space;
                last += 1;
            }
            for (i, x) in near {
                out = out.child(at(px(x), size).child(self.around(i, size, cx)));
            }
            let half = f32::from(size) * 0.6 + 25.0;
            let (above, below) = (middle - half - top, bottom - middle - half);
            let column = |y: f32, h: f32| div().absolute().left(px(30.0)).right(px(30.0)).top(px(y)).h(px(h)).overflow_hidden().flex().flex_col();
            if above > 24.0 && first > 0 {
                out = out.child(column(top, above).justify_end().child(self.flow(first.saturating_sub(150)..first, cx).flex_none()));
            }
            if below > 24.0 && last < self.words.len() {
                out = out.child(column(middle + half, below).child(self.flow(last..self.words.len().min(last + 150), cx).flex_none()));
            }
        }
        out.child(word)
            .when(show_top && (!self.playing || self.over_top), |d| d.child(self.top_bar(w, cx)))
            .when(show_bottom && (!self.playing || self.over_bottom), |d| d.child(self.bottom_bar(w, cx)))
            .when_some(self.hint.as_ref().filter(|_| self.playing), |d, (hint, _)| {
                d.child(div().absolute().top(px(middle + base * 1.2)).w_full().text_center().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(c("dim")).child(hint.clone()))
            })
    }
}
