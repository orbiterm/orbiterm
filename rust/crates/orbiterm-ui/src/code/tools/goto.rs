//! Monaco's go to line: while a line is typed the text goes there and the line is lit; Enter puts the cursor in it, Esc brings the
//! text back to where it was.
use super::super::quick::{quick, quick_row};
use super::*;
use orbiterm_base::tp;

pub(super) struct Goto {
    pub(super) input: Entity<InputState>,
    /// The line typed so far, counted from 0.
    pub(super) line: Option<usize>,
    /// Where the text was, and the selection: Esc goes back there, unless the user has put the cursor elsewhere.
    was: (f64, Range<usize>),
    _sub: Subscription,
}

/// The number a text begins with, as JavaScript's parseInt reads it.
fn int(text: Option<&str>) -> Option<i64> {
    let text = text?.trim();
    let (minus, digits) = text.strip_prefix('-').map_or((false, text.strip_prefix('+').unwrap_or(text)), |t| (true, t));
    let n: i64 = digits[..digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len())].parse().ok()?;
    Some(if minus { -n } else { n })
}

/// Counted from 1; from the end when it is less than nothing.
fn within(n: i64, last: usize) -> usize {
    let last = last as i64;
    (if n >= 0 { n } else { last + 1 + n }).clamp(1, last) as usize
}

impl Tools {
    pub fn open_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |i, cx| i.focus(window, cx));
        let sub = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let line = this.aim(cx).1.map(|(line, _)| line);
                if let Some(line) = line {
                    this.to = Some(To::Middle(line as u32));
                }
                if let Some(g) = &mut this.goto {
                    g.line = line;
                }
                this.mark(cx);
            }
            InputEvent::PressEnter { secondary: false, .. } => this.accept(window, cx),
            InputEvent::Blur => {
                this.shut_goto(cx);
                this.touched(window, cx);
            }
            _ => {}
        });
        let s = self.state.read(cx);
        self.goto = Some(Goto { input, line: None, was: (s.scroll_y_f64(), s.selected_range()), _sub: sub });
        cx.notify();
    }

    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((line, column)) = self.aim(cx).1 else { return };
        self.goto = None;
        self.go_to(line as u32, column as u32, window, cx);
        self.mark(cx);
        self.state.update(cx, |s, cx| s.focus(window, cx));
    }

    /// Without going anywhere.
    pub fn shut_goto(&mut self, cx: &mut Context<Self>) {
        let Some(g) = self.goto.take() else { return };
        if g.line.is_some() && self.state.read(cx).selected_range() == g.was.1 {
            self.to = None;
            self.state.update(cx, |s, cx| s.set_scroll_y_f64(g.was.0, cx));
        }
        self.mark(cx);
    }

    /// What is typed: what the box says to it, and the line and the letter it means, counted from 0.
    fn aim(&self, cx: &App) -> (String, Option<(usize, usize)>) {
        let Some(g) = &self.goto else { return (String::new(), None) };
        let (typed, text) = (g.input.read(cx).value(), self.state.read(cx).text());
        let mut parts = typed.split([',', ':', '#']);
        let total = text.lines_len();
        let Some(line) = int(parts.next()) else { return (tp("editor.goto.type", &[("total", &total.to_string())]), None) };
        let line = within(line, total);
        let shown = line.to_string();
        let here = text.slice_line(line - 1).to_string();
        // Columns as they are seen: a tab goes to its next stop.
        let mut stops = vec![0];
        for c in here.trim_end_matches(['\r', '\n']).chars() {
            let at = stops[stops.len() - 1];
            stops.push(if c == '\t' { at - at % self.tab + self.tab } else { at + 1 });
        }
        let last = stops[stops.len() - 1] + 1;
        let column = parts.next();
        let Some(n) = int(column) else {
            let says = match column {
                None => tp("editor.goto.line", &[("line", &shown)]),
                Some(_) => tp("editor.goto.column", &[("line", &shown), ("total", &last.to_string())]),
            };
            return (says, Some((line - 1, 0)));
        };
        let column = within(n, last);
        let letter = stops.iter().rposition(|at| *at < column).unwrap_or(0);
        (tp("editor.goto.both", &[("line", &shown), ("col", &column.to_string())]), Some((line - 1, letter)))
    }

    pub(super) fn goto_box(&self, cx: &mut Context<Self>) -> Option<Div> {
        let g = self.goto.as_ref()?;
        let row = quick_row(true).id("goto").cursor_pointer().child(self.aim(cx).0);
        Some(quick(":", &g.input, row.on_click(cx.listener(|this, _, window, cx| this.accept(window, cx)))))
    }
}
