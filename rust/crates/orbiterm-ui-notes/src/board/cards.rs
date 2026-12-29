//! What a note looks like on the board: a tile, the new-note square, an invite, and the lines of a page.
use super::*;

pub(super) struct Line {
    pub(super) kind: String,
    pub(super) indent: u8,
    pub(super) done: bool,
    pub(super) mark: String,
    pub(super) text: SharedString,
}

/// The page of a note: its strip, what it says, smaller, and `over` them. `strip`: what stands before the time, and whether the
/// text is still on its way; None for the note in the hand.
pub(super) fn page(n: &Tile, side: f32, strip: Option<(String, bool)>, marks: Vec<AnyElement>, over: Vec<AnyElement>, sweep: Option<AnyElement>, cx: &App) -> Div {
    let note = &n.note;
    let coming = strip.as_ref().is_some_and(|s| s.1);
    let bar = |w: f32| div().w(relative(w)).h(pt(7.0)).mt(pt(5.0)).mb(pt(9.0)).rounded(pt(4.0)).bg(ca("accent", 0.12));
    let hidden = state::streamer(cx);
    let name = if hidden { t("notes.windowTitle") } else { note.title.clone() };
    let when = if note.changed > 0.0 { tp("notes.edited", &[("when", &state::ago(note.changed))]) } else { t("notes.tile.empty") };
    let place = strip.map(|s| s.0).filter(|s| !s.is_empty());
    let head = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(px(19.0))
        .border_b_1()
        .border_color(shape::header_rule())
        .children(shape::header_ground())
        .map(|d| {
            if coming {
                return d.child(bar(0.38).flex_none().my(px(0.0)).ml(px(7.0))).child(div().flex_1());
            }
            let tip = if note.title == note.name { t("notes.nameHint") } else { name.clone() };
            d.child(div().id("name").max_w(relative(0.62)).flex_shrink_0().h_full().overflow_hidden().child(shape::tag_written(name.clone()).max_w_full().overflow_hidden().whitespace_nowrap().text_ellipsis()).tooltip(orbiterm_ui::tip(tip)))
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .pl(px(8.0))
                        .pr(px(7.0))
                        .text_size(crate::em(0.9))
                        .text_color(shape::meta_color().unwrap_or_else(|| c("dim")))
                        .child({
                            // One run, cut as one ("pinne…"), as the page's single line of text is.
                            let (text, lead) = match &place {
                                Some(p) => (format!("{p} · {when}"), p.len()),
                                None => (when.clone(), 0),
                            };
                            let bold = HighlightStyle { color: Some(c("accent")), font_weight: Some(FontWeight::BOLD), ..Default::default() };
                            div()
                                .relative()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .when(note.pinned && place.is_some(), |d| d.pl(pt(14.0 + 4.5)))
                                .when(note.pinned && place.is_some(), |d| d.child(div().absolute().left(px(0.0)).top(px(0.0)).bottom(px(0.0)).flex().items_center().child(crate::panel::svg_icon(icons::PIN, 14.0, c("accent")))))
                                .child(StyledText::new(text).with_highlights(if lead > 0 { vec![(0..lead, bold)] } else { Vec::new() }))
                        }),
                )
        })
        .children(marks)
        .child(div().w(px(if coming { 4.0 } else { 0.0 })))
        .children(sweep);
    let body = div().flex_1().min_h_0().overflow_hidden().px(pt(10.0)).py(pt(8.0)).text_size(crate::em(0.86)).line_height(crate::em(1.333)).text_color(c("txt"));
    let body = if coming {
        body.child(bar(1.0)).child(bar(1.0)).child(bar(0.55))
    } else if n.lines.is_empty() {
        body.text_color(c("dim2")).child(t("notes.tile.empty"))
    } else {
        // No more than there is room for.
        let room = (side / 12.0) as usize;
        body.children(n.lines.iter().take(room).enumerate().map(|(i, l)| small_line(l, if i == 0 { None } else { Some(n.lines[i - 1].kind.as_str()) }, hidden)))
    };
    let fade = div().absolute().left(px(0.0)).right(px(0.0)).bottom(px(0.0)).h(relative(0.18)).bg(linear_gradient(180.0, linear_color_stop(ca("panel", 0.0), 0.0), linear_color_stop(ca("panel", 1.0), 1.0)));
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .size(px(side))
        .border_1()
        .border_color(shape::frame())
        .bg(c("panel"))
        .child(head)
        .child(body)
        .child(fade)
        .children(shape::corner_marks())
        .children(over)
}

pub(super) const BULLETS: [&str; 3] = ["•", "◦", "▪"];

