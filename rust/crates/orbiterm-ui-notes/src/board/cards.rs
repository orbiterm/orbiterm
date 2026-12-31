//! What a note looks like on the board: a tile, the new-note square, an invite, and the lines of a page.
use super::*;
use crate::ink;
use crate::pop::tip_at;
use orbiterm_ui::menu::ButtonPlace;
use orbiterm_ui::motion::Shine;

pub(super) struct Line {
    pub(super) kind: String,
    pub(super) indent: u8,
    pub(super) done: bool,
    pub(super) mark: String,
    pub(super) text: SharedString,
}

/// The page of a note: its strip, what it says, smaller, and `over` them. `strip`: what stands before the time, and whether the
/// text is still on its way.
fn page(n: &Tile, side: f32, em: f32, strip: (String, bool), marks: Vec<AnyElement>, over: Vec<AnyElement>, cx: &App) -> Div {
    let note = &n.note;
    let (place, coming) = strip;
    let hidden = state::streamer(cx);
    let name = if hidden { t("notes.windowTitle") } else { note.title.clone() };
    let when = if note.changed > 0.0 { tp("notes.edited", &[("when", &state::ago(note.changed))]) } else { t("notes.tile.empty") };
    let place = Some(place).filter(|s| !s.is_empty());
    let own = orbiterm_ui::hand::own();
    let lit = place.is_some();
    let head = if own { own_head(note, &name, when.clone(), place.clone(), coming, marks) } else { div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(pt(19.0))
        .border_b_1()
        .border_color(shape::header_rule())
        .children(shape::header_ground())
        .map(|d| {
            if coming {
                return d.child(bar(0.38, 0.7, cx).flex_none());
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
                        .pl(pt(8.0))
                        .pr(pt(7.0))
                        .text_size(crate::em(0.9))
                        .text_color(shape::meta_color().unwrap_or_else(|| c("dim")))
                        .map(|d| {
                            let Some(p) = &place else { return d.child(shape::meta(when.clone())) };
                            let pin = note.pinned.then(|| div().flex_none().mr(pt(4.5)).text_color(c("accent")).child(glyph::sign(glyph::PINNED, 14.0)));
                            // The time gives way first, then the place ("pinne…"). A pin stands higher than its line, which sinks a little.
                            let words = [
                                shape::meta(p.clone()).text_color(c("accent")).font_weight(FontWeight::BOLD),
                                shape::meta(format!(" · {when}")).flex_shrink(1000.0),
                            ];
                            d.children(pin).children(words.map(|w| w.when(note.pinned, |w| w.mt(pt(1.0)))))
                        }),
                )
        })
        .children(marks)
        .child(orbiterm_ui::motion::sweep()) };
    let body = div().flex_1().min_h_0().overflow_hidden().px(pt(10.0)).py(pt(8.0)).text_size(px(0.86 * em)).line_height(px((0.86 * 1.55 * em).floor())).text_color(c("txt"));
    let body = if coming {
        {
            let line = |w: f32| div().mt(crate::em(0.43)).mb(crate::em(0.73)).child(bar(w, 0.533, cx));
            body.child(line(1.0)).child(line(1.0)).child(line(0.55))
        }
    } else if n.lines.is_empty() {
        body.text_color(c("dim2")).child(t("notes.tile.empty"))
    } else {
        // No more than there is room for.
        let room = (side / 12.0) as usize;
        body.children(n.lines.iter().take(room).map(|l| small_line(l, 0.86 * em, hidden)))
    };
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .size(px(side))
        .border_1()
        .map(|d| {
            if !own {
                return d.border_color(shape::frame()).bg(c("panel"));
            }
            // The frame lies over the page; under the pointer it lights up.
            let over = div().absolute().inset_0().opacity(0.0).group_hover(TILE, |s| s.opacity(1.0)).child(orbiterm_ui::hand::panel_frame(orbiterm_ui::hand::on()));
            d.border_color(transparent_black()).bg(orbiterm_ui::glass()).child(orbiterm_ui::hand::panel_frame(if lit { c("accent") } else { crate::line() })).child(over)
        })
        .child(head)
        // `.np-mini`'s mask: all of it to 80 %, then fading out; the frame and the strip stay as they are.
        .child(orbiterm_ui::fade::faded(body).edge(orbiterm_ui::fade::Edge::Bottom, |long| long * 0.2))
        .when(!own, |d| d.children(shape::corner_marks()))
        .children(over)
}

