//! The create-PR page and the pieces it shares: steps, failure and stat rows.
use super::*;

impl ShipSheet {
    /// "3 commits · 4 files · +42 −7 · Show changes"
    pub(super) fn stat(&mut self, d: &Data, window: &Window, cx: &mut Context<Self>) -> Div {
        let piece = |text: String| Piece { text, ..Piece::default() };
        let lines = |text: String, color: &str| Piece { color: Some(c(color)), family: Some(mono()), scale: Some(0.92), ..piece(text) };
        let text = vec![
            piece(format!("{} \u{00b7} {} \u{00b7} ", pl(d.s.ahead as usize, "commit"), pl(d.s.files as usize, "file"))),
            lines(format!("+{}", d.s.add), hand::either("accent-soft", "green")),
            piece(" ".into()),
            lines(format!("\u{2212}{}", d.s.del), hand::either("red-soft", "red")),
            piece(" \u{00b7}\u{00a0}".into()),
        ];
        let f = self.stops.get("changes", true, cx);
        let changes = link("changes", t("ship.showChanges"), &f).on_click(Self::press(cx, |this, window, cx| {
            if !this.busy() {
                this.show_changes(this.top.clone(), window, cx);
            }
        }));
        let wide = |pieces: &[Piece]| crate::flow::width(pieces, cpx(12.0), window);
        let wide = wide(&text) + wide(&[piece(t("ship.showChanges"))]);
        let all = container_query(move |room, _, _| {
            // Where the link has no room, "…" stands for all of it.
            let fits = wide <= room.width + px(0.5);
            let line = div().flex().overflow_hidden().whitespace_nowrap().child(flow(text).flex_none());
            if fits { line.justify_end().child(changes) } else { line.child("\u{2026}") }
        });
        div().flex_shrink(1.0).min_w_0().ml_auto().w(wide.ceil()).h(high(12.0, 1.45)).text_size(u(12.0)).line_height(high(12.0, 1.45)).text_color(c("txt3")).child(all)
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
        Some(call_said(INFO, &d.words(&f.title), &d.words(&f.text), if d.mask.is_some() { String::new() } else { f.git.clone() }))
    }

    pub(super) fn line_field(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        self.line.update(cx, |l, _| l.set_editor_style(typed()));
        let focus = self.line.read(cx).focus_handle(cx);
        if !self.busy() {
            self.stops.add(focus.clone());
        }
        let field = field(focus.is_focused(window), false).h(u(hand::either(36.0, 28.0))).px(u(if hand::characters() { 6.0 } else { 12.0 })).when(hand::characters(), |d| d.children(crate::own::prompt())).text_size(u(14.0)).line_height(line::normal(&shape::sans(), 14.0));
        field.when(self.busy(), |d| d.opacity(0.7)).child(div().flex_1().min_w_0().child(Input::new(&self.line))).into_any_element()
    }