/// The lines a tile shows: what is hidden veiled, links by their words, no empty lines at the end.
pub(super) fn lines_of(blocks: &[Block]) -> Vec<Line> {
    let mut counts: Vec<u32> = Vec::new();
    let mut out: Vec<Line> = blocks
        .iter()
        .map(|b| {
            let ind = b.indent as usize;
            let mark = match b.kind.as_str() {
                "num" => {
                    counts.resize(ind + 1, 0);
                    counts[ind] += 1;
                    format!("{}.", counts[ind])
                }
                "bullet" => BULLETS[ind % 3].to_owned(),
                _ => String::new(),
            };
            if b.kind != "num" {
                counts.truncate(if b.is_list() { ind } else { 0 });
            }
            let text = if b.kind == "file" {
                b.file().and_then(|f| f.get("name")?.as_str().map(|n| format!("{n} "))).unwrap_or_default()
            } else {
                markdown::unlink(&secrets::veil_of(&b.text, &b.hide, &b.show))
            };
            Line { kind: b.kind.clone(), indent: b.indent, done: b.checked, mark, text: text.into() }
        })
        .collect();
    while out.last().is_some_and(|l| l.kind == "p" && l.text.is_empty()) {
        out.pop();
    }
    out
}

pub(super) fn small_line(l: &Line, prev: Option<&str>, hidden: bool) -> Div {
    let line = div().flex().flex_none().gap(pt(6.0)).pl(pt(l.indent as f32 * 20.0));
    let words = if hidden {
        let w = (l.text.chars().count() as f32 / 34.0).clamp(0.08, 1.0);
        div().flex_1().py(pt(5.0)).child(div().w(relative(w)).h(pt(6.0)).rounded(pt(3.0)).bg(ca("txt", 0.22)))
    } else {
        div().flex_1().min_w_0().min_h(crate::em(1.333)).child(l.text.clone())
    };
    match l.kind.as_str() {
        "h1" | "h2" | "h3" => {
            // Margins as the page has them: the larger of two neighbours counts, not their sum.
            let margins = |k: &str| -> Option<(f32, f32)> { match k {
                "h1" => Some((10.0, 2.0)),
                "h2" => Some((8.0, 1.0)),
                "h3" => Some((6.0, 0.0)),
                _ => None,
            } };
            let (top, bottom) = margins(&l.kind).unwrap_or_default();
            let top = top - prev.and_then(margins).map_or(0.0f32, |p| p.1).min(top);
            let size = match l.kind.as_str() {
                "h1" => 1.875,
                "h2" => 1.5,
                _ => 1.25,
            };
            line.pl(px(0.0)).mt(pt(top)).mb(pt(bottom)).child(shape::semibold(words.text_size(crate::em(0.86 * size)).line_height(crate::em(0.86 * size * 1.3)).text_color(c("hi"))))
        }
        "divider" => line.py(pt(9.0)).child(div().flex_1().h(px(1.0)).bg(crate::line())),
        "quote" => line.child(words.pl(pt(10.0)).border_l_3().border_color(c("accent")).text_color(c("hi"))),
        "code" => line.my(pt(4.0)).child(words.px(pt(10.0)).py(pt(7.0)).border_1().border_color(crate::hair()).rounded(pt(4.0)).bg(c("code-bg")).text_color(c("code-fg")).font_family(orbiterm_ui::mono()).text_size(crate::em(0.727)).line_height(crate::em(1.096))),
        "todo" => line
            .child(div().flex_none().size(pt(12.0)).rounded(pt(2.0)).border_1().border_color(c("accent")).when(l.done, |d| d.bg(c("accent")).child(crate::panel::svg_icon(glyph::CHECK, 10.0, c("ink")))))
            .child(words.when(l.done, |d| d.text_color(c("dim")).line_through())),
        "bullet" | "num" => line.child(div().flex_none().min_w(pt(14.0)).text_color(c("accent")).child(l.mark.clone())).child(words),
        "file" => line.child(div().flex_none().mt(pt(2.0)).child(crate::panel::svg_icon(glyph::FILE, 12.0, c("accent-soft")))).child(words),
        _ => line.child(words),
    }
}