/// The strip of a tile where the theme draws its headers itself: the name as it was written, in the frame's top line.
fn own_head(note: &Card, name: &str, when: String, place: Option<String>, coming: bool, marks: Vec<AnyElement>) -> Div {
    let tone = c(if place.is_some() { "accent" } else { "amber" });
    let header = orbiterm_ui::hand::Header::new(if coming { String::new() } else { name.to_owned() }).written().tone(tone);
    let pin = note.pinned.then(|| glyph::sign(glyph::PINNED, 8.0).mr(pt(4.5)).text_color(c("accent")));
    let words = match place {
        Some(place) => div().flex().min_w_0().items_center().children(pin).child(orbiterm_ui::one_line(place).text_color(c("accent")).font_weight(FontWeight::BOLD)).child(orbiterm_ui::one_line(format!(" · {when}")).flex_shrink(1000.0)),
        None => div().min_w_0().child(orbiterm_ui::one_line(when)),
    };
    let header = if coming { header } else { header.meta(words) };
    header.tools(marks).into_strip(div().w_full())
}

/// A bar where words will be, a light running through it. (`tall`: css em of the page's text.)
fn bar(wide: f32, tall: f32, cx: &App) -> Div {
    // `np-shim`: a ground 2.5 times as wide goes behind it, its middle lit.
    if orbiterm_ui::hand::own() {
        return div().w(relative(wide)).h(crate::em(tall)).flex().items_center().child(orbiterm_ui::hand::dashes());
    }
    let light = Shine { color: ca("accent", 0.118), part: 0.75, apart: 2.5, way: (-0.25, 3.5), period: Duration::from_millis(1800), easing: Easing::Linear };
    light.through(div().w(relative(wide)).h(crate::em(tall)).rounded(px(4.0)).bg(orbiterm_ui::hand::bone(0.07)), cx)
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

/// A block of a tile. `m`: the letters' size. Lines are whole points high, as WebKit has them.
pub(super) fn small_line(l: &Line, m: f32, hidden: bool) -> Div {
    let line = div().flex().flex_none().gap(pt(6.0)).pl(pt(l.indent as f32 * 20.0));
    let words = if hidden {
        let w = (l.text.chars().count() as f32 / 34.0).clamp(0.08, 1.0);
        div().flex_1().py(pt(5.0)).child(div().w(relative(w)).h(pt(6.0)).rounded(pt(3.0)).bg(ca("txt", 0.22)))
    } else {
        div().flex_1().min_w_0().min_h(px((1.55 * m).floor())).child(l.text.clone())
    };
    // What stands before a list's words, in a place of its own; a number is against them.
    let mark = |num: bool| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .min_w(pt(if num { 18.0 } else { 14.0 }))
            .h(px(1.5 * m))
            .text_color(c("accent"))
            .map(|d| if num { d.justify_end() } else { d.justify_center() })
    };
    match l.kind.as_str() {
        "h1" | "h2" | "h3" => {
            let (size, top, bottom) = match l.kind.as_str() {
                "h1" => (1.875, 10.0, 2.0),
                "h2" => (1.5, 8.0, 1.0),
                _ => (1.25, 6.0, 0.0),
            };
            line.pl(px(0.0)).mt(pt(top)).mb(pt(bottom)).child(words.text_size(px(size * m)).line_height(px((size * 1.3 * m).floor())).font_weight(FontWeight::SEMIBOLD).text_color(ink::heading(&l.kind)))
        }
        "divider" if orbiterm_ui::hand::own() => line.py(pt(9.0)).child(orbiterm_ui::hand::dashes()),
        "divider" => line.py(pt(9.0)).child(div().flex_1().h(px(1.0)).bg(crate::line())),
        "quote" if hand::own() => line.child(words.relative().pl(pt(10.0)).text_color(ink::quote().1).children(hand::beside(ink::quote().0))),
        "quote" => line.child(words.pl(pt(10.0)).border_l_3().border_color(ink::quote().0).text_color(ink::quote().1)),
        "code" => line.my(pt(4.0)).child(words.px(pt(10.0)).py(pt(7.0)).border_1().border_color(crate::hair()).rounded(pt(4.0)).bg(ink::code().1).text_color(ink::code().0).text_size(px(0.85 * m)).line_height(px((0.85 * 1.5 * m).floor()))),
        "todo" if orbiterm_ui::hand::own() => {
            let done = l.done;
            let tick = canvas(|_, _, _| {}, move |b, _, window, cx| crate::editor::draw::paint_task(b, done, ink::task(done), 1.0, window, cx)).size(pt(12.0));
            line.child(mark(false).child(tick)).child(words.when(done, |d| d.text_color(c("dim")).line_through()))
        }
        "todo" => line
            .child(mark(false).child(div().relative().size(pt(12.0)).border_1().border_color(c("accent")).when(l.done, |d| d.bg(c("accent")).child(crate::panel::svg_icon(glyph::TICKED, 12.0, c("ink")).absolute().inset(px(-1.0))))))
            .child(words.when(l.done, |d| d.text_color(c("dim")).line_through())),
        "bullet" | "num" => line.child(mark(l.kind == "num").when(l.kind == "num", |d| d.text_color(ink::number())).child(l.mark.clone())).child(words),
        "file" => line.child(div().flex_none().mt(pt(2.0)).child(crate::panel::svg_icon(glyph::FILE, 12.0, c("accent-soft")))).child(words),
        _ => line.child(words),
    }
}

