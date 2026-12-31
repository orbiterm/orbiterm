//! The chip of a tab: its number and name and what its AI does and has used (the Mac's TabChip in Panes.swift, Windows' pages/tabs.js).
//! Sizes are the points and pixels main has there; a chip knows how wide it is, and what matters less goes first.

use crate::ui::scope::cpx;
use crate::ui::{self, c, ca, fmt, hand, one_line};
use crate::{accounts, head, marks};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_engine::view::SessionBrief;
use orbiterm_model::acct_chat::AcctMark;

/// The narrowest a chip gets, and the gap between two.
pub(super) const NARROWEST: f32 = 124.0;
pub(super) const GAP: f32 = 4.0;

pub(super) struct Chip<'a> {
    /// Its place in the row, from 0.
    pub place: usize,
    pub title: SharedString,
    pub front: bool,
    pub ended: bool,
    /// What its AI did, if one runs in it.
    pub brief: Option<&'a SessionBrief>,
    pub starred: bool,
    /// Only while the window's tabs use more than one Claude account.
    pub account: Option<AcctMark>,
    pub wide: f32,
    pub high: f32,
}

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A chip's line, ground and words.
struct Look {
    line: Hsla,
    ground: Hsla,
    ink: Hsla,
}

fn look(front: bool) -> Look {
    if !hand::own() {
        let ground = if front { ca("accent", 0.2) } else { black().opacity(0.28) };
        return Look { line: ca("accent", if front { 0.75 } else { 0.22 }), ground, ink: c(if front { "accent-soft" } else { "dim" }) };
    }
    match (front, hand::blocks()) {
        (true, true) => Look { line: hand::on(), ground: hand::on().opacity(0.24), ink: c("hi") },
        (true, false) => Look { line: c("accent"), ground: transparent_black(), ink: c("accent") },
        (false, _) => Look { line: ui::hair(), ground: transparent_black(), ink: c("txt3") },
    }
}

