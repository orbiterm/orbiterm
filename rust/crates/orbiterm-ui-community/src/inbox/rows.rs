//! The list pane: the glass filter over it, a row of each kind with its picture, and the stacks.

use super::heroes::{env_face, env_tile, out, roof};
use super::items::{self, Filter, Item, Kind, find};
use super::model::Model;
use super::page::{Entry, InboxPage};
use super::parts::*;
use crate::common::upper;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::ease::ease_in_out;
use orbiterm_ui::fade::{Edge, faded};
use orbiterm_ui::glyphs;
use orbiterm_ui::hand::{self, Looks, Pieces, either};
use orbiterm_ui::motion::{ms, toward};
use orbiterm_ui::shape::{spaced, spaced_line, tabular};
use orbiterm_ui::{c, ca, em, icon, one_line};
use std::time::Duration;

/// Where a row stands: by itself, in an open stack, or as the card a closed one shows.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    List,
    Kid,
    Stack,
}

/// A picture `side` em wide with a sticker on its corner.
fn with_sub(side: f32, picture: impl IntoElement, corner: Option<AnyElement>) -> AnyElement {
    div().relative().size(em(side)).child(picture).children(corner.map(sub)).into_any_element()
}

fn icon_in(m: &Model, it: &Item, kid: bool, cx: &mut App) -> AnyElement {
    let side = if kid { 2.25 } else { 2.5 };
    let k = items::accent_of(it, m, cx);
    match it.kind {
        Kind::Release | Kind::Update => version_tile(&items::short_version(it.rel.as_ref().map_or("", |r| r.version.as_str()))).into_any_element(),
        Kind::Dev => dev_avatar(2.5, 1.5).into_any_element(),
        Kind::Comment => with_sub(side, av_tile(&items::comment_who(m, &it.v), 40.0, 8.0, 16.0, cx), Some(icon(BUBBLE, either(0.8125, 16.0 / orbiterm_ui::TEXT), c(either("accent", "amber"))).into_any_element())),
        // The art is larger than its place and stands out of it on every side.
        Kind::Badge => {
            let art = art_lit(it.v["id"].as_str().unwrap_or_default(), it.v["tier"].as_i64().unwrap_or(1), 2.875, Some((6.0, 0.55)), cx);
            div().relative().size(em(2.5)).child(div().absolute().top(em(-0.1875)).left(em(-0.1875)).size(em(2.875)).child(art)).into_any_element()
        }
        Kind::Level => metal_tile(k).text_size(em(0.9375)).child(roof()).child(div().relative().child(it.v["level"].as_i64().unwrap_or(1).to_string())).into_any_element(),
        Kind::Week => week_tile(it.v["place"].as_i64().unwrap_or(0)).into_any_element(),
        Kind::Goal => metal_tile(k).text_size(em(1.25)).child(glyphs::sign("emoji-trophy", "\u{1F3C6}", 24.0).relative()).into_any_element(),
        Kind::NoteInvite => with_sub(side, av_tile(&items::who(m, &it.v["owner"]), 40.0, 8.0, 16.0, cx), Some(pencil().into_any_element())),
        Kind::EnvInvite => {
            let face = env_face(&items::env_from(m, &it.v), 1.375, cx);
            let tile = env_tile(it.v["id"].as_str().unwrap_or_default(), it.v["title"].as_str().unwrap_or_default(), 2.5, false, cx);
            with_sub(side, tile, Some(face))
        }
        Kind::Stack => {
            let ring = |d: Div| d.absolute().shadow(vec![BoxShadow { spread_radius: px(2.0 * orbiterm_ui::scope::zoom()), ..shade(c("panel"), 0.0, 0.0) }]);
            let mut tiles: Vec<Div> = items::stack_people(m, it).iter().take(2).map(|p| if hand::own() { av_tile(p, 28.0, 7.0, 12.0, cx).absolute().bg(c("bg")) } else { ring(av_tile(p, 28.0, 7.0, 12.0, cx)) }).collect();
            // The first one lies on top of the second.
            let second = (tiles.len() > 1).then(|| tiles.remove(1).right(u(-2.0)).bottom(u(-2.0)));
            div().relative().size(em(side)).children(second).children(tiles.pop().map(|t| t.top(u(-2.0)).left(u(-2.0)))).into_any_element()
        }
        Kind::Friend => {
            let corner = match it.what.as_str() {
                "badge" if !it.v["badge"].is_null() => Some(art(it.v["badge"]["id"].as_str().unwrap_or_default(), it.v["badge"]["tier"].as_i64().unwrap_or(1), 1.375, cx)),
                "fire" => Some(glyphs::sign("emoji-flame", "\u{1F525}", 16.0).into_any_element()),
                "top" => Some(glyphs::sign("emoji-trophy", "\u{1F3C6}", 16.0).into_any_element()),
                "accepted" => Some(div().text_color(c("green")).font_weight(FontWeight::BOLD).child("\u{2713}").into_any_element()),
                _ => None,
            };
            with_sub(side, av_tile(&items::who(m, &it.v["who"]), side * 16.0, 8.0, 16.0, cx), corner)
        }
    }
}