/// A tile and what in it answers to the pointer over it.
const TILE: &str = "note-tile";

/// Who else is in a shared note, and who has it open now.
fn shared_marks(note: &Card, cx: &App) -> Vec<AnyElement> {
    let Some(s) = &note.shared else { return Vec::new() };
    let me = state::me(cx);
    let small = |text: String, color: Hsla| div().flex_none().ml(pt(14.0)).text_size(pt(11.0)).whitespace_nowrap().text_color(color).child(text);
    let members = s.get("members").and_then(Value::as_array).cloned().unwrap_or_default();
    let field = |m: &Value, k: &str| m.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let others: Vec<String> = members.iter().filter(|m| Some(field(m, "id")) != me).map(|m| field(m, "name")).collect();
    let names = if others.is_empty() { t("notes.tile.noOne") } else { others.join(", ") };
    let in_it = members.iter().filter(|m| m.get("invited") != Some(&Value::Bool(true))).count();
    let shared = c(if orbiterm_ui::hand::own() { "sky" } else { "accent" });
    let mut marks = vec![
        small(in_it.to_string(), shared)
            .id("shared")
            .flex()
            .flex_row_reverse()
            .items_center()
            .gap(pt(3.0))
            .child(crate::panel::svg_icon(glyph::ONE, if orbiterm_ui::hand::own() { 16.0 } else { 11.0 }, shared))
            .tooltip(orbiterm_ui::tip(tp("notes.tile.sharedWith", &[("names", &names)])))
            .into_any_element(),
    ];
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
        marks.push(small(tp("notes.tile.here", &[("names", &names)]), if orbiterm_ui::hand::own() { c("green") } else { rgb(0x6fdc8c).into() }).id("here").tooltip(orbiterm_ui::tip(t("notes.tile.inNote"))).into_any_element());
    }
    marks
}

/// A glyph that says something in its tooltip. (It stands a little higher than the line's middle, as main's do.)
fn icon(id: &'static str, sign: Div, color: Hsla, label: String) -> AnyElement {
    let place = ButtonPlace::default();
    div().id(id).relative().flex_none().ml(pt(8.0)).mr(pt(3.0)).text_color(color).child(sign).child(place.mark()).role(Role::Image).aria_label(label.clone()).tooltip(tip_at(place, label)).into_any_element()
}

fn trash(id: String) -> AnyElement {
    div()
        .id("delete")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(pt(21.0))
        .h(pt(19.0))
        .ml(pt(8.0))
        .mr(pt(1.0))
        .text_color(c(if orbiterm_ui::hand::own() { "txt3" } else { "dim" }))
        .opacity(0.7)
        .group_hover(TILE, |s| s.opacity(1.0))
        .cursor(shape::pointer())
        .hover(|s| s.text_color(c("red")))
        .role(Role::Button)
        .aria_label(t("notes.delete.tip"))
        .tooltip(orbiterm_ui::tip(t("notes.delete.tip")))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            crate::panel::ask_delete(&id, false, window, cx);
        })
        .child(glyph::sign(glyph::TRASH, 14.0).mt(pt(-1.0)))
        .into_any_element()
}

