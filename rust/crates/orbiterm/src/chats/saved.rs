//! The saved chats of the chats panel: favourites, folders and rows.

use super::cards::changes;
use super::*;

/// A sign of the list: `.sl-root svg.ic` draws them all with a line of 1.5.
pub(super) fn sign(svg_text: &'static str, size: f32, color: Hsla) -> Svg {
    if ui::glyphs::own(svg_text).is_some() {
        return ui::icon(svg_text, size, color);
    }
    let (head, rest) = svg_text.split_once("stroke-width=\"").unwrap_or((svg_text, ""));
    let drawing = rest.split_once('"').map_or_else(|| svg_text.to_owned(), |(_, tail)| format!("{head}stroke-width=\"1.5\"{tail}"));
    svg().data(drawing.as_bytes()).size(em(size)).flex_none().text_color(color)
}

/// A button of the list with only a sign in it, `side` em wide.
pub(super) fn act(id: &'static str, svg_text: &'static str, side: f32, label: String, tint: Hsla) -> Stateful<Div> {
    let button = bare(id, svg_text, side, label, tint);
    if hand::own() { button.hover(|s| s.as_key().text_color(hand::on())) } else { button.hover(|s| s.bg(hand::touch(0.16))) }
}

/// The same without a ground under the pointer.
pub(super) fn bare(id: &'static str, svg_text: &'static str, side: f32, label: String, tint: Hsla) -> Stateful<Div> {
    // A star that is on stays amber.
    let lit = if tint == c("amber") { tint } else if hand::own() { hand::on() } else { c("hi") };
    div()
        .id(id)
        .group(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(em(side))
        .rounded(em(0.3))
        .cursor(shape::pointer())
        .aria_label(label.clone())
        .tooltip(ui::tip(label))
        .child(sign(svg_text, 1.1, tint).group_hover(id, move |s| s.text_color(lit)))
}

/// `.sl-hx`: the map's shape of a session, filled and lit while it is live (it breathes while it needs you), an outline once ended.
fn hexagon(state: &str) -> Div {
    const SHAPE: &str = r##"d="M5 .7 9.3 3.2v4.6L5 10.3.7 7.8V3.2z""##;
    // The light's spread is .25 em (.3 em), at .086 em for each unit of the drawing.
    let (token, light, wide) = match state {
        "busy" => ("accent", 0.75, 2.9),
        "idle" => ("cyan", 0.7, 2.9),
        "waiting" => ("warn", 0.85, 3.5),
        _ => ("txt3", 0.0, 0.0),
    };
    if let Some(sign) = own::drawn(if light == 0.0 { "hex" } else { "hex-on" }, 8.0, if light == 0.0 { hand::tree() } else { c(token) }) {
        return div().flex().flex_none().child(sign);
    }
    let inside = if light == 0.0 {
        format!(r##"<path fill="none" {SHAPE}/>"##)
    } else {
        format!(r##"<defs><filter id="b" x="-2" y="-2" width="5" height="5"><feGaussianBlur stdDeviation="{wide}"/></filter></defs><g opacity="{light}"><path filter="url(#b)" {SHAPE}/></g><path {SHAPE}/>"##)
    };
    let drawing = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-11 -11 32 33"><g stroke="#000" stroke-width="1.1">{inside}</g></svg>"##);
    let shape = svg().data(drawing.as_bytes()).absolute().left(em(-0.989)).top(em(-0.939)).size(em(2.838)).text_color(if light == 0.0 { ca(token, 0.7) } else { c(token) });
    let breath = || TimedTransformation::new(Duration::from_secs(1)).from(Transformation::alpha(0.45)).to(Transformation::alpha(1.0)).with_alpha_easing(Easing::EaseInOut).alternate().always();
    div().relative().flex_none().w(em(0.86)).h(em(0.96)).child(if state == "waiting" { shape.with_timed_transformation(breath()) } else { shape })
}

impl ChatsView {
    // ---------- the saved chats ----------

    pub(super) fn section(&self, label: String, count: Option<usize>, svg_text: Option<&'static str>, need: Option<String>) -> Div {
        if hand::own() {
            let need = need.map(|text| div().flex_none().text_color(c("warn")).font_weight(FontWeight::BOLD).child(shape::upper(&text)).into_any_element());
            return own::part(&label, count.map(|n| n.to_string()), need);
        }
        const SMALL: f32 = 0.78;
        let spaced = |text: &str, by: f32| shape::spaced(text, by);
        div()
            .flex()
            .items_center()
            .gap(em(0.6 * SMALL))
            .pt(em(SMALL))
            .pb(em(0.45 * SMALL))
            .px(em(0.5 * SMALL))
            .text_size(em(SMALL))
            .text_color(c("txt3"))
            .when_some(svg_text, |d, s| d.child(icon(s, 1.1 * SMALL, c("amber"))))
            .child(div().flex_none().font_weight(FontWeight::BOLD).child(spaced(&shape::upper(&label), 0.14)))
            .when_some(count, |d, n| d.child(div().flex_none().text_color(c("dim")).child(spaced(&n.to_string(), 0.04))))
            .child(div().flex_1().h(cpx(1.0)).bg(ui::hair()))
            .when_some(need, |d, text| d.child(div().flex_none().text_color(c("warn")).font_weight(FontWeight::BOLD).child(spaced(&shape::upper(&text), 0.06))))
    }

    /// The pointer over a row or a folder's strip: what it shows changes there.
    pub(super) fn over(&self, id: &SharedString) -> bool {
        self.over.as_ref() == Some(id)
    }

    pub(super) fn watch_over(&self, id: SharedString, cx: &Context<Self>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        cx.listener(move |this, over: &bool, _, cx| {
            if *over {
                this.over = Some(id.clone());
            } else if this.over.as_ref() == Some(&id) {
                this.over = None;
            }
            cx.notify();
        })
    }

    pub(super) fn row(&self, r: &RowItem, cx: &Context<Self>) -> AnyElement {
        let id = SharedString::from(format!("row-{}", r.row.id));
        let (row, clicked) = (r.row.clone(), r.row.id.clone());
        let title = match self.rename_field(&r.row.id, false, cx) {
            Some(field) => field.into_any_element(),
            None => one_line(r.title.clone())
                .flex_1()
                .text_color(if r.front { hand::picked_ink() } else if r.state != "ended" { c("hi") } else { c("txt") })
                .when(r.front, |d| d.font_weight(FontWeight::SEMIBOLD))
                .into_any_element(),
        };
        let line = div()
            .id(id.clone())
            .relative()
            .children(self.ring(&Stop::Row(r.row.id.clone()), self.fs * 0.35, 1.0))
            .flex()
            .items_center()
            .map(line_measures)
            .rounded(em(0.35))
            .cursor_pointer()
            .text_selectable(true)
            .aria_label(r.label.clone())
            .tooltip(ui::tip(r.tip.clone()))
            .map(|d| {
                if hand::own() {
                    own::ground(d, r.selected, r.front)
                } else if r.selected {
                    d.bg(hand::pick(0.26))
                } else if r.front {
                    d.bg(linear_gradient(90.0, linear_color_stop(ca("accent", 0.30), 0.0), linear_color_stop(ca("accent", 0.09), 1.0)))
                } else if r.in_window {
                    d.bg(hand::pick(0.09))
                } else {
                    d.hover(|s| s.bg(hand::touch(0.07)))
                }
            })
            .when(r.front && !hand::own(), |d| {
                let light = BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.12)).blur_radius(self.fs * 1.2);
                d.shadow(vec![BoxShadow::new(cpx(2.0), px(0.0), c("accent")).inset(), light])
            })
            .on_hover(self.watch_over(id.clone(), cx))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                let id = clicked.clone();
                let keys = ev.modifiers();
                if keys.shift {
                    let shown = this.list.shown_ids();
                    this.edit(cx, |m| m.pick_among(&id, &shown));
                } else if keys.secondary(cx) || this.list.picked > 0 {
                    this.edit(cx, |m| m.pick(&id));
                } else {
                    cx.emit(ChatsEvent::Open { id, fork: false });
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.row_menu(row.clone(), false, ev.position, window, cx)))
            .when(shape::hand() == Hand::Blocks, |d| d.child(div().flex().flex_none().justify_end().w(em(3.2)).child(age(r))))
            .child(if r.selected { icon(icons::TICK, 0.96, c("accent")).into_any_element() } else { hexagon(&r.state).into_any_element() })
            .child(title)
            .when(!r.ai.is_empty(), |d| {
                if hand::own() {
                    return d.child(own::ai_word(&r.ai));
                }
                d.child(div().flex_none().px(em(0.35 * 0.78)).border_1().border_color(ca("accent-soft", 0.4)).text_color(c("accent-soft")).text_size(em(0.78)).line_height(relative(1.45)).child(r.ai.clone()))
            })
            .children(r.state_word.as_deref().map(|word| state_word(word, r)))
            .children(self.row_end(r, self.over(&id), cx));
        self.leaving(&r.row.id, 2.4, div().child(self.arriving(r, line)))
    }

    /// A row's right end: its star or its age, and its two actions in their place under the pointer.
    fn row_end(&self, r: &RowItem, over: bool, cx: &Context<Self>) -> Option<AnyElement> {
        if !over {
            // In Marcus7z it stands first in the row.
            return (shape::hand() != Hand::Blocks).then(|| age(r));
        }
        let (star, archive) = (r.row.clone(), r.row.clone());
        let (picture, label, spoken, tint) = if r.row.fav {
            (icons::STAR_FILL, "chats.star.remove", "chats.star.remove", "amber")
        } else {
            (icons::STAR, "chats.star.add.title", "chats.star.add", "txt3")
        };
        div()
            .flex()
            .flex_none()
            .gap(em(0.2))
            .child(act("star", picture, 1.8, t(label), c(tint)).aria_label(t(spoken)).on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.row_action(&star, false, "favorite", window, cx);
            })))
            .child(act("archive", icons::ARCHIVE, 1.8, t("chats.archive.title"), c("txt3")).aria_label(t("chats.archive.aria")).on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.row_action(&archive, false, "archive", window, cx);
            })))
            .into_any_element()
            .into()
    }

    pub(super) fn term_row(&self, item: &TermItem, cx: &Context<Self>) -> impl IntoElement {
        let (show, term, shown) = (item.term.id.clone(), item.term.clone(), item.term.shown);
        div()
            .id(SharedString::from(format!("term-row-{}", item.term.id)))
            .relative()
            .children(self.ring(&Stop::Term(item.term.id.clone()), self.fs * 0.35, 1.0))
            .flex()
            .items_center()
            .map(line_measures)
            .rounded(em(0.35))
            .cursor_pointer()
            .text_selectable(true)
            .map(|d| if hand::own() { own::ground(d, false, false) } else if shown { d.bg(hand::pick(0.09)).shadow(vec![BoxShadow::new(cpx(2.0), px(0.0), c("cyan")).inset()]) } else { d.hover(|s| s.bg(hand::touch(0.07))) })
            .aria_label(item.label.clone())
            .tooltip(ui::tip(item.term.tip.clone()))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(ChatsEvent::ShowTerminal(show.clone()))))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.term_menu(term.clone(), ev.position, window, cx)))
            .child(match shape::hand() {
                Hand::Blocks => div().flex().flex_none().justify_end().w(em(3.2)).child(sign(icons::TERMINAL, 1.0, c("cyan"))).into_any_element(),
                _ => sign(icons::TERMINAL, 1.0, c("cyan")).into_any_element(),
            })
            .child(one_line(item.text.clone()).flex_1().text_color(c(if shown && hand::own() { "hi" } else { "txt2" })))
            .child(div().flex_none().text_color(c(if shown { "txt2" } else { "txt3" })).text_size(em(0.88)).child(t("chats.term.label")))
    }

    /// A folder's strip: its name, how many, and its two actions, dim until the pointer is there.
    fn strip(&self, f: &FolderSection, cx: &Context<Self>) -> Stateful<Div> {
        let id = SharedString::from(format!("fold-{}", f.key));
        let over = self.over(&id);
        let (key, cwd, pinned) = (f.key.clone(), f.cwd.clone(), f.pinned);
        let name_ink = match shape::hand() {
            Hand::Usual => "accent-soft",
            Hand::Characters => "sky",
            Hand::Blocks => "violet",
        };
        let name = match shape::hand() {
            Hand::Usual => one_line(f.name.clone()).font_weight(FontWeight::BOLD),
            // The folder's name as a path has it: `web-app/`.
            Hand::Characters => div().flex().min_w_0().child(one_line(f.name.clone()).font_weight(FontWeight::BOLD)).child(div().flex_none().text_color(c("txt3")).child("/")),
            Hand::Blocks => shape::spaced_line(&f.name, 0.06).font_weight(FontWeight::BOLD),
        };
        let (turn, archive, new) = ((f.key.clone(), f.cwd.clone()), (f.key.clone(), f.cwd.clone()), f.cwd.clone());
        div()
            .id(id.clone())
            .flex()
            .items_center()
            .map(|d| match shape::hand() {
                Hand::Usual => d.gap(em(0.5)).min_h(em(2.4)).pl(em(0.3)).pr(em(0.4)),
                look => d.gap(em(0.55)).min_h(em(2.1)).pl(em(0.1)).pr(em(0.2)).when(look == Hand::Blocks, |d| d.mt(em(0.3))),
            })
            .rounded(em(0.35))
            .cursor_pointer()
            .text_selectable(true)
            .text_color(if f.gone { c("dim") } else { c(name_ink) })
            .map(|d| if hand::own() { own::ground(d, f.selected, false) } else if f.selected { d.bg(hand::pick(0.22)) } else { d.hover(|s| s.bg(hand::touch(0.07))) })
            .tooltip(ui::tip(f.tip.clone()))
            .on_hover(self.watch_over(id, cx))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.modifiers().secondary(cx) || ev.modifiers().shift {
                    this.edit(cx, |m| m.select_folder(&turn.1));
                } else {
                    this.turn_folder(&turn.0, &turn.1, cx);
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                this.folder_menu(key.clone(), cwd.clone(), pinned, ev.position, window, cx)
            }))
            .child(self.chevron(&f.key, f.shut))
            .relative()
            .children(self.ring(&Stop::Folder(f.key.clone()), self.fs * 0.35, 1.0))
            .children(crate::companion::mark(format!("side:{}", f.key)))
            .map(|d| match (f.pinned, f.worktree.is_some()) {
                (true, _) => d.child(div().id("pinned").aria_label(t("chats.pin.aria")).child(icon(icons::PIN, 0.95, ca("accent", 0.8)))),
                (_, true) => d.child(sign(icons::BRANCH, 1.1, c("accent-soft"))),
                _ => d,
            })
            .child(name)
            .child(div().flex_none().text_color(c("txt3")).text_size(em(0.9)).child(f.total.to_string()))
            .when(f.term_count > 0, |d| {
                let tip = tp("chats.terms.title", &[("count", &f.term_count.to_string())]);
                d.child(
                    div()
                        .id("terms")
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(em(0.2 * 0.9))
                        .text_color(c("txt3"))
                        .text_size(em(0.9))
                        .tooltip(ui::tip(tip))
                        .child(sign(icons::TERMINAL, 0.95 * 0.9, c("txt3")))
                        .child(f.term_count.to_string()),
                )
            })
            .child(if shape::hand() == Hand::Blocks { hand::leaders().min_w(em(1.0)) } else { div().flex_1() })
            .when_some(f.worktree.as_ref().filter(|w| !w.state.text.is_empty() && !over), |d, w| d.child(changes(&w.state.text).flex_none().text_color(c("txt3")).text_size(em(0.9))))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(em(0.15))
                    .opacity(if over { 1.0 } else { 0.45 })
                    .transition(ui::motion::ms(120).calm())
                    .child(act("folder-archive", icons::ARCHIVE, 1.9, t("chats.folder.archive.title"), c("txt3")).aria_label(t("chats.folder.archive.aria")).when(!over, |d| d.opacity(0.0)).transition(ui::motion::ms(120).only(&[Fading::Opacity]).calm()).on_click(cx.listener(
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            let (key, cwd) = archive.clone();
                            this.leave([key], cx, move |this, cx| this.edit(cx, |m| m.set_folder(&cwd, true)));
                        },
                    )))
                    .when(!f.gone, |d| {
                        d.child(act("folder-new", icons::PLUS, 1.9, t("chats.folder.new"), c("accent")).on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(ChatsEvent::NewTerminal(new.clone()));
                        })))
                    }),
            )
    }

    pub(super) fn folder(&self, f: &FolderSection, cx: &Context<Self>) -> AnyElement {
        let more = (f.more > 0).then(|| {
            let key = f.key.clone();
            div()
                .id(SharedString::from(format!("more-{key}")))
                .relative()
                .children(self.ring(&Stop::More(key.clone()), self.fs * 0.35, 1.0))
                .map(|d| match shape::hand() {
                    Hand::Usual => d.pl(em(2.6 * 0.9)),
                    Hand::Characters => d.pl(cpx(own::BRANCH)),
                    Hand::Blocks => d.pl(em(4.6 * 0.9)),
                })
                .py(em(0.35 * 0.9))
                .text_color(c("txt3"))
                .text_size(em(0.9))
                .cursor_pointer()
                .hover(|s| s.text_color(c("hi")))
                .child(view::more_text(f.more))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.page.expanded.insert(key.clone());
                    this.rebuild(cx);
                }))
        });
        let empty = f.empty.then(|| {
            let cwd = f.cwd.clone();
            div()
                .flex()
                .items_center()
                .gap(em(0.4 * 0.95))
                .map(|d| match shape::hand() {
                    Hand::Usual => d.pl(em(1.3 * 0.95)),
                    Hand::Characters => d.pl(cpx(own::BRANCH)),
                    Hand::Blocks => d.pl(em(4.6 * 0.95)),
                })
                .pr(em(0.5 * 0.95))
                .py(em(0.35 * 0.95))
                .text_color(c("dim2"))
                .text_size(em(0.95))
                .child(format!("{} \u{b7}", t("chats.empty.text")))
                .child(
                    div()
                        .id(SharedString::from(format!("empty-{cwd}")))
                        .cursor_pointer()
                        .underline()
                        .text_color(c("accent-soft"))
                        .child(t("chats.empty.btn"))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(ChatsEvent::NewTerminal(cwd.clone())))),
                )
        });
        // The rows touch (only the strip is a pixel apart) and the block keeps .3em under it, also with nothing in it.
        let rows: Vec<AnyElement> = (f.terms.iter().map(|t| self.term_row(t, cx).into_any_element()))
            .chain(f.items.iter().map(|r| self.row(r, cx)))
            .chain(more.map(IntoElement::into_any_element))
            .chain(empty.map(IntoElement::into_any_element))
            .collect();
        let last = rows.len().saturating_sub(1);
        let rows = div().flex().flex_col().pb(em(0.3)).children(rows.into_iter().enumerate().map(|(i, row)| own::branch(row, i == last)));
        let high = 2.4 * (1 + f.terms.len() + f.items.len()) as f32 + 0.3 + if f.more > 0 { 1.9 } else { 0.0 };
        self.leaving(&f.key, high, div().flex().flex_col().gap(cpx(1.0)).child(self.strip(f, cx)).child(self.folding(&f.key, rows)))
    }
}

