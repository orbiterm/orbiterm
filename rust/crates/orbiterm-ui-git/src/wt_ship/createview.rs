//! The create-PR page and the pieces it shares: steps, failure and stat rows.
use super::*;

impl ShipSheet {
    /// "3 commits · 4 files · +42 −7 · Show changes"
    pub(super) fn stat(&self, d: &Data, cx: &mut Context<Self>) -> Div {
        let mono = |text: String, color: &str| div().flex_none().text_color(c(color)).font_family(code_font()).child(text);
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .justify_end()
            .gap(u(4.0))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(u(12.0))
            .text_color(c("txt3"))
            .child(format!("{} \u{00b7} {} \u{00b7}", pl(d.s.ahead as usize, "commit"), pl(d.s.files as usize, "file")))
            .child(mono(format!("+{}", d.s.add), "accent-soft"))
            .child(mono(format!("\u{2212}{}", d.s.del), "red-soft"))
            .child("\u{00b7}")
            .child(link("changes", t("ship.showChanges")).on_click(Self::press(cx, |this, window, cx| {
                if !this.busy() {
                    this.show_changes(this.top.clone(), window, cx);
                }
            })))
    }

    pub(super) fn steps_view(&self, d: &Data, cx: &App) -> AnyElement {
        let bad = self.fail.as_ref().and_then(|f| f.at);
        steps(
            self.steps
                .iter()
                .enumerate()
                .map(|(i, text)| {
                    let mark = if bad == Some(i) {
                        Mark::Bad
                    } else if i < self.k {
                        Mark::Step(StepState::Done)
                    } else if i == self.k && bad.is_none() {
                        Mark::Step(StepState::Now)
                    } else {
                        Mark::Step(StepState::Todo)
                    };
                    (d.words(text), String::new(), mark)
                })
                .collect(),
            cx,
        )
    }

    pub(super) fn fail_view(&self, d: &Data) -> Option<AnyElement> {
        let f = self.fail.as_ref()?;
        Some(call_said(d.words(&f.title), d.words(&f.text), if d.mask.is_some() { String::new() } else { f.git.clone() }))
    }

    pub(super) fn line_field(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        self.line.update(cx, |l, _| l.set_editor_style(typed()));
        let focus = self.line.read(cx).focus_handle(cx);
        if !self.busy() {
            self.stops.add(focus.clone());
        }
        field(focus.is_focused(window), false).h(u(36.0)).px(u(12.0)).text_size(u(14.0)).when(self.busy(), |d| d.opacity(0.7)).child(div().flex_1().min_w_0().child(Input::new(&self.line))).into_any_element()
    }

