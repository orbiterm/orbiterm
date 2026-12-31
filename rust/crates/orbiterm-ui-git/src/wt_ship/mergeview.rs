//! The merge page, the conflict page and the PR page.
use super::*;

impl ShipSheet {
    pub(super) fn merge_view(&mut self, d: &Data, window: &Window, cx: &mut Context<Self>) -> (Vec<AnyElement>, AnyElement) {
        let s = &d.s;
        let empty = MergePage { conflicts: vec![], blocked: vec![], in_middle: false, problem: None, changed: None, new_commits: 0, commits: vec![] };
        let m = d.merge.as_ref().unwrap_or(&empty);
        let (base, branch_name) = (d.nm(&s.base), d.nm(&s.branch));
        let mut body = vec![head(MERGE, self.title(d), Some(sub(&d.nm(&d.repo), "\u{00b7}", &[&branch_name, &base]))).into_any_element()];
        if let Phase::Merged { commits } = &self.phase {
            body.push(self.merged(d, *commits, cx));
            return (body, self.done_foot(cx));
        }
        body.push(div().flex().items_center().gap(u(10.0)).child(label(t("ship.merge.whatGoesIn")).flex_shrink(1.0)).child(self.stat(d, window, cx)).into_any_element());
        body.push(commits(d, m, window));
        if s.dirty > 0 {
            body.push(label(tp("ship.merge.msgLabel", &[("count", &s.dirty.to_string())])).mt(u(16.0)).mb(u(6.0)).into_any_element());
            body.push(self.line_field(window, cx));
        }
        if self.busy() {
            body.push(self.steps_view(d, cx));
            let foot = foot().child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(t("ship.merge.btn"), "ship.merge.merging", Btn::Go, cx));
            return (body, foot.into_any_element());
        }
        if !self.conflicts.is_empty() {
            let files = list(&self.conflicts.iter().map(|f| d.file(f)).collect::<Vec<_>>(), 6);
            let words = tp("ship.conflict.wordsMerge", &[("base", &base), ("files", &files)]);
            let foot = self.conflict_view(d, &base, words, &mut body, cx);
            return (body, foot);
        }
        body.extend(self.fail_view(d));
        let there = d.there();
        let mut blocked = false;
        match &m.problem {
            Some(p) if p == "nobase" => body.push(call(true, INFO, rich("ship.merge.noBase", &[("base", &base), ("here", &here())], c("hi")))),
            Some(p) => body.push(call_said(INFO, &t("ship.merge.cantCheck"), &t("ship.nothingChanged"), d.words(p))),
            None if m.in_middle => body.push(call(true, INFO, rich("ship.merge.inMiddle", &[("there", &there)], c("hi")))),
            None if !m.blocked.is_empty() => {
                blocked = true;
                let files = list(&m.blocked.iter().map(|f| d.file(f)).collect::<Vec<_>>(), 3);
                body.push(call(true, INFO, rich("ship.merge.blocked", &[("there", &there), ("files", &files)], c("hi"))));
            }
            None => {
                let n = if m.new_commits > 0 { m.new_commits } else { s.ahead };
                let mut rows = vec![note_marked(mark_ok(), c("txt3"), rich("ship.merge.noConflicts", &[("base", &base), ("branch", &branch_name), ("commits", &pl(n as usize, "commit"))], c("txt2")))];
                if !d.base_live.is_empty() {
                    let values = [("count", d.base_live.len().to_string()), ("names", list(&d.base_live, 3)), ("there", there.clone()), ("files", pl(m.changed.unwrap_or(0), "file"))];
                    rows.push(note_warn(rich("ship.merge.baseLive", &values.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>(), c("amber"))));
                }
                rows.push(note(INFO, tp("ship.merge.nothingPushed", &[("base", &base), ("here", &here())])));
                body.push(notes(rows));
            }
        }
        let mut foot = foot();
        if blocked {
            let root = s.base_folder.clone().unwrap_or_else(|| self.top.clone());
            foot = foot.child(self.left_btn("scm", None, t("ship.merge.openScm"), cx, move |this, window, cx| this.show_changes(root.clone(), window, cx)));
        }
        let text = t(if self.fail.is_some() { "ship.tryAgain" } else { "ship.merge.btn" });
        let foot = foot.child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(text, "ship.merge.merging", Btn::Go, cx));
        (body, foot.into_any_element())
    }

    /// It is in; what of it isn't pushed can be from here.
    fn merged(&mut self, d: &Data, commits: u32, cx: &mut Context<Self>) -> AnyElement {
        let (base, branch) = (d.nm(&d.s.base), d.nm(&d.s.branch));
        let has = tp("ship.merge.has", &[("base", &base), ("count", &commits.to_string())]);
        let after = match (&d.s.remote, self.pushed) {
            (None, _) => tp("ship.merge.stays", &[("here", &here())]),
            (_, true) => tp("ship.merge.isPushed", &[("base", &base)]),
            _ => t("ship.merge.notPushed"),
        };
        let push = (d.s.remote.is_some() && !self.pushed).then(|| {
            let f = self.stops.get("push-base", true, cx);
            link("push-base", tp("ship.merge.pushBase", &[("base", &base)]), &f).on_click(Self::press(cx, Self::push_base))
        });
        let line = div().flex().flex_wrap().child(format!("{has} {after}\u{00a0}")).children(push);
        done(tp("ship.merge.isIn", &[("branch", &branch), ("base", &base)]), vec![line.into_any_element()], cx)
    }

    /// After a merge: Done, or on to the Delete sheet.
    pub(super) fn done_foot(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let f = self.stops.get("go", true, cx);
        let next = btn("go", Btn::Go, None, t("ship.deleteWorktree"), &f, false).child(enter_key()).on_click(Self::press(cx, |this, window, cx| this.load(ShipKind::Delete, None, window, cx)));
        foot().child(self.cancel_btn("ship.done", cx)).child(next).into_any_element()
    }

    /// Both sides changed the same lines: which files, and who fixes it. `words` is what the user reads (in their language).
    pub(super) fn conflict_view(&mut self, d: &Data, into: &str, words: String, body: &mut Vec<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let pr = self.kind == ShipKind::PrMerge;
        let prompt = self.conflict().unwrap_or_default();
        let n = self.conflicts.len();
        let what = if n > 0 { tp("ship.conflict.whatFiles", &[("into", into), ("count", &n.to_string())]) } else { tp("ship.conflict.what", &[("into", into)]) };
        let files: Vec<String> = self.conflicts.iter().map(|f| d.nm(f)).collect();
        let cant = if pr { String::new() } else { t("ship.conflict.cant") };
        body.push(call(true, INFO, div().child(titled(&what, &cant)).child(names(&files, 6, ca("red", 0.35), c("hi"), c("red-soft")).mt(u(6.0)))));
        let branch = d.nm(&d.s.branch);
        body.push(notes(vec![note(
            CHAT,
            match &d.ai {
                Some(ai) => rich("ship.conflict.ai", &[("ai", &ai.name), ("branch", &branch), ("words", &words)], c("txt2")).then(&t(if pr { "ship.conflict.prUpdates" } else { "ship.conflict.mergeAgain" })),
                None => rich("ship.conflict.noAi", &[("branch", &branch), ("prompt", &d.words(&prompt))], c("txt2")),
            },
        )]));
        if let Some(why) = &self.unsent {
            body.push(call_said(INFO, why, &t("ship.conflict.nothingTyped"), String::new()));
        }
        let mut foot = foot();
        foot = if pr {
            foot.child(self.left_btn("open-pr", Some(OUT), t("ship.openOnGitHub"), cx, |this, _, cx| this.open_pr(cx)))
        } else {
            foot.child(self.left_btn("copy", None, t("ship.conflict.copy"), cx, move |this, _, cx| this.copy(prompt.clone(), cx)))
        };
        let text = d.ai.as_ref().map_or_else(|| t("ship.conflict.copy"), |ai| tp("ship.conflict.askFix", &[("ai", &ai.name)]));
        foot.child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(text, "", Btn::Go, cx)).into_any_element()
    }

    pub(super) fn pr_view(&mut self, d: &Data, cx: &mut Context<Self>) -> (Vec<AnyElement>, AnyElement) {
        let Some(pr) = &d.s.pr else {
            let body = vec![head(MERGE, self.title(d), None).mb(u(4.0)).into_any_element(), call(true, INFO, rich("ship.pr.none", &[], c("hi")))];
            return (body, foot().child(self.cancel_btn("ship.close", cx)).into_any_element());
        };
        let (base, branch_name) = (d.nm(&d.pr_base()), d.nm(&d.s.branch));
        let title = if pr.title.is_empty() { d.title.clone() } else { d.nm(&pr.title) };
        let under = Line(vec![Piece { text: format!("{title} \u{00b7} {} ", t("ship.intoLower")), ..Piece::default() }, branch(&base)]);
        let mut body = vec![head(MERGE, self.title(d), Some(under)).into_any_element()];
        if let Phase::PrMerged { queued } = &self.phase {
            let line = if *queued { t("ship.pr.queuedNote") } else { tp("ship.pr.mergedNote", &[("base", &base), ("branch", &branch_name)]) };
            let title = tp(if *queued { "ship.pr.queued" } else { "ship.pr.merged" }, &[("number", &pr.number.to_string())]);
            body.push(done(title, vec![line.into_any_element()], cx));
            return (body, self.done_foot(cx));
        }
        body.push(self.pr_rows(d, pr, &base, cx));
        if self.busy() {
            body.push(self.steps_view(d, cx));
            let foot = foot().child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(t("ship.pr.btn"), "ship.merge.merging", Btn::Go, cx));
            return (body, foot.into_any_element());
        }
        body.extend(self.fail_view(d));
        if pr.mergeable == "CONFLICTING" {
            let words = tp("ship.conflict.wordsPr", &[("into", &base)]);
            let foot = self.conflict_view(d, &base, words, &mut body, cx);
            return (body, foot);
        }
        let how = match d.prmerge.as_ref().map(|m| m.method.as_str()) {
            Some("squash") => "ship.pr.howSquash",
            Some("rebase") => "ship.pr.howRebase",
            _ => "ship.pr.howMerge",
        };
        let mut rows = vec![];
        if pr.checks.kind == ChecksKind::Fail {
            rows.push(note_warn(rich("ship.pr.checkFailedWarn", &[], c("amber"))));
        }
        rows.push(note(INFO, tp(how, &[("base", &base)])));
        body.push(notes(rows));
        if let Some(why) = &self.unsent {
            body.push(call_said(INFO, why, &t("ship.conflict.nothingTyped"), String::new()));
        }
        let text = t(if self.fail.is_some() { "ship.tryAgain" } else { "ship.pr.btn" });
        let foot = foot().child(self.left_btn("open-pr", Some(OUT), t("ship.openOnGitHub"), cx, |this, _, cx| this.open_pr(cx))).child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(text, "ship.merge.merging", Btn::Go, cx));
        (body, foot.into_any_element())
    }

    /// Its checks, its review, and whether it can go in.
    fn pr_rows(&mut self, d: &Data, pr: &ship::Pr, base: &str, cx: &mut Context<Self>) -> AnyElement {
        let small = |text: String| div().text_size(u(12.0)).text_color(c("txt3")).child(text);
        let line = |mark: Div| div().flex().flex_1().flex_wrap().items_center().min_w_0().gap_x(u(8.0)).gap_y(u(4.0)).child(mark);
        let by = if pr.review_by.is_empty() || d.mask.is_some() { String::new() } else { format!(" {}", tp("ship.pr.reviewBy", &[("name", &pr.review_by)])) };
        let review = match pr.review.as_str() {
            "APPROVED" => line(mark_ok()).child(format!("{}{by}", t("ship.pr.approved"))),
            "CHANGES_REQUESTED" => line(mark_bad()).child(format!("{}{by}", t("ship.pr.changesRequested"))),
            r => line(mark_none()).child(t("ship.pr.noReview")).child(small(format!("\u{00b7} {}", t(if r == "REVIEW_REQUIRED" { "ship.pr.reviewNeeded" } else { "ship.pr.reviewNotRequired" })))),
        };
        let conflicts = match pr.mergeable.as_str() {
            "CONFLICTING" => line(mark_bad()).child(tp("ship.conflict.what", &[("into", base)])),
            "MERGEABLE" => line(mark_ok()).child(t("ship.pr.none2")),
            _ => line(ring("conflicts", c("amber"), cx)).child(t("ship.pr.stillChecking")),
        };
        let rows = [("ship.pr.rowChecks", self.pr_checks(d, pr, line, cx)), ("ship.pr.rowReview", review), ("ship.pr.rowConflicts", conflicts)];
        let rows = rows.map(|(key, value)| div().flex().gap(u(12.0)).child(div().flex_none().w(u(84.0)).text_size(u(12.0)).map(|d| if hand::own() { d.text_color(c("amber")) } else { d.text_color(c("txt3")).font_weight(FontWeight::SEMIBOLD) }).child(t(key))).child(value));
        if hand::own() {
            return sheet_own::said(orbiterm_ui::line()).flex().flex_col().gap(u(8.0)).text_size(u(12.0)).children(rows).into_any_element();
        }
        div().flex().flex_col().gap(u(8.0)).px(u(14.0)).py(u(12.0)).rounded(u(8.0)).border_1().border_color(hand::rim(0.18)).bg(hand::well(0.22)).line_height(u(24.8)).children(rows).into_any_element()
    }

    fn pr_checks(&mut self, d: &Data, pr: &ship::Pr, line: impl Fn(Div) -> Div, cx: &mut Context<Self>) -> Div {
        let small = |text: String| div().text_size(u(12.0)).text_color(c("txt3")).child(text);
        let count = |key: &str, n: usize| tp(key, &[("count", &n.to_string())]);
        let ck = &pr.checks;
        let passed = count("ship.pr.checksPassed", ck.passed.len());
        let some_passed = !ck.passed.is_empty();
        match ck.kind {
            ChecksKind::Fail => {
                let failed = rich_of(format!("{} <b>{}</b>", plain(&count("ship.pr.checksFailed", ck.failed.len())), plain(&list(&ck.failed, 2))));
                let line = line(mark_bad()).child(failed).when(some_passed, |x| x.child(small(format!("\u{00b7} {passed} \u{00b7}"))));
                let Some(ai) = &d.ai else { return line };
                let (name, n, busy) = (ck.failed.first().cloned(), pr.number, self.busy());
                let f = self.stops.get("ask-check", true, cx);
                let ask = link("ask-check", tp("ship.pr.askFixIt", &[("ai", &ai.name)]), &f);
                line.child(ask.when(!busy, |x| x.on_click(Self::press(cx, move |this, window, cx| this.ask(ship_sheet::failed_check_prompt(name.as_deref(), n), window, cx)))))
            }
            ChecksKind::Run => line(ring("checks", c("amber"), cx)).child(count("ship.pr.checksRunning", ck.running.len())).when(some_passed, |x| x.child(small(format!("\u{00b7} {passed}")))),
            ChecksKind::Pass => line(mark_ok()).child(passed).child(small(list(&ck.passed, 3))),
            ChecksKind::None => line(mark_none()).child(t("ship.pr.noChecks")),
        }
    }
}

