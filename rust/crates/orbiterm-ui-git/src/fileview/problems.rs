//! A JSON file's problems: found a moment after the last key, told over what the mouse is on, and gone through with F8 as VS Code
//! goes through them, errors first.
use super::*;
use orbiterm_ui::hand::{self, Looks};
use crate::json::{self, Problem};

/// How high the message over the lines is, with its arrow.
const TALL: f32 = 73.0;
const ARROW: f32 = 7.0;

#[derive(Default)]
pub(super) struct Problems {
    /// Errors first, each kind from the top down.
    list: Vec<Problem>,
    /// The one that was gone to: it is told until it is mended or the message shut.
    told: Option<usize>,
    /// What the mouse lies on, and whether it did long enough to be told.
    under: Option<(Range<usize>, bool)>,
}

impl Problems {
    /// How many errors, or warnings.
    pub(super) fn count(&self, errors: bool) -> usize {
        self.list.iter().filter(|p| p.1 == errors).count()
    }
}

impl FileView {
    pub(super) fn check(&mut self, cx: &mut Context<Self>) {
        self.seq += 1;
        if self.lang.is_none_or(|l| !l.id.starts_with("json")) {
            if !self.problems.list.is_empty() {
                self.found(vec![], cx);
            }
            return;
        }
        let (seq, text) = (self.seq, self.state.read(cx).text().clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            if this.update(cx, |this, _| this.seq == seq).unwrap_or(false) {
                let problems = cx.background_executor().spawn(async move { json::problems(&text.to_string()) }).await;
                let _ = this.update(cx, |this, cx| {
                    if this.seq == seq {
                        this.found(problems, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn found(&mut self, mut problems: Vec<Problem>, cx: &mut Context<Self>) {
        problems.sort_by_key(|p| (!p.1, p.0.start));
        // The one told is still there if the same is wrong at the same place.
        let told = self.told().map(|p| (p.0.start, p.2));
        self.problems = Problems { told: told.and_then(|told| problems.iter().position(|p| (p.0.start, p.2) == told)), under: None, list: problems };
        let marks = self.problems.list.iter().map(|(r, bad, _)| (r.clone(), *bad)).collect();
        self.tools.update(cx, |t, cx| t.problems(marks, cx));
        self.state.update(cx, |s, cx| {
            let text = s.text().clone();
            let place = |at: usize| text.offset_to_position(at.min(text.len()));
            let severity = |bad: bool| if bad { DiagnosticSeverity::Error } else { DiagnosticSeverity::Warning };
            let list: Vec<_> = self.problems.list.iter().map(|(r, bad, key)| Diagnostic::new(place(r.start)..place(r.end), t(key)).with_severity(severity(*bad))).collect();
            if let Some(set) = s.diagnostics_mut() {
                set.reset(&text);
                set.extend(list);
            }
            cx.notify();
        });
        cx.notify();
    }

    fn told(&self) -> Option<&Problem> {
        self.problems.list.get(self.problems.told?)
    }

    /// The problem at the cursor or the first after it; from the one told on to the next (`back`: the one before).
    pub fn next_problem(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (at, list) = (self.state.read(cx).cursor(), &self.problems.list);
        let on = |p: &Problem| p.0.start <= at && at <= p.0.end;
        let count = list.len();
        let next = match self.problems.told.filter(|i| list.get(*i).is_some_and(on)) {
            Some(i) => (i + if back { count - 1 } else { 1 }) % count,
            None => list.iter().position(|p| on(p) || at <= p.0.start).unwrap_or(if back { count.saturating_sub(1) } else { 0 }),
        };
        self.tell(next, window, cx);
    }

    fn tell(&mut self, which: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((range, ..)) = self.problems.list.get(which) else { return };
        let pos = self.state.read(cx).text().offset_to_position(range.start);
        self.go_to(Place { line: pos.line + 1, column: pos.character + 1 }, window, cx);
        (self.problems.told, self.problems.under) = (Some(which), None);
        self.focus(window, cx);
    }

    /// Esc, or the message's cross. True: there was one.
    pub(super) fn shut_problem(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.problems.told.take().is_some()
    }

    /// The mouse may lie on another one now: that is told after a moment.
    pub(super) fn hovered(&mut self, cx: &mut Context<Self>) {
        let now = self.state.read(cx).diagnostic_popover().filter(|_| !self.typed).map(|e| e.range.clone());
        if now.as_ref() == self.problems.under.as_ref().map(|u| &u.0) {
            return;
        }
        self.problems.under = now.clone().map(|range| (range, false));
        if now.is_none() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(under) = this.problems.under.as_mut().filter(|u| Some(&u.0) == now.as_ref()) {
                    under.1 = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The mouse went out of the text and of what is told over it.
    pub(super) fn unhovered(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.state.read(cx).input_bounds().contains(&window.mouse_position()) {
            self.state.update(cx, |s, cx| s.clear_diagnostic_popover(cx));
        }
    }

    /// The text of a problem, with what found it.
    fn message(&self, key: &'static str) -> Div {
        div().flex().whitespace_nowrap().font_family(look::code_font()).text_size(u(13.0)).line_height(u(20.0)).child(t(key)).child(div().ml(u(6.0)).opacity(0.6).child(format!("json({})", json::code(key))))
    }

    /// The problem the mouse lies on, long enough to be told.
    pub(super) fn lain_on(&self) -> Option<&Range<usize>> {
        self.problems.under.as_ref().filter(|u| u.1).map(|u| &u.0)
    }

    /// What is told of the problem under the mouse, over it, or under it in the first lines.
    pub(super) fn popover(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let range = self.lain_on()?;
        let which = self.problems.list.iter().position(|p| p.0 == *range)?;
        let (at, corner) = (self.state.read(cx).range_to_bounds(range)?, self.corner(cx));
        let fg = hand::either(rgb(0xcccccc).into(), c("txt"));
        let foot = div()
            .flex()
            .gap(u(16.0))
            .pl(u(8.0))
            .pr(u(10.0))
            .border_t_1()
            .border_color(hand::rim(0.13))
            .bg(look::code_bg())
            .text_size(u(12.0))
            .line_height(u(22.0))
            .child(
                div().id("view").cursor_pointer().text_color(hand::either(rgb(0x3794ff).into(), c("sky"))).child(format!("{} ({})", t("editor.problem.view"), if cfg!(target_os = "macos") { "\u{2325}F8" } else { "Alt+F8" })).act(
                    cx,
                    move |this: &mut Self, _, window, cx| this.tell(which, window, cx),
                ),
            )
            .child(t("editor.problem.noFixes"));
        Some(
            div()
                .id("problem-hover")
                .absolute()
                .left(at.left() - corner.x)
                .top(beside(at, 53.0) - corner.y)
                .occlude()
                .border_1()
                .border_color(hand::rim(0.27))
                .bg(look::code_bg())
                .as_float()
                .font_family(look::font())
                .text_color(fg)
                .on_hover(cx.listener(|this, over: &bool, window, cx| {
                    if !over {
                        this.unhovered(window, cx);
                    }
                }))
                .child(self.message(self.problems.list[which].2).pl(u(8.0)).pr(u(10.0)).py(u(4.0)))
                .child(foot),
        )
    }

    /// What is told of the problem that was gone to: across the lines under it, or over it where the text ends.
    pub(super) fn problem(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (range, bad, key) = self.told()?.clone();
        let s = self.state.read(cx);
        let len = s.text().len();
        let (at, all, corner) = (s.range_to_bounds(&(range.start.min(len)..range.start.min(len)))?, s.input_bounds(), self.corner(cx));
        let color = c(if bad { "red" } else { "amber" });
        let under = at.bottom() - corner.y;
        let over = at.bottom() + look::cpx(TALL) > all.bottom();
        let counted = tp("editor.problem.count", &[("n", &(self.problems.told? + 1).to_string()), ("count", &self.problems.list.len().to_string())]);
        let label = |id: &'static str, icon: &str, text: String| bare(id, text).size(u(22.0)).child(ci(icon, look::code_fg()));
        let head = div()
            .flex()
            .items_center()
            .h(u(24.0))
            .pl(u(20.0))
            .pr(u(2.0))
            .bg(color.opacity(0.1))
            .child(ci(if bad { "error" } else { "warning" }, color).mr(u(4.0)))
            .child(div().text_color(gpui::white()).child(orbiterm_base::folders::last_part(&self.name).to_owned()))
            .child(div().flex_1().pt(u(2.0)).ml(u(5.85)).text_size(u(11.7)).text_color(rgba(0xccccccb3)).child(counted))
            .child(label("problem-next", "arrow-down", t("editor.cmd.problem-next")).act(cx, |this: &mut Self, _, window, cx| this.next_problem(false, window, cx)))
            .child(label("problem-back", "arrow-up", t("editor.cmd.problem-back")).act(cx, |this: &mut Self, _, window, cx| this.next_problem(true, window, cx)))
            .child(label("problem-close", "close", t("common.close")).act(cx, |this: &mut Self, _, _, cx| {
                this.shut_problem(cx);
            }));
        let arrow = canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let mut path = PathBuilder::fill();
                path.move_to(b.bottom_left());
                path.line_to(point(b.center().x, b.top()));
                path.line_to(b.bottom_right());
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            },
        );
        let side = look::cpx(ARROW);
        let body = div()
            .flex()
            .flex_col()
            .h(u(TALL - ARROW))
            .occlude()
            .border_y_1()
            .border_color(color)
            .font_family(look::font())
            .text_size(u(13.0))
            .line_height(u(24.0))
            .text_color(look::code_fg())
            .child(head)
            .child(div().flex_1().overflow_hidden().border_t_1().border_color(color).pt(u(13.0)).pl(u(28.0)).child(self.message(key)));
        Some(
            div()
                .absolute()
                .left_0()
                .right(look::cpx(14.0) + px(self.tools.read(cx).mini_w()))
                .bg(look::code_bg())
                .top(if over { (under - at.size.height - look::cpx(TALL - ARROW)).max(px(0.0)) } else { under })
                .when(!over, |d| d.child(arrow.w(side * 2.0).h(side).ml(at.left() - corner.x - side)))
                .child(body),
        )
    }
}