impl Chip<'_> {
    /// `field`: the name being typed. `star` and `close` are its two buttons' clicks.
    pub fn draw(self, field: Option<AnyElement>, star: Click, close: Click) -> Div {
        if cfg!(windows) { self.windows(field, close) } else { self.mac(field, star, close) }
    }

    fn status(&self) -> &str {
        self.brief.map_or("", |b| &b.status)
    }

    fn close(&self, click: Click) -> Stateful<Div> {
        div()
            .id("close")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .text_size(cpx(13.0))
            // A press on it doesn't take the tab along.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .aria_label(SharedString::from(tp("tabs.endTabN", &[("n", &(self.place + 1).to_string())])))
            .tooltip(ui::tip(t("tabs.endTab")))
            .on_click(click)
            .child("\u{d7}")
    }

    /// Everything by its place, as the Mac app lays its chips out.
    fn mac(self, field: Option<AnyElement>, star: Click, close: Click) -> Div {
        let at = |x: f32, y: f32, w: f32, h: f32| div().absolute().left(cpx(x)).top(cpx(y)).w(cpx(w.max(0.0))).h(cpx(h));
        let (w, h, has) = (self.wide, self.high, self.brief.is_some());
        let Look { line, ground, ink } = look(self.front);
        let own = hand::own();
        let busy = matches!(self.status(), "busy" | "waiting");
        // The star's place is kept whether it shows or not: the title never moves.
        let live = self.brief.is_some_and(|b| b.live);
        let right = w - if live { 50.0 } else { 26.0 };
        let counted = self.brief.filter(|_| w >= 230.0);
        let top = if counted.is_some() { h / 2.0 - 15.0 } else { (h - 15.0) / 2.0 };
        let disc_x = if busy { 22.0 } else { 10.0 };
        let title_x = if has { disc_x } else { 22.0 } + if self.account.is_some() { 19.0 } else { 0.0 };
        let name = if self.place < 9 { format!("{}  {}", self.place + 1, self.title) } else { self.title.to_string() };
        // AppKit sets a line of text a point over the middle of its place.
        let title = one_line(name).flex_1().px(cpx(2.0)).mt(cpx(-2.0)).text_color(ink).when(self.front, |d| d.font_weight(FontWeight::SEMIBOLD)).when(!has, |d| d.text_center());
        let used = self.brief.filter(|_| w >= 150.0).map(|b| (b, fmt::tokens(b.ctx as f64)));
        // Without room for a letter there is none, not half of one.
        let room = right - title_x - used.as_ref().map_or(0.0, |(_, n)| 62.0 + 6.0 * n.chars().count() as f32);
        let row = at(title_x, top, right - title_x, 15.0).flex().items_center();
        let row = row.child(if field.is_none() && room > 12.0 { title } else { div().flex_1() }).when_some(used, |d, (b, number)| {
            let used = div().flex_none().ml(cpx(8.0)).mr(cpx(2.0)).mt(cpx(-3.0)).text_size(cpx(10.0)).text_color(c("txt")).child(number);
            d.child(head::context(b, (44.0, 5.0)).ml(cpx(8.0))).child(used)
        });
        let account = self.account.as_ref().map(|a| at(disc_x, top, 15.0, 15.0).flex().items_center().id("account").tooltip(whose(a)).child(accounts::tab_disc(a, 15.0)));
        let starred = live.then(|| at(w - 45.0, (h - 24.0) / 2.0, 24.0, 24.0).child(self::star(self.starred, self.front, star)));
        let front = self.front;
        let line = div().absolute().inset_0().rounded(cpx(6.0)).border(cpx(1.0)).border_color(line).when(own && !front, |d| d.group_hover("tab", |s| s.border_color(ui::line())));
        let field = field.map(|f| at(6.0, (h - 18.0) / 2.0, (w - 30.0).max(40.0), 18.0).flex().items_center().px(cpx(2.0)).bg(black().opacity(0.55)).text_color(c("txt")).child(f)).map(head::name_field);
        div()
            .relative()
            .size_full()
            .rounded(cpx(6.0))
            .bg(ground)
            .when(own && !front, |d| d.group_hover("tab", |s| s.bg(hand::touch(0.0))))
            .text_size(cpx(11.0))
            .children(marks::dot(self.status(), 7.0, 1600).map(|d| d.absolute().left(cpx(10.0)).top(cpx(top + 4.0))))
            .children(account)
            .child(row)
            .children(counted.map(|b| at(12.0, h / 2.0, right - 12.0, 14.0).flex().items_center().overflow_hidden().text_size(cpx(10.0)).child(head::counts(b))))
            .children(starred)
            .child(at(w - 21.5, (h - 15.0) / 2.0, 16.0, 16.0).child(self.close(close).size_full().font_weight(FontWeight::MEDIUM).text_color(ink).when(own, |d| d.hover(|s| s.text_color(c("red"))))))
            .children(field)
            .child(line)
    }

    fn windows(self, field: Option<AnyElement>, close: Click) -> Div {
        let (front, title, own) = (self.front, self.title.clone(), hand::own());
        let Look { line, ground, ink } = look(front);
        let end = self.close(close).size(cpx(18.0)).rounded(cpx(4.0)).font_weight(FontWeight::NORMAL).cursor_pointer().opacity(hand::either(0.7, 1.0));
        // The context goes when the chip is 180 px or less inside.
        let used = self.brief.filter(|_| self.wide - 14.0 > 180.0).map(|b| {
            let row = div().flex().flex_none().items_center().gap(cpx(5.0)).text_size(cpx(10.0)).font_weight(FontWeight::NORMAL).text_color(c("txt"));
            row.child(head::context(b, (36.0, 5.0))).child(fmt::tokens(b.ctx as f64))
        });
        div()
            .flex()
            .items_center()
            .gap(cpx(6.0))
            .size_full()
            .pl(cpx(8.0))
            .pr(cpx(4.0))
            .rounded(cpx(6.0))
            .border(cpx(1.0))
            .border_color(line)
            .bg(ground)
            .text_size(cpx(11.0))
            .text_color(ink)
            .map(|d| if front { d.font_weight(FontWeight::SEMIBOLD) } else { d.group_hover("tab", |s| s.border_color(hand::rim(0.45)).text_color(c("txt")).bg(if own { hand::touch(0.0) } else { ground })) })
            .when(self.place < 9, |d| d.child(div().flex_none().map(|d| if own { d.text_color(c("amber")) } else { d.opacity(0.7) }).child((self.place + 1).to_string())))
            .children(marks::dot(self.status(), 7.0, 3200))
            .children(self.account.as_ref().map(|a| div().id("account").flex_none().tooltip(whose(a)).child(accounts::disc(a, 14.0))))
            .child(match field {
                Some(f) => div().flex_1().min_w(cpx(40.0)).h(cpx(18.0)).flex().items_center().px(cpx(4.0)).rounded(cpx(3.0)).border(cpx(1.0)).border_color(c("accent")).bg(black().opacity(0.55)).text_color(c("txt")).child(f).map(head::name_field),
                None => one_line(title).flex_1().when(self.ended, |d| d.opacity(0.55).line_through()),
            })
            .children(used)
            .child(end.hover(|s| if own { s.text_color(c("red")) } else { s.bg(hand::touch(0.25)).text_color(c("hi")).opacity(1.0) }))
    }
}

fn whose(a: &AcctMark) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static + use<> {
    ui::tip(tp("tabs.claudeAccount", &[("label", &a.label)]))
}

/// The star of a tab's chat on the Mac: always there on the front tab and on a favourite, which has it on a lit plate; else under the
/// pointer.
fn star(starred: bool, front: bool, click: Click) -> Stateful<Div> {
    let help = t(if starred { "tabs.favorite.remove" } else { "tabs.favorite.add" });
    let light = BoxShadow { color: ca("amber", 0.06), offset: point(px(0.0), px(0.0)), blur_radius: cpx(10.0), spread_radius: px(0.0), inset: false };
    let (mark, ink) = match (starred, hand::own()) {
        (true, false) => (marks::STAR_FILL, ui::mix(c("amber"), white(), 0.2)),
        (true, true) => (marks::STAR_FILL, c("amber")),
        (false, own) => (marks::STAR, c(if own { "txt3" } else { "accent-soft" })),
    };
    let plate = div().absolute().inset(cpx(1.0)).rounded(cpx(6.0)).border(cpx(1.0)).border_color(ca("amber", 0.45)).bg(ca("amber", 0.15)).shadow(vec![light]);
    div()
        .id("star")
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size_full()
        .when(!front && !starred, |d| d.invisible().group_hover("tab", |s| s.visible()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .aria_label(SharedString::from(help.clone()))
        .tooltip(ui::tip(help))
        .on_click(click)
        .when(starred && !hand::own(), |d| d.child(plate))
        .child(mark.draw(marks::cut(12.0, FontWeight::BOLD, 12.0, 1.4), ink))
}
