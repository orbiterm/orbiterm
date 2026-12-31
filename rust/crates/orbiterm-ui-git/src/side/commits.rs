//! The history graph under the changes: its header, its rows and the branches they name.
use super::*;
use crate::graph;
use orbiterm_git::history::{self, RefIcon, RowKind};

impl SourceControl {
    /// The header's buttons that fit, in the order they are shown: push goes first, then pull, fetch, the target.
    fn fits(&self, window: &Window, pickers: &[&str]) -> usize {
        let scale = f32::from(window.rem_size()) / orbiterm_ui::TEXT;
        let wide = |s: &str, size: f32, weight: FontWeight| {
            let font = window.text_system().resolve_font(&Font { weight, ..window.text_style().font() });
            s.chars().map(|ch| f32::from(window.text_system().layout_width(font, px(size * scale), ch))).sum::<f32>() / scale
        };
        let picker = |p: &&str| 26.0 + wide(p, 11.0, FontWeight::NORMAL).min(96.0);
        // The borders, the paddings and the chevron; the title; the pickers; the two buttons that always show.
        let taken = 2.0 + 16.0 + 20.0 + wide(&t("git.graph"), 12.0, FontWeight::SEMIBOLD) + pickers.iter().map(picker).sum::<f32>() + 2.0 * 24.0 - 4.0;
        ((self.side_w + 2.0 - taken) / 24.0).clamp(0.0, 4.0) as usize
    }