impl NotesBoard {
    pub(super) fn tile(&self, n: &Rc<Tile>, side: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = &n.note.id;
        if self.lift.as_ref().is_some_and(|l| l.id == *id) || self.slides.get(id).is_some_and(|s| s.landing) {
            // Its place, kept empty.
            return div().size(px(side)).into_any_element();
        }
        let off = self.slides.get(id).filter(|s| s.going()).map_or(Point::default(), Slide::offset);
        let em = f32::from(orbiterm_ui::scope::em_size(window.viewport_size().width));
        let face = self.face(n, side, em, cx).left(px(off.x)).top(px(off.y));
        self.answering_tile(face, n, window, cx).into_any_element()
    }

    /// A note as the board shows it. `em`: of the dashboard, in points.
    pub(super) fn face(&self, n: &Tile, side: f32, em: f32, cx: &App) -> Div {
        let note = &n.note;
        let coming = self.coming.contains_key(&note.id);
        let mut marks = shared_marks(note, cx);
        marks.extend(self.ai_mark(note));
        if note.ai_hidden {
            marks.push(icon("ai-off", glyph::sign(glyph::EYE_OFF, 14.0).mb(pt(3.5)), c("dim"), t("notes.ai.hidden")));
        }
        if !coming {
            marks.push(trash(note.id.clone()));
        }
        let mut whose = Vec::new();
        if note.pinned {
            whose.push(t("notes.tile.pinned"));
        }
        if note.in_window {
            whose.push(t("notes.tile.open"));
        }
        let lit = !whose.is_empty();
        let label = note.project.as_ref().filter(|_| !coming).map(|(dir, name)| self.project_label(dir, name, side));
        page(n, side, em, (whose.join(" · "), coming), marks, label.into_iter().collect(), cx)
            .when(lit && !orbiterm_ui::hand::own(), |d| d.border_color(c("accent")).shadow(vec![BoxShadow { color: ca("accent", 0.25), offset: Point::default(), blur_radius: px(14.0), spread_radius: px(0.0), inset: false }]))
    }

    /// What a note does under the pointer: a click opens it, a drag takes it along.
    pub(super) fn answering_tile(&self, face: Div, n: &Rc<Tile>, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = &n.note.id;
        let coming = self.coming.contains_key(id);
        let picked = self.picked.as_ref() == Some(id) && self.focus.is_focused(window) && window.last_input_was_keyboard();
        let aria = if coming { t("notes.tile.loading") } else { n.note.title.clone() };
        let (open, menu) = (id.clone(), id.clone());
        let (carried, press) = (Carried { id: id.clone(), press: self.press.clone(), grab: Rc::default() }, self.press.clone());
        face.id(SharedString::from(format!("note-{id}")))
            .group(TILE)
            .role(Role::ListItem)
            .aria_label(aria)
            .cursor(shape::pointer())
            .when(picked, |d| d.child(div().absolute().inset(px(-4.0)).border_1().border_color(c("accent"))))
            .transition(orbiterm_ui::motion::ms(200).only(&[Fading::Border, Fading::Shadow]))
            .when(!orbiterm_ui::hand::own(), |d| d.hover(|s| s.border_color(c("accent-soft"))))
            .on_click(move |_, _, cx| window::show(&open, cx))
            .on_mouse_down(MouseButton::Right, cx.listener(move |b, ev: &MouseDownEvent, window, cx| b.context_menu(&menu, ev.position, window, cx)))
            .when(self.scope.is_none() && self.found.is_none(), |d| {
                d.on_mouse_down(MouseButton::Left, move |ev, _, _| press.set(ev.position)).on_drag(carried, |c, at, window, cx| {
                    c.grab.set(at - (window.mouse_position() - c.press.get()));
                    cx.new(|_| c.clone())
                })
            })
    }

    fn ai_mark(&self, note: &Card) -> Option<AnyElement> {
        let tip = aibar::friend_did(&note.id).or_else(|| {
            let a = self.spark.as_ref().filter(|a| a.id == note.id && !aibar::kept(&a.id, a.at))?;
            let kind = if a.kind.is_empty() { "edit" } else { &a.kind };
            Some(tp(&format!("notes.ai.mark.{kind}"), &[("by", &a.by), ("when", &state::ago(a.at))]))
        })?;
        Some(icon("ai", glyph::sign(glyph::SPARKLE, 13.0).mb(pt(2.5)), c(if orbiterm_ui::hand::own() { "amber" } else { "accent-soft" }), tip))
    }