/// The measures of a chat's or a terminal's row.
fn line_measures(row: Stateful<Div>) -> Stateful<Div> {
    match shape::hand() {
        Hand::Usual => row.gap(em(0.6)).min_h(em(2.4)).pl(em(1.3)).pr(em(0.55)),
        // The tree's branch stands before it.
        Hand::Characters => row.gap(em(0.55)).min_h(em(2.1)).pl(cpx(own::BRANCH)).pr(em(0.3)),
        Hand::Blocks => row.gap(em(0.55)).min_h(em(2.1)).pl(em(0.2)).pr(em(0.5)),
    }
}

/// How long ago it was used, or its star.
fn age(r: &RowItem) -> AnyElement {
    if r.row.fav {
        // It stands on its line of text, as main's does.
        return sign(icons::STAR_FILL, 1.1, c("amber")).when(!hand::own(), |s| s.mb(em(0.3))).into_any_element();
    }
    let ink = c(if !hand::own() && (r.front || r.in_window) { "txt2" } else { "txt3" });
    div().flex_none().text_color(ink).text_size(em(0.88)).child(r.age.clone()).into_any_element()
}

/// `.sl-st`: the state in words; lit for the one that needs you and for the chat in front.
fn state_word(word: &str, r: &RowItem) -> Div {
    let color = c(match r.state.as_str() {
        "busy" => "accent",
        "idle" => "cyan",
        _ => "warn",
    });
    if hand::own() {
        return own::state_word(word, color);
    }
    div()
        .flex_none()
        .px(em(0.4 * 0.8))
        .border_1()
        .border_color(color)
        .text_size(em(0.8))
        .line_height(relative(1.5))
        .map(|d| if r.front || r.state == "waiting" { d.bg(color).text_color(c("ink")) } else { d.text_color(color) })
        .child(shape::spaced(&shape::upper(word), 0.06))
}
