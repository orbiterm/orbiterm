//! The sheet with every comment.
use super::*;

pub(super) struct AllSheet {
    pub(super) owner: Entity<Comments>,
    pub(super) id: String,
    pub(super) color: Hsla,
    pub(super) page: i64,
    pub(super) total: i64,
    pub(super) list: Vec<Comment>,
    pub(super) fetching: bool,
    pub(super) err: bool,
    pub(super) focus: FocusHandle,
    pub(super) scroll: ScrollHandle,
    pub(super) _subs: [Subscription; 2],
}

impl Focusable for AllSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AllSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = self.owner.read(cx);
        let (revealed, flag, filter) = (owner.revealed.clone(), owner.flag_in("all"), owner.mine.read(cx).filter());
        let doing = Doing { owner: self.owner.downgrade() };
        let rows: Vec<AnyElement> = self.list.iter().enumerate().map(|(i, cm)| item(cm, "all", i == 0, filter, &revealed, &doing, self.color, cx)).collect();
        let note = (rows.is_empty() && !self.fetching).then(|| t(if self.err { "comments.loadFailed" } else { "comments.empty" }));
        let this = cx.weak_entity();
        let pager = pager(self.page, self.total, PAGE as usize, "cma", move |target, _, cx| {
            let _ = this.update(cx, |me, cx| {
                me.scroll.set_offset(Point::default());
                me.fetch(target, cx);
            });
        });
        div()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .w(p(720.0))
            .max_w_full()
            .max_h_full()
            .rounded(p(8.0))
            .border_1()
            .border_color(hand::rim(0.5))
            .bg(c("panel"))
            .shadow_lg()
            .as_sheet(orbiterm_ui::line())
            .font_family(common::sans())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(p(16.0))
                    .px(p(20.0))
                    .py(p(12.0))
                    .map(|d| if hand::own() { d.relative().child(hand::dashes().absolute().bottom_0().left_0().right_0()) } else { d.border_b_1().border_color(hand::rim(0.2)) })
                    .child(crate::stats::heading(tp("comments.allTitle", &[("count", &self.total.to_string())]), None))
                    .child(small("cm-close", t("comments.close"), true).on_click(|_, window, cx| layer::close_sheet(window, cx))),
            )
            .child(
                div()
                    .id("cm-all-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .gap(p(14.0))
                    .px(p(20.0))
                    .pt(p(14.0))
                    .pb(p(16.0))
                    .when(self.fetching, |d| d.opacity(0.55))
                    .child(div().flex().flex_col().flex_none().children(rows))
                    .children(note.map(|n| div().text_color(c("dim")).text_size(p(13.0)).line_height(p(18.0)).child(n)))
                    .children(pager.map(|d| d.flex_none())),
            )
            .children(flag)
    }
}

impl AllSheet {
    pub(super) fn new(owner: Entity<Comments>, id: String, color: Hsla, total: i64, cx: &mut Context<Self>) -> Self {
        let subs = [
            // An uncovered spoiler and the report's menu are the box's.
            cx.observe(&owner, |_, _, cx| cx.notify()),
            cx.subscribe(&owner, |me: &mut Self, _, ev: &CommentsEvent, cx| match ev {
                CommentsEvent::Gone(cid) => {
                    me.list.retain(|c| c.id != *cid);
                    cx.notify();
                }
                CommentsEvent::New => me.fetch(me.page, cx),
                CommentsEvent::OpenProfile(_) => {}
            }),
        ];
        let mut me = AllSheet { owner, id, color, page: 1, total, list: Vec::new(), fetching: false, err: false, focus: cx.focus_handle(), scroll: ScrollHandle::new(), _subs: subs };
        me.fetch(1, cx);
        me
    }

    pub(super) fn fetch(&mut self, page: i64, cx: &mut Context<Self>) {
        self.page = page;
        self.fetching = true;
        self.err = false;
        let id = self.id.clone();
        let task = online::ask(cx, move |cl| read_page(cl, &id, PAGE, page));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                me.fetching = false;
                match r {
                    Ok((page, got)) => (me.page, me.total, me.list) = (page, got.total, got.comments),
                    Err(_) => {
                        me.err = true;
                        layer::toast_error(t("comments.err.offline"), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