/// The pencil on a note's invite, from the font the Mac takes it from; Windows finds its own.
fn pencil() -> Div {
    if hand::own() {
        return glyphs::sign("emoji-pen", "\u{270E}", 16.0);
    }
    div().when(cfg!(target_os = "macos"), |d| d.font_family("Helvetica").relative().top(u(1.0))).child("\u{270E}")
}

/// A small note under a row, in its colour.
fn chip(text: String, star: bool, k: &str, ground: f32, line: f32) -> Div {
    // The outer row lets the pill be as wide as its words, not the column.
    div().flex().child(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(em(0.25))
            .mt(u(7.0))
            .px(em(0.5))
            .py(em(0.125))
            .rounded_full()
            .bg(ca(k, ground))
            .shadow(vec![edge(ca(k, line))])
            .text_color(c(k))
            .text_size(u(11.0))
            .line_height(relative(1.45))
            .font_weight(FontWeight::BOLD)
            .when(hand::own(), |d| d.shadow(Vec::new()).as_word(c(k)))
            .when(star, |d| d.child(icon(STAR, either(0.6875, 8.0 / orbiterm_ui::TEXT), c(k))))
            .child(text),
    )
}

impl InboxPage {
    /// The filter: glass over the list, which blurs and fades under it.
    pub(super) fn bar(&self, cx: &mut Context<Self>) -> Div {
        let filters = self.filters(cx);
        let lit = items::unread_by(&self.items);
        let n = filters.len().max(1) as f32;
        let at = filters.iter().position(|f| *f == self.filter).unwrap_or(0) as f32;
        let thumb = toward("nf-thumb", at, Duration::from_millis(300), move |at| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(at / n))
                .w(relative(1.0 / n))
                .rounded_full()
                .bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.46), 0.0), linear_color_stop(ca("accent", 0.28), 1.0)))
                .shadow(vec![shade(ca("accent", 0.28), 4.0, 12.0), edge(orbiterm_ui::hand::rim(0.55)), line_in(Hsla::from(rgb(0xffe2be)).opacity(0.32), 1.0)])
                .into_any_element()
        })
        .curve(orbiterm_ui::ease::spring)
        .calm();
        let choice = |(i, f): (usize, Filter)| {
            let on = f == self.filter;
            let dot_on = f != Filter::All && lit.contains_key(f.key());
            let label = t(&format!("inbox.filter.{}", f.key()));
            div()
                .id(("nf-seg", i))
                .flex()
                .flex_1()
                .relative()
                .items_center()
                .justify_center()
                .gap(em(0.375))
                .h(em(1.875))
                .px(em(0.5))
                .rounded_full()
                .cursor_pointer()
                .text_size(em(0.8125))
                .font_weight(either(FontWeight::SEMIBOLD, FontWeight::NORMAL))
                .text_color(c(if on { "hi" } else { "txt2" }))
                .when(!hand::own(), |d| d.transition(ms(150).calm()))
                .hover(move |s| match (hand::own(), on) {
                    (false, _) => s.text_color(c("hi")),
                    (_, false) => s.bg(hand::touch(0.0)).text_color(hand::on()),
                    _ => s,
                })
                .when(on && hand::own(), |d| d.text_color(hand::on()).font_weight(FontWeight::BOLD).as_chosen_word())
                .when(i > 0 && hand::own(), |d| d.border_l_1().border_color(orbiterm_ui::hair()))
                .role(Role::RadioButton)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .aria_label(if dot_on { format!("{label}, {}", t("inbox.srNew")) } else { label.clone() })
                .child(label)
                .when(dot_on, |d| d.child(dot(0.375, 0.9)))
                .on_click(cx.listener(move |this, _, _, cx| this.set_filter(f, cx)))
        };
        if hand::own() {
            let seg = div().id("nf-seg").occlude().role(Role::RadioGroup).aria_label(t("inbox.show")).flex().children(filters.into_iter().enumerate().map(choice));
            return div().absolute().top_0().left_0().right_0().pt(em(0.75)).px(em(0.75)).child(seg);
        }
        let glass = Hsla::from(rgb(0xffecd6));
        let seg = div()
            .id("nf-seg")
            .occlude()
            .role(Role::RadioGroup)
            .aria_label(t("inbox.show"))
            .p(em(0.1875))
            .rounded_full()
            .bg(ca("glass-top", 0.55))
            .shadow(vec![shade(black().opacity(0.35), 8.0, 24.0), edge(glass.opacity(0.06)), line_in(glass.opacity(0.13), 1.0)])
            .child(div().relative().flex().child(thumb).children(filters.into_iter().enumerate().map(choice)))
            .backdrop(20.0, 1.6, px(999.0));
        let ground = ca("panel", 0.86);
        // A blur can't grow faint by itself: over the lower part, which comes out of it, a few stripes each fainter than the last.
        let stripes = (0..4).map(|i| {
            let stripe = div().size_full().backdrop(6.0, 1.0, px(0.0));
            div().absolute().left_0().right_0().top(relative(0.62 + 0.095 * i as f32)).h(relative(0.095)).opacity(0.875 - 0.25 * i as f32).child(stripe)
        });
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .child(div().absolute().top_0().left_0().right_0().h(relative(0.62)).backdrop(6.0, 1.0, px(0.0)))
            .children(stripes)
            .child(
                faded(div().pt(em(0.75)).px(em(0.75)).pb(em(1.25)).bg(linear_gradient(180.0, linear_color_stop(ground, 0.55), linear_color_stop(ground.opacity(0.0), 1.0))).child(seg))
                    .edge(Edge::Bottom, |long| long * 0.38),
            )
    }

    fn row(&self, it: &Item, place: Place, ix: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let (kid, stack) = (place == Place::Kid, place == Place::Stack);
        let (title, prev, voted, k, picture) = self.with_model(cx, |m, cx| {
            let title = items::title_of(m, it, cx);
            let prev = items::prev_of(m, it, cx);
            let r = it.rel.as_ref();
            let voted = it.kind == Kind::Release && crate::notes::arrange(r.map_or("", |r| r.notes.as_str()), &m.votes_for(r.map_or("", |r| r.version.as_str()))).0.iter().any(|l| l.voted);
            (title, prev, voted, items::accent_of(it, m, cx), icon_in(m, it, kid, cx))
        });
        let more = if it.kind == Kind::Comment { items::comment_more(it) } else { String::new() };
        let label = format!("{}{title}. {prev}{}{}", if it.unread { format!("{}. ", t("inbox.unread")) } else { String::new() }, if more.is_empty() { String::new() } else { format!(". {more}") }, if it.at > 0.0 { format!(". {}", items::full_time(it.at)) } else { String::new() });
        // A stack has a frame of its own: no line above it. The last one of an open stack ends its branch.
        let next = self.entries.get(ix + 1);
        let (before_stack, last) = (matches!(next, Some(Entry::Closed(_))), !matches!(next, Some(Entry::Kid(_))));
        // In a narrow window the list marks nothing: what is picked is read in its place.
        let on = self.sel.as_deref() == Some(it.id.as_str()) && (place != Place::List || !self.narrow);
        let panel = c("panel");
        let over = move |color: Hsla| if stack { panel.blend(color) } else { color };
        let id = it.id.clone();
        let own = hand::own();
        // Two lines where one is too short: these letters are wider.
        let name = if own { div().line_clamp(2).child(title.clone()) } else { spaced_line(&title, -0.005) };
        let head = div()
            .flex()
            .items_baseline()
            .gap(em(0.5))
            .child(name.flex_1().min_w_0().text_size(em(0.9375)).line_height(relative(1.3)).text_color(if own && on { hand::picked_ink() } else { c(if it.unread { "hi" } else { "txt" }) }).when(own && !on, |d| d.group_hover("nf-row", |s| s.text_color(hand::on()))).font_weight(FontWeight(match (own, it.unread) {
                (true, true) => 700.0,
                (true, false) => 400.0,
                (_, true) => 650.0,
                _ => 500.0,
            })))
            .child(div().flex_none().text_color(c("txt3")).text_size(em(0.75)).font_features(tabular()).child(items::row_time(it.at)));
        div()
            .id(("nf-row", ix))
            .group("nf-row")
            .relative()
            .flex()
            .w_full()
            .items_start()
            .gap(em(0.625))
            .pt(u(11.0))
            .pb(em(0.75))
            .pr(em(0.75))
            .pl(em(match (kid, hand::characters(), hand::blocks()) {
                (true, true, _) => 1.5,
                (true, _, true) => 0.75,
                (true, ..) => 1.125,
                _ => 0.375,
            }))
            .when(kid && hand::blocks(), |d| d.ml(em(0.75)))
            .rounded(em(0.875))
            .cursor_pointer()
            .role(Role::ListItem)
            .aria_label(label)
            .map(|d| match (on, stack) {
                (true, _) if own => d.as_your_row(),
                (_, true) if own => d.as_row().border_1().border_color(orbiterm_ui::hair()).hover(|s| s.as_row_over()),
                _ if own => d.as_row().when(it.unread && hand::blocks(), |d| d.bg(ca("accent", 0.09))).when(!before_stack, |d| d.children(hand::under_row())).hover(|s| s.as_row_over()),
                (true, _) => d
                    .bg(linear_gradient(180.0, linear_color_stop(over(k.opacity(0.22)), 0.0), linear_color_stop(over(k.opacity(0.11)), 1.0)))
                    .shadow(vec![edge(k.opacity(0.4)), line_in(warm_white(0.08), 1.0)]),
                (_, true) => d.bg(over(ca("glass-top", 0.42))).shadow(vec![edge(orbiterm_ui::hand::rim(0.14)), line_in(warm_white(0.07), 1.0)]).hover(move |s| s.bg(over(ca("glass-top", 0.6)))),
                _ => d.transition(ms(120).only(&[Fading::Background]).calm()).hover(|s| s.bg(orbiterm_ui::hand::touch(0.07))),
            })
            .when(own && kid, |d| d.children(branch(last)))
            .child(div().flex_none().size(em(0.5)).mt(em(1.0)).when(it.unread, |d| d.child(dot(0.5, 0.85).when(hand::blocks(), |d| d.bg(hand::on())))))
            .child(div().flex_none().size(em(if kid { 2.25 } else { 2.5 })).child(picture))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pt(u(1.0))
                    .child(head)
                    .when(!prev.is_empty(), |d| d.child(div().mt(u(3.0)).text_color(c("txt2")).text_size(em(0.8125)).line_height(relative(1.4)).line_clamp(2).text_ellipsis().child(prev)))
                    .when(voted, |d| d.child(chip(t("inbox.voted"), true, "amber", 0.12, 0.38)))
                    .when(!more.is_empty(), |d| d.child(chip(format!("+{}", it.more), false, "accent", 0.14, 0.45))),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.click_row(id.clone(), window, cx)))
    }

    /// A row that moves in: the first ones as the page opens, one after the other, an opened stack's from under it, and what comes
    /// while you look, a warm light crossing it once.
    fn moving(&self, it: &Item, ix: usize, row: Div) -> AnyElement {
        let came = self.came.as_ref().filter(|(at, ids)| at.elapsed() < Duration::from_millis(1500) && (ids.contains(&it.id) || it.kids.iter().any(|k| ids.contains(&k.id))));
        let name = |part: &str| ElementId::from(SharedString::from(format!("nf-{part}-{}", it.id)));
        if came.is_some() {
            let light = |from: f32, to: f32| div().flex_1().h_full().bg(linear_gradient(90.0, linear_color_stop(ca("accent", from), 0.0), linear_color_stop(ca("accent", to), 1.0)));
            let sweep = Animation::new(Duration::from_millis(1400)).with_easing(|t| out(((t * 1.4 - 0.2) / 1.2).clamp(0.0, 1.0)));
            let light = div().absolute().top_0().h_full().w_full().flex().child(light(0.0, 0.28)).child(light(0.28, 0.0)).with_animation(name("light"), sweep, |d, t| d.left(relative(2.0 * t - 1.0)));
            let row = row.relative().child(div().absolute().top_0().bottom_0().left(em(0.5)).right(em(0.5)).overflow_hidden().child(light));
            return row.with_animation(name("arrive"), Animation::new(Duration::from_millis(480)).with_easing(out), |d, t| d.opacity(t).top(em(-0.75 * (1.0 - t)))).into_any_element();
        }
        if let Some((place, _)) = self.unfolded.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_millis(900)).and_then(|(id, _)| find(&self.items, id)).and_then(|g| g.kids.iter().enumerate().find(|(_, k)| k.id == it.id)) {
            let (wait, long) = (place.min(10) as f32 * 40.0, 340.0);
            let drop = Animation::new(Duration::from_millis((wait + long) as u64)).with_easing(move |t| out(((t * (wait + long) - wait) / long).clamp(0.0, 1.0)));
            return row.relative().with_animation(name("kid"), drop, |d, t| d.opacity(t).top(em(-0.625 * (1.0 - t)))).into_any_element();
        }
        if ix < 12 && self.born.elapsed() < Duration::from_millis(600) {
            return crate::common::arrive(name("in"), ix as u64 * 24, row).into_any_element();
        }
        row.into_any_element()
    }

    pub(super) fn render_entry(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(e) = self.entries.get(ix).cloned() else { return div().into_any_element() };
        // The first row under a heading stands right at it, the others a little apart.
        let under_heading = matches!(ix.checked_sub(1).and_then(|i| self.entries.get(i)), Some(Entry::Section(..) | Entry::Pad));
        let gap = if hand::characters() { 0.0 } else { either(0.125, 0.3125) };
        let pad = || div().px(em(0.5)).when(!under_heading, |d| d.pt(em(gap)));
        let item = |id: &str| find(&self.items, id).cloned();
        match e {
            Entry::Pad => div().h(em(either(3.75, 0.25))).into_any_element(),
            Entry::End => div().h(em(1.5)).into_any_element(),
            Entry::Section(s, n) => section(&s, n, ix == 1).into_any_element(),
            Entry::Row(id) | Entry::Kid(id) => {
                let place = if matches!(self.entries[ix], Entry::Kid(_)) { Place::Kid } else { Place::List };
                let Some(it) = item(&id) else { return div().into_any_element() };
                let row = pad().child(self.row(&it, place, ix, cx));
                self.moving(&it, ix, row)
            }
            Entry::Closed(id) => {
                let Some(it) = item(&id) else { return div().into_any_element() };
                let plate = |side: f32, bottom: f32, k: f32| {
                    div()
                        .absolute()
                        .left(em(side))
                        .right(em(side))
                        .bottom(em(bottom))
                        .h(em(1.5))
                        .rounded_b(em(0.75))
                        .opacity(k)
                        .bg(c("panel").blend(ca("glass-top", 0.5)))
                        .shadow(vec![edge(orbiterm_ui::hand::rim(0.1)), line_in(ca("accent", 0.22), -1.0)])
                };
                // The lines of the ones under it.
                let under = |side: f32, bottom: f32| div().absolute().left(em(side)).right(em(side)).bottom(em(bottom)).h(em(0.4375)).border_1().border_t_0().border_color(orbiterm_ui::hair());
                if hand::own() {
                    let row = pad().child(div().relative().pb(em(0.875)).child(under(0.5, 0.4375)).child(under(1.125, 0.0)).child(self.row(&it, Place::Stack, ix, cx)));
                    return self.moving(&it, ix, row);
                }
                let row = pad().child(div().relative().pb(em(0.875)).child(plate(0.5, 0.4375, 1.0)).child(plate(1.125, 0.0, 0.55)).child(self.row(&it, Place::Stack, ix, cx)));
                self.moving(&it, ix, row)
            }
            Entry::Head(id) => match item(&id) {
                Some(it) => pad().child(self.stack_head(&it, ix, cx)).into_any_element(),
                None => div().into_any_element(),
            },
            Entry::Plain(text) => div().mt(em(3.5)).mx(em(1.5)).text_center().text_color(c("txt3")).text_size(em(0.8125)).child(text).into_any_element(),
            Entry::Skeleton => skeleton(cx.reduce_motion()).into_any_element(),
        }
    }

    /// Over an open stack: its name, and the way to fold it again.
    fn stack_head(&self, it: &Item, ix: usize, cx: &mut Context<Self>) -> Div {
        let title = self.with_model(cx, |m, cx| items::title_of(m, it, cx));
        let on = self.sel.as_deref() == Some(it.id.as_str());
        let (pick, fold) = (it.id.clone(), it.id.clone());
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(em(0.5))
            .pt(em(0.25))
            .pr(em(0.375))
            .pb(em(0.25))
            .pl(em(0.75))
            .child(
                div()
                    .id(("nf-head", ix))
                    .flex()
                    .items_center()
                    .min_w_0()
                    .h(em(1.75))
                    .px(em(0.625))
                    .rounded(em(0.5))
                    .cursor_pointer()
                    .aria_label(title.clone())
                    .text_size(em(0.8125))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(either("hi", "amber")))
                    .when(on, |d| d.bg(orbiterm_ui::hand::pick(0.12)))
                    .hover(|s| s.bg(orbiterm_ui::hand::touch(0.12)))
                    .child(one_line(title))
                    .on_click(cx.listener(move |this, _, window, cx| this.click_row(pick.clone(), window, cx))),
            )
            .child(
                div()
                    .id(("nf-less", ix))
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(em(1.375))
                    .px(em(0.5))
                    .rounded_full()
                    .cursor_pointer()
                    .text_color(c("txt2"))
                    .text_size(u(11.0))
                    .font_weight(FontWeight::BOLD)
                    .map(|d| if hand::own() { d.as_key().hover(|s| s.as_key_over()) } else { d.bg(warm_white(0.08)).hover(|s| s.bg(warm_white(0.14)).text_color(c("hi"))) })
                    .aria_label(t("inbox.stack.less"))
                    .child(t("inbox.stack.less"))
                    .on_click(cx.listener(move |this, _, _, cx| this.fold(&fold, cx))),
            )
    }
}