impl NotesBoard {
    pub(super) fn tile(&self, n: &Rc<Tile>, side: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (note, id) = (&n.note, n.note.id.clone());
        let me = state::me(cx);
        let u = orbiterm_ui::scope::zoom();
        let held = self.lift.as_ref().is_some_and(|l| l.id == id);
        let coming = self.coming.contains_key(&id);
        if held {
            // Its place, kept empty.
            return div().size(px(side)).border_1().border_dashed().border_color(ca("accent", 0.45)).bg(ca("accent", 0.04)).into_any_element();
        }
        let small = |text: String, color: Hsla| div().flex_none().ml(pt(14.0)).text_size(pt(11.0)).whitespace_nowrap().text_color(color).child(text);
        let mut marks: Vec<AnyElement> = Vec::new();
        if let Some(s) = &note.shared {
            let members = s.get("members").and_then(Value::as_array).cloned().unwrap_or_default();
            let field = |m: &Value, k: &str| m.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
            let others: Vec<String> = members.iter().filter(|m| Some(field(m, "id")) != me).map(|m| field(m, "name")).collect();
            let names = if others.is_empty() { t("notes.tile.noOne") } else { others.join(", ") };
            let in_it = members.iter().filter(|m| m.get("invited") != Some(&Value::Bool(true))).count();
            marks.push(
                small(in_it.to_string(), c("accent"))
                    .id("shared")
                    .flex()
                    .flex_row_reverse()
                    .items_center()
                    .gap(pt(3.0))
                    .child(crate::panel::svg_icon(icons::PEOPLE, 11.0, c("accent")))
                    .tooltip(orbiterm_ui::tip(tp("notes.tile.sharedWith", &[("names", &names)])))
                    .into_any_element(),
            );
            let here = state::sharing(cx).map(|sh| sh.presence(s.get("id").and_then(Value::as_str).unwrap_or_default())).unwrap_or_default();
            let here: Vec<String> = here
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|p| Some(*p) != me.as_deref())
                .filter_map(|p| members.iter().find(|m| field(m, "id") == p).map(|m| field(m, "name")))
                .collect();
            if !here.is_empty() {
                let more = if here.len() > 2 { format!(" +{}", here.len() - 2) } else { String::new() };
                let names = format!("{}{more}", here.iter().take(2).cloned().collect::<Vec<_>>().join(", "));
                marks.push(small(tp("notes.tile.here", &[("names", &names)]), rgb(0x6fdc8c).into()).id("here").tooltip(orbiterm_ui::tip(t("notes.tile.inNote"))).into_any_element());
            }
        }
        let icon = |id: &'static str, svg: &'static str, color: Hsla, label: String| {
            div().id(id).flex_none().ml(pt(8.0)).mr(pt(if id == "ai-off" { 3.0 } else { 0.0 })).child(crate::panel::svg_icon(svg, 13.0, color)).role(Role::Image).aria_label(label.clone()).tooltip(orbiterm_ui::tip(label))
        };
        if let Some(tip) = aibar::friend_did(&id) {
            marks.push(icon("ai", glyph::SPARK, c("accent-soft"), tip).into_any_element());
        } else if let Some(a) = self.spark.as_ref().filter(|a| a.id == id && !aibar::kept(&a.id, a.at)) {
            let kind = if a.kind.is_empty() { "edit" } else { &a.kind };
            let tip = tp(&format!("notes.ai.mark.{kind}"), &[("by", &a.by), ("when", &state::ago(a.at))]);
            marks.push(icon("ai", glyph::SPARK, c("accent-soft"), tip).into_any_element());
        }
        if note.ai_hidden {
            marks.push(icon("ai-off", glyph::EYE_OFF, c("dim"), t("notes.ai.hidden")).into_any_element());
        }
        if !coming {
            let key = id.clone();
            marks.push(
                div()
                    .id("delete")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(21.0))
                    .h(px(18.0))
                    .ml(pt(8.0))
                    .mr(pt(1.0))
                    .text_color(c("dim"))
                    .cursor(shape::pointer())
                    .hover(|s| s.bg(ca("red", 0.18)))
                    .role(Role::Button)
                    .aria_label(t("notes.delete.tip"))
                    .tooltip(orbiterm_ui::tip(t("notes.delete.tip")))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        crate::panel::ask_delete(&key, false, window, cx);
                    })
                    .child(crate::panel::svg_icon(glyph::TRASH, 14.0, c("dim")))
                    .into_any_element(),
            );
        }
        let mut whose = Vec::new();
        if note.pinned {
            whose.push(t("notes.tile.pinned"));
        }
        if note.in_window {
            whose.push(t("notes.tile.open"));
        }
        let lit = note.pinned || note.in_window;
        let label = note.project.as_ref().filter(|_| !coming).map(|(dir, name)| {
            let gone = self.lost.contains(dir);
            div()
                .id("project")
                .absolute()
                .left(pt(8.0))
                .bottom(pt(7.0))
                .flex()
                .items_center()
                .gap(pt(5.0))
                .max_w(px(side - 16.0 * u))
                .h(pt(18.0))
                .pl(pt(6.0))
                .pr(pt(7.0))
                .border_1()
                .border_color(crate::line())
                .bg(c("panel"))
                .text_size(pt(11.25))
                .text_color(c(if gone { "dim" } else { "txt2" }))
                .child(crate::panel::svg_icon(glyph::FOLDER, 11.0, c("accent-soft")))
                .child(orbiterm_ui::one_line(name.clone()).when(gone, |d| d.line_through()))
                .tooltip(orbiterm_ui::tip(self.folder(dir)))
                .into_any_element()
        });
        let off = self.offset(&id);
        let picked = self.picked.as_ref() == Some(&id) && self.focus.is_focused(window);
        let aria = if coming { t("notes.tile.loading") } else { note.title.clone() };
        let (open, menu) = (id.clone(), id.clone());
        let carried = Carried { tile: n.clone(), side };
        page(n, side, Some((whose.join(" · "), coming)), marks, label.into_iter().collect(), crate::motion::sweep(window, cx), cx)
            .id(SharedString::from(format!("note-{id}")))
            .role(Role::ListItem)
            .aria_label(aria)
            .left(px(off.x))
            .top(px(off.y))
            .cursor(shape::pointer())
            .when(lit, |d| d.border_color(c("accent")).shadow(vec![BoxShadow { color: ca("accent", 0.25), offset: Point::default(), blur_radius: px(14.0), spread_radius: px(0.0), inset: false }]))
            .when(picked, |d| d.child(div().absolute().inset(px(-4.0)).border_1().border_color(c("accent"))))
            .hover(|s| s.border_color(c("accent-soft")))
            .on_click(move |_, _, cx| window::show(&open, cx))
            .on_mouse_down(MouseButton::Right, cx.listener(move |b, ev: &MouseDownEvent, window, cx| b.context_menu(&menu, ev.position, window, cx)))
            .when(self.scope.is_none() && self.found.is_none(), |d| d.on_drag(carried, |c, _, _, cx| cx.new(|_| c.clone())))
            .into_any_element()
    }

    pub(super) fn new_square(&self, side: f32, cx: &mut Context<Self>) -> AnyElement {
        let project = self.projects.iter().find(|p| Some(&p.dir) == self.scope.as_ref());
        let short = t("notes.board.newShort");
        div()
            .id("new-note")
            .size(px(side))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(pt(6.0))
            .border_1()
            .border_dashed()
            .border_color(crate::line())
            .text_color(c("dim"))
            .cursor(shape::pointer())
            .hover(|s| s.border_color(c("accent")).bg(ca("accent", 0.05)).text_color(c("hi")))
            .role(Role::Button)
            .aria_label(short.clone())
            .on_click(cx.listener(|b, _, _, cx| b.new_note(cx)))
            .child(div().text_size(pt(30.0)).line_height(pt(30.0)).text_color(c("accent")).child("+"))
            .child(short)
            .children(project.map(|p| div().text_size(pt(10.5)).child(tp("notes.board.inProject", &[("name", &p.label)]))))
            .into_any_element()
    }

    pub(super) fn invite(&self, v: &Value, side: f32, cx: &mut Context<Self>) -> AnyElement {
        let text = |p: &str| v.pointer(p).and_then(Value::as_str).unwrap_or_default();
        let id = text("/id").to_owned();
        let title = secrets::veil(text("/title"));
        let or = |s: &str, key: &str| if s.is_empty() { t(key) } else { s.to_owned() };
        let words = tp("notes.invite.text", &[("name", &or(text("/owner/name"), "notes.invite.friend")), ("title", &or(&title, "notes.invite.aNote"))]);
        let busy = self.answering.contains(&id);
        let answer = |what: &'static str, look: Look, accept: bool, cx: &mut Context<Self>| {
            let id = id.clone();
            let b = button(what, t(&format!("notes.invite.{what}")), look);
            if busy { orbiterm_ui::controls::off(b) } else { b.on_click(cx.listener(move |b, _, window, cx| b.answer(id.clone(), accept, window, cx))) }
        };
        let (yes, no) = (answer("accept", Look::Main, true, cx), answer("decline", Look::Plain, false, cx));
        div()
            .id(SharedString::from(format!("invite-{id}")))
            .size(px(side))
            .flex()
            .flex_col()
            .justify_center()
            .gap(pt(10.0))
            .p(pt(12.0))
            .border_1()
            .border_dashed()
            .border_color(c("accent"))
            .rounded(pt(8.0))
            .bg(ca("accent", 0.05))
            .text_color(c("txt"))
            .text_size(pt(12.0))
            .role(Role::ListItem)
            .aria_label(tp("notes.invite.aria", &[("title", &title)]))
            .child(div().child(words))
            .child(div().flex().gap(pt(6.0)).child(yes).child(no))
            .into_any_element()
    }
}