/// The commits that go in, five at most, and what isn't committed yet.
fn commits(d: &Data, m: &MergePage, window: &Window) -> AnyElement {
    let tall = line::normal(&mono(), 11.0);
    let down = lower((&shape::sans(), 13.0, high(13.0, 1.45)), (&mono(), 11.0, tall), window);
    let row = |text: String, hash: String, new: bool| {
        // Its bottom stands on the text's base line. A `::before` has its frame around its size.
        let dot = match hand::own() {
            true => sheet_own::commit(new),
            false => div().flex_none().mt(u(3.8)).size(u(9.4)).rounded_full().border(cpx(1.5)).border_color(c("accent-soft")).when(new, |x| x.border_dashed()),
        };
        div()
            .flex()
            .items_start()
            .gap(u(8.0))
            .min_w_0()
            .text_color(if new { c("txt3") } else { c("txt") })
            .when(new, |x| x.italic())
            .child(dot)
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text))
            .child(div().flex_none().mt(down).not_italic().text_color(c(hand::either("dim", "orange"))).font_family(mono()).text_size(u(11.0)).line_height(tall).child(hash))
    };
    let more = m.commits.len().saturating_sub(5);
    div()
        .flex()
        .flex_col()
        .gap(u(4.0))
        .mt(u(8.0))
        .px(u(12.0))
        .py(u(8.0))
        .rounded(u(8.0))
        .border_1()
        .border_color(hand::rim(0.18))
        .bg(hand::well(0.22))
        .when(hand::own(), |d| d.border_color(orbiterm_ui::line()).as_field().px(u(if hand::blocks() { 10.0 } else { 2.0 })).text_size(u(12.0)))
        .children(m.commits.iter().take(5).map(|(hash, subject)| row(d.nm(subject), hash.clone(), false)))
        .when(more > 0, |x| x.child(div().pl(u(17.4)).text_color(c("dim")).child(tp("ship.andMoreBare", &[("count", &more.to_string())]))))
        .when(d.s.dirty > 0, |x| x.child(row(tp("ship.merge.notCommitted", &[("count", &d.s.dirty.to_string())]), t("ship.merge.new"), true)))
        .into_any_element()
}