/// The branch an open stack's rows hang on, in LuNiZz: down their left side, with an arm to each.
fn branch(last: bool) -> Vec<Div> {
    if !hand::characters() {
        return Vec::new();
    }
    let ink = || div().absolute().left(em(0.75)).bg(hand::tree());
    let down = ink().top_0().w(u(1.0)).map(|d| if last { d.h(u(29.0)) } else { d.bottom_0() });
    vec![down, ink().top(u(29.0)).w(em(0.625)).h(u(1.0))]
}

fn section(key: &str, new: usize, first: bool) -> Div {
    if let Some(name) = hand::section(&upper(&t(&format!("inbox.sec.{key}")))) {
        let new = (new > 0).then(|| div().text_color(c("txt3")).child(tp("inbox.newCount", &[("n", &new.to_string())])));
        return div().flex().w_full().items_center().justify_between().pt(em(if first { 0.25 } else { 1.125 })).pr(em(1.25)).pb(em(0.375)).pl(em(0.875)).text_size(u(12.0)).child(name).children(new);
    }
    div()
        .flex()
        .w_full()
        .items_baseline()
        .justify_between()
        .pt(em(if first { 0.25 } else { 1.125 }))
        .pr(em(1.25))
        .pb(em(0.375))
        .pl(em(1.875))
        .text_size(u(11.0))
        .child(spaced(&upper(&t(&format!("inbox.sec.{key}"))), 0.1).text_color(c("accent-soft")).font_weight(FontWeight::BOLD))
        .when(new > 0, |d| d.child(spaced(&tp("inbox.newCount", &[("n", &new.to_string())]), 0.04).text_color(c("txt3")).font_weight(FontWeight::SEMIBOLD)))
}

