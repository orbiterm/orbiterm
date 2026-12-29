//! The delete page and its branch box.
use super::*;

impl ShipSheet {
    pub(super) fn delete_view(&mut self, d: &Data, cx: &mut Context<Self>) -> (Vec<AnyElement>, AnyElement) {
        let s = &d.s;
        let Some((st, page)) = d.delete_state(self.also_branch) else { return (vec![], div().into_any_element()) };
        let (branch_name, base, trash) = (d.nm(&s.branch), d.nm(&s.base), trash_name());
        let why = match (s.pr.as_ref().filter(|p| p.state == "MERGED"), page.safe_reason.as_str()) {
            (None, "base") => tp("ship.del.whyBase", &[("base", &base)]),
            _ => ship_sheet::delete_why(s, page),
        };
        let mut body = vec![head(TRASH, tp("ship.del.title", &[("branch", &branch_name)]), sub(&d.nm(&d.folder), &format!("\u{00b7} {why}"), vec![]))];
        let mut rows = vec![if s.gone { note(TRASH, t("ship.del.folderGone")) } else { note(TRASH, rich("ship.del.folderGoes", &[("trash", &trash)], c("txt2"))) }];
        if !s.gone && s.dirty > 0 {
            rows.push(note_warn(rich("ship.del.dirty", &[("count", &s.dirty.to_string()), ("trash", &trash)], c("amber"))));
        }
        if page.safe && !s.detached {
            let key = match page.safe_reason.as_str() {
                "pr" => "ship.del.branchPr",
                "base" => "ship.del.branchBase",
                _ => "ship.del.branchOrigin",
            };
            let number = s.pr.as_ref().map(|p| p.number.to_string()).unwrap_or_default();
            rows.push(note(BRANCH, rich(key, &[("branch", &branch_name), ("number", &number), ("base", &base)], c("txt2"))));
        }
        if !d.live.is_empty() && st.working.is_none() && st.outside.is_none() {
            let mut parts: Vec<String> = st.chats.iter().map(|x| x.name.clone()).collect();
            if st.terminals > 0 {
                parts.push(pl(st.terminals, "terminal"));
            }
            let count = if parts.len() > 1 || st.terminals > 1 { "2" } else { "1" };
            rows.push(note(CHAT, rich("ship.del.live", &[("count", count), ("who", &and_list(&parts)), ("branch", &branch_name)], c("txt2"))));
        }
        body.push(div().flex().flex_col().gap(u(6.0)).children(rows).into_any_element());
        if !page.safe && !s.detached {
            body.push(self.branch_box(&branch_name, st.only_here, cx));
            if st.loses {
                body.push(call(true, WARN, rich("ship.del.loses", &[("count", &st.only_here.to_string()), ("branch", &branch_name), ("base", &base)], c("hi"))));
            }
        }
        if let Some(w) = &st.working {
            body.push(call(true, BAD, rich("ship.del.working", &[("name", &w.name), ("branch", &branch_name)], c("hi"))));
        } else if let Some(o) = &st.outside {
            body.push(call(true, BAD, rich(if o.working { "ship.del.outsideWorking" } else { "ship.del.outsideOpen" }, &[("name", &o.name), ("branch", &branch_name)], c("hi"))));
        }
        let with_code = |text: Rich, code: String| div().child(text).child(div().text_color(c("txt2")).font_family(code_font()).child(code));
        if page.orphans > 0 {
            let sha = if page.orphan_sha.is_empty() { "HEAD" } else { &page.orphan_sha };
            body.push(call(true, WARN, with_code(rich("ship.del.orphans", &[("count", &page.orphans.to_string())], c("hi")), format!("git branch <name> {sha}"))));
        }
        if let Some(inside) = page.nested.first() {
            body.push(call(true, BAD, rich("ship.del.nested", &[("path", &d.nm(inside)), ("trash", &trash)], c("hi"))));
        }
        if s.locked {
            body.push(call(true, BAD, with_code(rich("ship.del.locked", &[("branch", &branch_name)], c("hi")), format!("git worktree unlock {}", d.nm(&s.top)))));
        }
        if page.unknown {
            body.push(call_said(t("gitship.err.deleteRead.title"), t("gitship.err.deleteRead.text"), String::new()));
        }
        if self.busy() || self.fail.as_ref().is_some_and(|f| f.at.is_some()) {
            body.push(self.steps_view(d, cx));
        }
        body.extend(self.fail_view(d));
        let mut foot = foot();
        if let Some(w) = st.working.as_ref().filter(|_| !self.busy()) {
            let sid = w.id.clone();
            foot = foot.child(self.left_btn("show-chat", None, tp("ship.del.show", &[("name", &w.name)]), cx, move |_, window, cx| {
                let sid = sid.clone();
                window.defer(cx, move |window, cx| {
                    layer::close_sheet(window, cx);
                    if let Some(h) = app::host(cx) {
                        h.show_chat(&sid, window, cx);
                    }
                });
            }));
        }
        let text = t(if self.fail.as_ref().is_some_and(|f| f.at.is_some()) { "ship.tryAgain" } else if d.live.is_empty() { "ship.del.btn" } else { "ship.del.btnEnd" });
        let kind = if st.loses { Btn::Danger } else { Btn::Go };
        let foot = foot.child(self.cancel_btn("ship.cancel", cx)).child(self.go_btn(text, "ship.del.deleting", kind, cx));
        (body, foot.into_any_element())
    }

    /// "Delete branch … too": off, the branch stays and nothing is lost.
    pub(super) fn branch_box(&mut self, name: &str, only: u32, cx: &mut Context<Self>) -> AnyElement {
        let (on, busy) = (self.also_branch, self.busy());
        let f = self.stops.get("also-branch", cx);
        let text = tp("ship.del.alsoBranch", &[("branch", name)]);
        div()
            .id("also-branch")
            .flex()
            .items_start()
            .gap(u(8.0))
            .mt(u(16.0))
            .text_size(u(12.0))
            .aria_label(text.clone())
            .child(
                div()
                    .id("box")
                    .track_focus(&f)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(u(15.0))
                    .mt(u(1.0))
                    .rounded(u(4.0))
                    .border_1()
                    .border_color(if on { c("accent") } else { c("txt3") })
                    .bg(if on { c("accent") } else { black().opacity(0.34) })
                    .focus_visible(|s| s.border_color(c("accent-soft")))
                    .when(on, |x| x.child(art(CHECK, 11.0, c("ink")))),
            )
            .child(div().flex_1().min_w_0().child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(text)).when(!on, |x| x.child(div().text_color(c("txt3")).child(tp("ship.del.offHint", &[("count", &only.to_string())])))))
            .when(!busy, |x| {
                x.cursor(shape::pointer()).on_click(cx.listener(|this, _, _, cx| {
                    this.also_branch = !this.also_branch;
                    cx.notify();
                }))
            })
            .into_any_element()
    }
}