    fn project_label(&self, dir: &str, name: &str, side: f32) -> AnyElement {
        let gone = self.lost.contains(dir);
        if orbiterm_ui::hand::own() {
            // A line of its own at the foot, as a folder is written.
            let label = div().id("project").absolute().left_0().bottom_0().flex().items_center().gap(pt(5.0)).w(px(side)).h(pt(20.0)).px(pt(8.0)).bg(orbiterm_ui::hand::over_page(c("bg"))).text_size(crate::em(0.9)).text_color(c("sky"));
            let words = orbiterm_ui::one_line(name.to_owned()).when(gone, |d| d.line_through());
            let slash = div().flex_none().text_color(c("txt3")).child("/");
            return label.child(crate::panel::svg_icon(glyph::FOLDER, 16.0, c("sky"))).child(div().flex().min_w_0().child(words).child(slash)).tooltip(orbiterm_ui::tip(self.folder(dir))).into_any_element();
        }
        div()
            .id("project")
            .absolute()
            .left(pt(8.0))
            .bottom(pt(7.0))
            .flex()
            .items_center()
            .gap(pt(5.0))
            .max_w(px(side) - pt(16.0))
            .h(pt(18.0))
            .pl(pt(6.0))
            .pr(pt(7.0))
            .border_1()
            .border_color(crate::line())
            .bg(c("panel"))
            .text_size(crate::em(0.9))
            .text_color(c(if gone { "dim" } else { "txt2" }))
            .child(crate::panel::svg_icon(glyph::FOLDER, 11.0, c("accent-soft")))
            .child(orbiterm_ui::one_line(name.to_owned()).when(gone, |d| d.line_through()))
            .tooltip(orbiterm_ui::tip(self.folder(dir)))
            .into_any_element()
    }

    pub(super) fn new_square(&self, side: f32, cx: &mut Context<Self>) -> AnyElement {
        let project = self.projects.iter().find(|p| Some(&p.dir) == self.scope.as_ref());
        let short = t("notes.board.newShort");
        let own = orbiterm_ui::hand::own();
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
            .text_color(c(if own { "txt2" } else { "dim" }))
            .cursor(shape::pointer())
            .transition(orbiterm_ui::motion::ms(200).only(&[Fading::Border, Fading::Background]))
            .hover(move |s| if own { s.border_color(orbiterm_ui::hand::on()).bg(orbiterm_ui::hand::touch(0.05)).text_color(orbiterm_ui::hand::on()) } else { s.border_color(c("accent")).bg(ca("accent", 0.05)).text_color(c("hi")) })
            .role(Role::Button)
            .aria_label(short.clone())
            .on_click(cx.listener(|b, _, _, cx| b.new_note(cx)))
            .child(div().text_size(pt(if own { 24.0 } else { 30.0 })).line_height(pt(30.0)).when(own, |d| d.font_weight(FontWeight::BOLD)).text_color(c("accent")).child("+"))
            .child(short)
            .children(project.map(|p| div().text_size(crate::em(0.9)).text_color(c(if own { "sky" } else { "accent-soft" })).child(tp("notes.board.inProject", &[("name", &p.label)]))))
            .into_any_element()
    }

    pub(super) fn invite(&self, v: &Value, side: f32, cx: &mut Context<Self>) -> AnyElement {
        let text = |p: &str| v.pointer(p).and_then(Value::as_str).unwrap_or_default();
        let id = text("/id").to_owned();
        let title = secrets::veil(text("/title"));
        let or = |s: &str, key: &str| if s.is_empty() { t(key) } else { s.to_owned() };
        let words = tp("notes.invite.text", &[("name", &or(text("/owner/name"), "notes.invite.friend")), ("title", &or(&title, "notes.invite.aNote"))]);
        let busy = self.answering.contains(&id);
        let answer = |what: &'static str, accept: bool, cx: &mut Context<Self>| {
            let id = id.clone();
            let b = crate::topbtn(what, t(&format!("notes.invite.{what}")), accept);
            if busy { orbiterm_ui::controls::off(b) } else { b.on_click(cx.listener(move |b, _, window, cx| b.answer(id.clone(), accept, window, cx))) }
        };
        let (yes, no) = (answer("accept", true, cx), answer("decline", false, cx));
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
            .border_color(c(if orbiterm_ui::hand::own() { "warn" } else { "accent" }))
            .rounded(pt(8.0))
            .bg(orbiterm_ui::hand::wash(0.05))
            .text_color(c("txt"))
            .text_size(pt(12.0))
            .role(Role::ListItem)
            .aria_label(tp("notes.invite.aria", &[("title", &title)]))
            .child(div().child(words))
            .child(div().flex().gap(pt(6.0)).child(yes).child(no))
            .into_any_element()
    }
}