/// The rows' shapes while the list loads, breathing.
fn skeleton(still: bool) -> AnyElement {
    let bone = || div().bg(orbiterm_ui::hand::bone(0.12));
    let row = move |_| {
        if hand::own() {
            let line = |high: f32, wide: f32| div().relative().h(u(high)).w(relative(wide)).child(hand::dashes().absolute().top(relative(0.5)).left_0());
            let lines = div().flex_1().min_w_0().pt(u(3.0)).child(line(15.0, 0.55)).child(line(12.0, 0.85).mt(em(0.5)));
            let tile = div().size(em(2.5)).flex_none().border_1().border_color(orbiterm_ui::hair());
            return div().relative().flex().w_full().gap(em(0.625)).pt(u(11.0)).pb(em(0.75)).pr(em(0.75)).pl(em(0.375)).as_row().children(hand::under_row()).child(div().w(em(0.5))).child(tile).child(lines);
        }
        let lines = div().flex_1().min_w_0().pt(u(3.0)).child(bone().h(u(15.0)).w(relative(0.55)).rounded(em(0.375))).child(bone().mt(em(0.5)).h(em(0.75)).w(relative(0.85)).rounded(em(0.375)));
        div().flex().w_full().gap(em(0.625)).pt(u(11.0)).pb(em(0.75)).pr(em(0.75)).pl(em(0.375)).child(div().w(em(0.5))).child(bone().size(em(2.5)).rounded(em(0.75))).child(lines)
    };
    let rows = div().id("nf-skel").w_full().px(em(0.5)).flex().flex_col().gap(em(0.125)).role(Role::Status).aria_label(t("inbox.loading")).children((0..3).map(row));
    if still {
        return rows.into_any_element();
    }
    let breath = Animation::new(Duration::from_millis(1400)).repeat().with_max_fps(20.0).with_easing(|t| ease_in_out(1.0 - (2.0 * t - 1.0).abs()));
    rows.with_animation("nf-breath", breath, |d, t| d.opacity(1.0 - 0.55 * t)).into_any_element()
}