    /// The header's buttons: which repository, which branches, what is done with it.
    fn graph_buttons(&self, repo: Option<&str>, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let refs = t(if self.graph_all { "git.all" } else { "git.auto" });
        let many = self.repos.len() > 1;
        let picker = |id: &'static str, icon: &str, label: String, text: String| {
            bare(id, label)
                .p(u(2.0))
                .flex_shrink_1()
                .min_w(u(20.0))
                .child(hot(ci(icon, if hand::own() { c("sky") } else { look::icon_color() })))
                .child(one_line(text).ml(u(2.0)).max_w(u(96.0)).text_size(u(11.0)).text_color(c(hand::either("txt", "sky"))))
        };
        let shown = self.fits(window, &if many { vec![repo.unwrap_or(""), refs.as_str()] } else { vec![refs.as_str()] });
        let mut buttons = vec![];
        if many {
            buttons.push(
                picker("graph-repo", "repo", t("git.repository"), repo.unwrap_or_default().to_owned())
                    .act_menu(cx, |this, at, window, cx| {
                        let items = this
                            .repos
                            .iter()
                            .map(|r| {
                                let root = r.root.clone();
                                Self::item(cx, r.name.clone(), move |this, window, cx| this.use_repo(&root, window, cx))
                            })
                            .collect();
                        this.open_menu(items, at, window, cx);
                    })
                    .into_any_element(),
            );
        }
        buttons.push(
            picker("graph-refs", "git-branch", t("git.historyRef"), refs)
                .act_menu(cx, |this, at, window, cx| {
                    let pick = |key: &str, all: bool| {
                        Self::item(cx, t(key), move |this, window, cx| {
                            this.graph_all = all;
                            this.load_graph(false, window, cx);
                        })
                    };
                    let items = vec![pick("git.auto", false), pick("git.menu.allBranches", true)];
                    this.open_menu(items, at, window, cx);
                })
                .into_any_element(),
        );
        for (icon, key, what) in [("target", "git.goCurrent", ""), ("git-fetch", "git.fetch", "fetch"), ("repo-pull", "git.pull", "pull"), ("repo-push", "git.push", "push")].into_iter().take(shown) {
            buttons.push(
                al(key, icon, t(key))
                    .p(u(2.0))
                    .act(cx, move |this, _, window, cx| {
                        if what.is_empty() {
                            this.go_current(window, cx);
                        } else if let Some(r) = this.graph_root.clone() {
                            this.network(&r, what, window, cx);
                        }
                    })
                    .into_any_element(),
            );
        }
        buttons.push(al("graph-refresh", "refresh", t("git.refresh")).p(u(2.0)).act(cx, |this, _, window, cx| this.load_graph(false, window, cx)).into_any_element());
        buttons.push(
            al("graph-menu", "ellipsis", t("git.moreActions"))
                .p(u(2.0))
                .act_menu(cx, |this, at, window, cx| {
                    let Some(root) = this.graph_root.clone() else { return };
                    let items = vec![
                        Self::net_item(&root, "fetch", cx),
                        Self::net_item(&root, "pull", cx),
                        Self::net_item(&root, "push", cx),
                        Item::Separator,
                        Self::item(cx, t("git.refresh"), |this, window, cx| this.load_graph(false, window, cx)),
                    ];
                    this.open_menu(items, at, window, cx);
                })
                .into_any_element(),
        );
        buttons
    }

    pub(super) fn graph_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let repo = self.graph_root.as_ref().and_then(|r| self.repos.iter().find(|x| &x.root == r)).map(|r| r.name.clone());
        let buttons = self.graph_buttons(repo.as_deref(), window, cx);
        let shut = self.pane_shut[1];
        let body = if !self.graph.rows.is_empty() {
            uniform_list("graph", self.lines.len(), cx.processor(|this, range: std::ops::Range<usize>, window, cx| range.map(|i| this.graph_item(i, window, cx)).collect::<Vec<_>>()))
                .track_scroll(&self.graph_scroll)
                .scroll_bar(orbiterm_ui::scroll::NONE)
                .size_full()
                .into_any_element()
        } else if repo.is_none() && self.loaded {
            welcome(t("git.noRepo"))
        } else {
            div().into_any_element()
        };
        let sash = (!shut && !self.pane_shut[0]).then(|| {
            div()
                .id("sash-h")
                .absolute()
                .top(cpx(-2.0))
                .left_0()
                .right_0()
                .h(cpx(4.0))
                .cursor_row_resize()
                .when(self.drag == Some(Drag::Graph), |d| d.bg(look::focus()))
                .transition(orbiterm_ui::motion::ms(100).after(Duration::from_millis(300)).coming())
                .hover(|s| s.bg(look::focus()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.drag = Some(Drag::Graph);
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
        });
        div()
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .map(|d| match (shut, self.pane_shut[0]) {
                (true, _) => d.flex_none(),
                (_, true) => d.flex_1(),
                _ if self.graph_h > 0.0 => d.flex_none().h(u(self.graph_h)).max_h(relative(0.9)),
                _ => d.flex_none().h(relative(0.4)),
            })
            .child(self.pane_header(1, t("git.graph"), None, buttons, cx))
            .when(!shut, |d| {
                d.child(
                    div()
                        .id("graph-list")
                        .track_focus(&self.lists[1])
                        .on_key_down(cx.listener(|this, ev, window, cx| {
                            if this.lists[1].is_focused(window) {
                                this.list_key(true, ev, window, cx);
                            }
                        }))
                        .flex_1()
                        .min_h_0()
                        .px(u(4.0))
                        .child(body),
                )
            })
            .children(sash)
    }

    fn go_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.graph.rows.iter().position(|r| r.kind == RowKind::Head) else { return };
        let Some(at) = self.lines.iter().position(|l| matches!(l, GLine::Commit(x) if *x == i)) else { return };
        self.sel = self.line_key(at);
        self.graph_scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        window.focus(&self.lists[1], cx);
        cx.notify();
    }

    fn graph_item(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.lines.get(i).copied() else { return div().into_any_element() };
        let selected = self.sel.is_some() && self.line_key(i) == self.sel;
        let row = tree_row(("c", i), selected, self.lists[1].is_focused(window), 1).pl(px(0.0)).on_click(cx.listener(move |this, _, window, cx| this.click(true, i, window, cx))).on_hover(cx.listener(move |this, on: &bool, _, cx| {
            if *on || this.over_line == Some(i) {
                this.over_line = on.then_some(i);
                cx.notify();
            }
        }));
        // The lanes that go on beside a row that has no node of its own.
        let lanes = |ri: usize, own: bool| {
            let r = &self.graph.rows[ri];
            let (lanes, own) = (r.output.clone(), own.then(|| r.lane()));
            let w = graph::W_LANES * (lanes.len() as f32 + 1.0);
            canvas(|_, _, _| (), move |b, _, window, _| graph::paint_lanes(window, b, &lanes, own)).flex_none().w(u(w)).h(u(ROW))
        };
        match line {
            GLine::Commit(ri) => {
                let r = &self.graph.rows[ri];
                let item = &r.item;
                let tip_text = if matches!(r.kind, RowKind::Incoming | RowKind::Outgoing) {
                    item.subject.clone()
                } else {
                    let when = history::parse_iso_ms(&item.date).map(|ms| format!(" ({})", fmt::stamp(ms))).unwrap_or_default();
                    format!("{}, {}{when}\n\n{}\n\n{}", item.author, history::ago_short(&item.date), item.subject, &item.id[..item.id.len().min(7)])
                };
                let (draw, open, over) = (r.clone(), self.opened.contains_key(&item.id), self.over_line == Some(i));
                let badges: Vec<Div> = history::badges(&item.references).into_iter().map(|b| {
                    let label = div().flex().items_center();
                    if hand::own() {
                        let color = look::lane(b.color);
                        let count = (b.count > 1).then(|| div().child(b.count.to_string()));
                        return label.gap(u(2.0)).px(u(1.0)).text_color(color).font_weight(FontWeight::BOLD).children(count).child(ref_icon(b.icon, color)).children(b.name.map(|n| one_line(n).max_w(u(104.0))));
                    }
                    label
                        .h(u(18.0))
                        .rounded(u(10.0))
                        .bg(look::lane(b.color))
                        .text_color(c("ink"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(u(12.0))
                        .line_height(u(18.0))
                        .when(b.count > 1, |d| d.child(div().pl(u(4.0)).child(b.count.to_string())))
                        .child(ref_icon(b.icon, c("ink")))
                        .children(b.name.map(|n| one_line(n).max_w(u(104.0)).pr(u(4.0))))
                }).collect();
                row.tooltip(tip(tip_text))
                    .pr(u(4.0))
                    .child(canvas(|_, _, _| (), move |b, _, window, _| graph::paint_row(window, b, &draw, open, over)).flex_none().w(u(graph::width(r))).h(u(ROW)))
                    // Main centres the line of the two sizes, which is higher than the row by what the smaller one stands lower.
                    .child(name_and(item.subject.clone(), item.author.clone(), false, selected).relative().top(if hand::own() { px(0.0) } else { -lower(window) / 2.0 }).when(r.kind == RowKind::Head, |d| d.font_weight(FontWeight::SEMIBOLD).when(hand::own(), |d| d.text_color(hand::on()))))
                    .when(!badges.is_empty(), |d| d.child(div().flex().flex_none().gap(u(4.0)).ml(u(4.0)).children(badges)))
                    .into_any_element()
            }
            GLine::File(ri, fi) => {
                let Some(files) = self.opened.get(&self.graph.rows[ri].item.id).and_then(|o| o.as_ref()) else { return div().into_any_element() };
                let Some(f) = files.get(fi) else { return div().into_any_element() };
                row.tooltip(tip(f.path.clone()))
                    .pr(u(4.0))
                    .child(lanes(ri, true))
                    .child(picture(&f.path, fi + 1 == files.len()))
                    .child(name_and(actions::basename(&f.path), actions::dirname(&f.path), false, selected))
                    .child(letter(&f.status))
                    .into_any_element()
            }
            GLine::More => row.child(lanes(self.graph.rows.len() - 1, false)).child(one_line(t("git.loadMore")).when(hand::own(), |d| d.text_color(c("sky")))).into_any_element(),
        }
    }
}

fn ref_icon(icon: RefIcon, color: Hsla) -> Div {
    let name = match icon {
        RefIcon::Tag => "tag",
        RefIcon::Branch => return ci_sized("git-branch", 12.0, color).m(u(hand::either(3.0, 0.0))),
        RefIcon::Remote => "cloud",
        RefIcon::Target => "target",
    };
    ci(name, color).m(u(hand::either(1.0, 0.0)))
}