    pub(super) fn create_view(&mut self, d: &Data, window: &Window, cx: &mut Context<Self>) -> (Vec<AnyElement>, AnyElement) {
        let empty = CreatePage { commits: vec![], body: String::new(), into: vec![], into_note: None, leftovers: None, single_commit: String::new(), has_workflows: false };
        let page = d.create.as_ref().unwrap_or(&empty);
        let s = &d.s;
        let mut body = vec![head(PULL, t("ship.create.title"), sub(&d.nm(&d.repo), &format!("\u{00b7} {}", t("ship.from")), vec![d.nm(&s.branch)]))];
        if let Phase::PrOpen { number, url } = &self.phase {
            let mut lines = vec![];
            if d.mask.is_none() {
                lines.push(div().text_color(c("accent-soft")).font_family(code_font()).text_size(u(11.0)).child(url.trim_start_matches("https://").to_string()).into_any_element());
            }
            if page.has_workflows {
                lines.push(div().child(t("ship.create.checksRunning")).into_any_element());
            }
            body.push(done(tp("ship.create.open", &[("number", &number.to_string())]), lines));
            let f = self.stops.get("go", cx);
            let foot = foot().child(self.cancel_btn("ship.done", cx)).child(btn("go", Btn::Go, t("ship.openOnGitHub"), &f, false).child(enter_key()).on_click(Self::press(cx, |this, _, cx| this.open_pr(cx))));
            return (body, foot.into_any_element());
        }
        let busy = self.busy();
        body.push(label(t("ship.field.title")).mb(u(6.0)).into_any_element());
        body.push(self.line_field(window, cx));
        body.push(hint(ship_sheet::suggest_title(&d.title, d.create.as_ref(), &s.branch, d.mask.is_some()).hint));
        self.text.update(cx, |t, _| t.set_editor_style(typed()));
        let text_focus = self.text.read(cx).focus_handle(cx);
        if !busy {
            self.stops.add(text_focus.clone());
        }
        body.push(label(t("ship.field.description")).mt(u(16.0)).mb(u(6.0)).into_any_element());
        let text = field(text_focus.is_focused(window), false).items_start().px(u(12.0)).py(u(8.0)).font_family(code_font()).when(busy, |d| d.opacity(0.7)).child(div().flex_1().min_w_0().child(Textarea::new(&self.text)));
        // Before the field makes a new line of it.
        let text = text.capture_action(cx.listener(|this, key: &Enter, window, cx| {
            if key.secondary {
                cx.stop_propagation();
                this.enter(window, cx);
            }
        }));
        body.push(text.into_any_element());
        body.push(self.base_row(d, page, cx));
        if let Some(n) = page.into_note.as_ref().filter(|_| page.into.first() == Some(&self.into) && !page.into.contains(&s.base)) {
            body.push(hint(d.words(n)));
        }
        let left = page.leftovers.as_deref().unwrap_or_default();
        if busy || self.fail.is_some() {
            body.push(self.steps_view(d, cx));
            body.extend(self.fail_view(d));
        } else {
            // Everything not committed goes in: the sheet says which files, and warns about the ones that look like secrets.
            let mut rows = vec![];
            let tags = |files: Vec<&ship_ops::Leftover>, max: usize, frame: Hsla, color: Hsla| {
                let more = files.len().saturating_sub(max);
                names(&files.iter().take(max).map(|f| d.nm(&f.path)).collect::<Vec<_>>(), (more > 0).then(|| tp("ship.andMoreBare", &[("count", &more.to_string())])), frame, color)
            };
            if s.dirty > 0 {
                let text = rich("ship.create.uncommitted", &[("count", &s.dirty.to_string())], c("txt2"));
                rows.push(note(COMMIT, div().child(text).when(!left.is_empty(), |x| x.child(tags(left.iter().collect(), 6, ca("accent", 0.18), c("txt2"))))));
            }
            let secret: Vec<_> = left.iter().filter(|f| f.secret).collect();
            if !secret.is_empty() {
                let n = secret.len().to_string();
                let text = rich("ship.create.secret", &[("count", &n), ("host", &d.host_name())], c("amber"));
                rows.push(note_warn(div().child(text).child(tags(secret, 4, ca("amber", 0.45), c("amber"))).child(tp("ship.create.secretTail", &[("count", &n)]))));
            }
            rows.push(note(PUSH, self.tail(d)));
            body.push(notes(rows));
        }
        if let Some(big) = left.iter().find(|f| f.big).filter(|_| !busy) {
            body.push(call(true, BAD, rich("ship.create.big", &[("name", &d.nm(&big.path)), ("mb", &(big.size as f64 / 1_048_576.0).round().to_string())], c("hi"))));
        }
        let text = if self.fail.is_some() {
            t("ship.tryAgain")
        } else {
            match ship_sheet::via(s) {
                Via::Gh => t("ship.create.btnPr"),
                Via::Browser => tp("ship.create.btnPushOpen", &[("host", &d.host_name())]),
                Via::Push => t("ship.create.btnPush"),
            }
        };
        let working = if ship_sheet::via(s) == Via::Gh { "ship.create.creating" } else { "ship.create.pushing" };
        let keys = div().flex().flex_1().items_center().gap(u(4.0)).text_size(u(11.0)).text_color(c("dim")).when(!busy, |x| x.child(kbd(format!("{MOD}\u{21a9}"))).child(t("ship.create.fromDescription")));
        let foot = foot().child(keys).child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(text, working, Btn::Go, cx));
        (body, foot.into_any_element())
    }

    /// How the branch gets there, and who opens the pull request.
    pub(super) fn tail(&self, d: &Data) -> Rich {
        let s = &d.s;
        let pushed = if s.upstream.is_some() && s.unpushed == Some(0) && s.dirty == 0 { "pushed" } else { "push" };
        let (branch, remote, host) = (d.nm(&s.branch), d.nm(&d.remote_name()), d.host_name());
        let kind = s.remote.as_ref().map(|r| r.kind);
        let user = s.gh_user.clone().filter(|_| d.mask.is_none());
        let place = match &s.remote {
            None => format!(" ({})", t("ship.theRemote")),
            Some(r) if !r.host.is_empty() => format!(" ({})", d.nm(&r.host)),
            _ => String::new(),
        };
        let say = |way: &str| {
            let values = [("branch", branch.as_str()), ("remote", remote.as_str()), ("host", host.as_str()), ("user", user.as_deref().unwrap_or("")), ("where", place.as_str())];
            rich(&format!("ship.create.{pushed}.{way}"), &values, c("txt2"))
        };
        match (ship_sheet::via(s), kind) {
            (Via::Gh, _) => say(if user.is_some() { "ghUser" } else { "gh" }),
            (_, Some(RemoteKind::Github | RemoteKind::Ghe)) => say("github").then(&t(if s.gh_installed { "ship.create.ghNotSignedIn" } else { "ship.create.ghInstall" })),
            (_, Some(RemoteKind::Gitlab)) => say("gitlab"),
            (Via::Browser, _) => say("other"),
            _ => say("none"),
        }
    }

    pub(super) fn base_row(&mut self, d: &Data, page: &CreatePage, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.busy();
        let f = self.stops.get("into", cx);
        let pop = with_tip(
            div()
                .id("into")
                .track_focus(&f)
                .flex()
                .items_center()
                .gap(u(6.0))
                .h(u(28.0))
                .px(u(9.0))
                .rounded(u(6.0))
                .border_1()
                .border_color(ca("accent", 0.38))
                .bg(black().opacity(0.34))
                .text_color(c("hi"))
                .font_family(code_font())
                .focus_visible(|s| s.border_color(c("accent-soft"))),
            &t("ship.field.intoTip"),
        )
        .aria_label(t("ship.field.into"))
        .child(art(BRANCH, 13.0, c("accent-soft")))
        .child(d.nm(&self.into))
        .child(art(DOWN, 10.0, c("txt3")))
        .map(|x| if busy { x.opacity(0.7) } else {
            x.cursor(shape::pointer()).hover(|s| s.border_color(c("accent-soft"))).on_click(cx.listener(|this, _, window, cx| {
                this.menu = !this.menu;
                window.focus(&this.focus, cx);
                cx.stop_propagation();
                cx.notify();
            }))
        });
        let menu = self.menu.then(|| {
            let rows = page.into.iter().enumerate().map(|(i, b)| {
                let (on, pick) = (*b == self.into, b.clone());
                div()
                    .id(("into", i))
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .h(u(28.0))
                    .px(u(8.0))
                    .rounded(u(5.0))
                    .cursor(shape::pointer())
                    .text_color(if on { c("hi") } else { c("txt") })
                    .when(on, |x| x.font_weight(FontWeight::SEMIBOLD).bg(ca("accent", 0.16)))
                    .hover(|s| s.bg(ca("accent", 0.16)).text_color(c("hi")))
                    .child(art(BRANCH, 12.0, c("accent-soft")))
                    .child(d.nm(b))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.into = pick.clone();
                        this.menu = false;
                        cx.notify();
                    }))
            });
            deferred(
                div()
                    .id("into-menu")
                    .occlude()
                    .absolute()
                    .left_0()
                    .top(u(32.0))
                    .min_w(u(192.0))
                    .max_h(u(192.0))
                    .overflow_y_scroll()
                    .p(u(4.0))
                    .rounded(u(8.0))
                    .border_1()
                    .border_color(ca("accent", 0.42))
                    .bg(c("panel"))
                    .shadow_lg()
                    .font_family(code_font())
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.menu = false;
                        cx.notify();
                    }))
                    .children(rows),
            )
            .with_priority(3)
        });
        div().flex().items_center().gap(u(10.0)).mt(u(16.0)).child(label(t("ship.field.into"))).child(div().relative().flex_none().child(pop).children(menu)).child(self.stat(d, cx)).into_any_element()
    }
}