    fn text_field(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        self.text.update(cx, |t, _| t.set_editor_style(typed()));
        let focus = self.text.read(cx).focus_handle(cx);
        if !self.busy() {
            self.stops.add(focus.clone());
        }
        // What scrolls out of it is seen in its padding too.
        let room = Edges { top: cpx(8.0), right: cpx(12.0), bottom: cpx(8.0), left: cpx(12.0) };
        self.text.update(cx, |t, _| t.set_editor_paddings(room));
        let field = field(focus.is_focused(window), false).h(u(self.area)).items_start().font_family(mono()).line_height(high(13.0, 1.5));
        // Before the field makes a new line of it.
        let field = field.capture_action(cx.listener(|this, key: &Enter, window, cx| {
            if key.secondary {
                cx.stop_propagation();
                this.enter(window, cx);
            }
        }));
        let corner = div().id("area-corner").absolute().right_0().bottom_0().cursor_ns_resize().child(art(CORNER, 16.0, hand::either(black().opacity(0.45), c("dim"))));
        let corner = corner.on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            this.pull = Some(ev.position.y - cpx(this.area));
        }));
        field.when(self.busy(), |d| d.opacity(0.7)).child(div().flex_1().min_w_0().h_full().child(Textarea::new(&self.text))).child(corner).into_any_element()
    }

    pub(super) fn create_view(&mut self, d: &Data, window: &Window, cx: &mut Context<Self>) -> (Vec<AnyElement>, AnyElement) {
        let empty = CreatePage { commits: vec![], body: String::new(), into: vec![], into_note: None, leftovers: None, single_commit: String::new(), has_workflows: false };
        let page = d.create.as_ref().unwrap_or(&empty);
        let s = &d.s;
        let mut body = vec![head(PULL, self.title(d), Some(sub(&d.nm(&d.repo), &format!("\u{00b7} {}", t("ship.from")), &[&d.nm(&s.branch)]))).into_any_element()];
        if let Phase::PrOpen { number, url } = &self.phase {
            body.push(self.opened(d, *number, url, page.has_workflows, cx));
            let f = self.stops.get("go", true, cx);
            let foot = foot().child(self.cancel_btn("ship.done", cx));
            let open = btn("go", Btn::Go, Some(art(OUT, 12.8, hand::either(c("ink"), hand::main_ink())).into_any_element()), t("ship.openOnGitHub"), &f, false).child(enter_key());
            return (body, foot.child(open.on_click(Self::press(cx, |this, _, cx| this.open_pr(cx)))).into_any_element());
        }
        let busy = self.busy();
        body.push(label(t("ship.field.title")).mb(u(6.0)).into_any_element());
        body.push(self.line_field(window, cx));
        body.push(hint(ship_sheet::suggest_title(&d.title, d.create.as_ref(), &s.branch, d.mask.is_some()).hint).into_any_element());
        body.push(label(t("ship.field.description")).mt(u(16.0)).mb(u(6.0)).into_any_element());
        body.push(self.text_field(window, cx));
        body.push(self.base_row(d, page, window, cx));
        if let Some(n) = page.into_note.as_ref().filter(|_| page.into.first() == Some(&self.into) && !page.into.contains(&s.base)) {
            body.push(hint(d.words(n)).into_any_element());
        }
        if busy || self.fail.is_some() {
            body.push(self.steps_view(d, cx));
            body.extend(self.fail_view(d));
        } else {
            body.push(notes(self.goes_in(d, page)));
        }
        if let Some(big) = page.leftovers.iter().flatten().find(|f| f.big).filter(|_| !busy) {
            let mb = (big.size as f64 / 1_048_576.0).round().to_string();
            body.push(call(true, INFO, rich("ship.create.big", &[("name", &d.nm(&big.path)), ("mb", &mb)], c("hi"))));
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
        let foot = foot().when(!busy, |x| x.child(keys(&[format!("{MOD}\u{21a9}")], t("ship.create.fromDescription"))));
        (body, foot.child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(text, working, Btn::Go, cx)).into_any_element())
    }

    fn opened(&self, d: &Data, number: u64, url: &str, workflows: bool, cx: &App) -> AnyElement {
        let address = Piece { text: url.trim_start_matches("https://").into(), color: Some(c("accent-soft")), family: Some(mono()), scale: Some(11.0 / 12.0), ..Piece::default() };
        let address = (d.mask.is_none() && !url.is_empty()).then(|| flow(vec![address]).into_any_element());
        let runs = workflows.then(|| t("ship.create.checksRunning").into_any_element());
        done(tp("ship.create.open", &[("number", &number.to_string())]), address.into_iter().chain(runs).collect(), cx)
    }

    /// Everything not committed goes in: the sheet says which files, and warns about the ones that look like secrets.
    fn goes_in(&self, d: &Data, page: &CreatePage) -> Vec<AnyElement> {
        let mut rows = vec![];
        let shown = |files: Vec<&ship_ops::Leftover>| files.into_iter().map(|f| d.nm(&f.path)).collect::<Vec<_>>();
        let left = page.leftovers.as_deref().unwrap_or_default();
        if d.s.dirty > 0 {
            let text = rich("ship.create.uncommitted", &[("count", &d.s.dirty.to_string())], c("txt2"));
            let files = names(&shown(left.iter().collect()), 6, ca("accent", 0.18), c("txt2"), c("dim")).mt(u(4.0));
            rows.push(note(COMMIT, div().child(text).when(!left.is_empty(), |x| x.child(files))));
        }
        let secret = shown(left.iter().filter(|f| f.secret).collect());
        if !secret.is_empty() {
            let n = secret.len().to_string();
            let text = rich("ship.create.secret", &[("count", &n), ("host", &d.host_name())], c("amber"));
            let files = names(&secret, 4, ca("amber", 0.45), c("amber"), c("dim")).mt(u(4.0));
            rows.push(note_warn(div().child(text).child(files).child(tp("ship.create.secretTail", &[("count", &n)]))));
        }
        rows.push(note(PUSH, self.tail(d)));
        rows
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
            (_, Some(RemoteKind::Github | RemoteKind::Ghe)) => say("github").quietly(t(if s.gh_installed { "ship.create.ghNotSignedIn" } else { "ship.create.ghInstall" })),
            (_, Some(RemoteKind::Gitlab)) => say("gitlab"),
            (Via::Browser, _) => say("other"),
            _ => say("none"),
        }
    }

    fn base_row(&mut self, d: &Data, page: &CreatePage, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.busy();
        let f = self.stops.get("into", !self.busy(), cx);
        let pop = div()
            .id("into")
            .role(Role::ComboBox)
            .aria_label(t("ship.field.into"))
            .track_focus(&f)
            .flex()
            .items_center()
            .gap(u(6.4))
            .h(u(28.0))
            .pl(u(10.0))
            .pr(u(8.0))
            .rounded(u(6.4))
            .border_1()
            .border_color(hand::rim(0.38))
            .bg(hand::well(0.34))
            .text_color(c("hi"))
            .font_family(mono())
            .line_height(line::normal(&mono(), 13.0))
            .focus_visible(|s| s.shadow(focus_ring()))
            .when(hand::own(), |d| d.h(u(26.0)).text_size(u(12.0)).text_color(c("violet")).border_color(transparent_black()).as_key())
            .child(art(BRANCH, hand::either(12.8, 16.0), c(hand::either("accent-soft", "violet"))))
            .child(d.nm(&self.into))
            .child(art(DOWN, 10.0, c("txt3")));
        let pop = with_tip(pop, &t("ship.field.intoTip")).map(|x| {
            if busy {
                return x.opacity(0.7);
            }
            x.cursor(shape::pointer()).hover(|s| if hand::own() { s.as_key_over() } else { s.border_color(c("accent-soft")) }).on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_into(window, cx);
            }))
        });
        let menu = self.menu.then(|| deferred(self.into_menu(d, page, cx)).with_priority(3));
        div().flex().items_center().gap(u(10.0)).mt(u(16.0)).child(label(t("ship.field.into"))).child(div().relative().flex_none().child(pop).children(menu)).child(self.stat(d, window, cx)).into_any_element()
    }

    /// The remote's branches under that button.
    fn into_menu(&self, d: &Data, page: &CreatePage, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let rows = page.into.iter().zip(&self.rows).enumerate().map(|(i, (name, focus))| {
            let on = *name == self.into;
            let lit = |s: StyleRefinement| s.bg(hand::touch(0.16)).text_color(c("hi"));
            div()
                .id(("into", i))
                .role(Role::ListBoxOption)
                .aria_selected(on)
                .track_focus(focus)
                .flex()
                .flex_none()
                .items_center()
                .gap(u(8.0))
                .h(u(28.0))
                .px(u(8.0))
                .rounded(u(4.8))
                .cursor(shape::pointer())
                .text_color(if on { c("hi") } else { c("txt") })
                .when(on, |x| x.font_weight(FontWeight::SEMIBOLD))
                .hover(lit)
                .focus_visible(lit)
                .when(on && hand::own(), |x| x.as_picked())
                .child(art(BRANCH, hand::either(12.0, 16.0), c(hand::either("accent-soft", "violet"))))
                .child(d.nm(name))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.pick_into(i, window, cx);
                }))
        });
        let ground = gradient::ground(170.0, &[(ca("glass-top", 0.97), 0.0), (ca("surface", 0.98), 0.55), (ca("bg", 0.98), 1.0)], u(7.0));
        div()
            .id("into-menu")
            .role(Role::ListBox)
            .aria_label(t("ship.field.into"))
            .occlude()
            .absolute()
            .left_0()
            .top(u(32.0))
            .min_w(u(192.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(hand::rim(0.42))
            .as_float()
            .when(!hand::own(), |d| d.shadow(vec![BoxShadow { color: black().opacity(0.5), offset: point(px(0.0), cpx(12.0)), blur_radius: cpx(32.0), spread_radius: px(0.0), inset: false }]))
            .font_family(mono())
            .line_height(line::normal(&mono(), 13.0))
            .whitespace_nowrap()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = false;
                cx.notify();
            }))
            .when(!hand::own(), |d| d.child(ground))
            .child(div().id("into-list").flex().flex_col().max_h(u(190.0)).overflow_y_scroll().p(u(4.0)).children(rows))
    }

    fn open_into(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = !self.menu;
        let all = self.data.as_ref().and_then(|d| d.create.as_ref()).map(|c| c.into.clone()).unwrap_or_default();
        self.rows = all.iter().map(|_| cx.focus_handle()).collect();
        let now = all.iter().position(|b| *b == self.into).unwrap_or(0);
        if let Some(row) = self.rows.get(now).filter(|_| self.menu) {
            window.focus(row, cx);
        }
        cx.notify();
    }

    pub(super) fn pick_into(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.data.as_ref().and_then(|d| d.create.as_ref()?.into.get(i).cloned());
        self.into = picked.unwrap_or_else(|| std::mem::take(&mut self.into));
        self.leave_into(window, cx);
    }

    /// Its menu goes, and the keyboard is back on its button.
    pub(super) fn leave_into(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = false;
        window.focus(&self.stops.find("into", cx), cx);
        cx.notify();
    }
}
