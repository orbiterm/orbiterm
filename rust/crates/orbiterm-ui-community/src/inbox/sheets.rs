//! The reading pane: each kind its own sheet.

use super::acts::Act;
use super::heroes::{bow, emblem, env_face, env_tile, hero, molten_version, out};
use super::hooks;
use super::items::{self, Item, Kind, Who, find};
use super::page::InboxPage;
use super::parts::*;
use crate::common::{arrive, bold, cap, marked, since};
use crate::{notes, rich};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::glyphs;
use orbiterm_ui::gradient::{self, Far};
use orbiterm_ui::hand::{self, Pieces, either};
use orbiterm_ui::person::{Mark, admin_mark};
use orbiterm_ui::tagged::quoted;
use orbiterm_ui::{c, ca, em, icon};
use std::time::Duration;

/// The big heading under a hero: what it is, and its tier or rank in its own colour.
fn big(what: &str, own: &str, k: Hsla) -> Div {
    let what = if own.is_empty() { what.to_owned() } else { format!("{what} ") };
    heading(&[(&what, c("hi")), (own, k)], -0.02).font_weight(FontWeight::EXTRA_BOLD).mt(em(1.5)).text_size(em(2.0)).line_height(relative(1.1))
}

fn title_line(text: &str) -> Div {
    heading(&[(text, c("hi"))], -0.015).mt(em(1.5)).text_size(em(1.625)).line_height(relative(1.25))
}

fn line() -> Div {
    div().flex().flex_wrap().items_center().gap_x(em(0.75)).gap_y(em(0.5)).mt(em(0.625)).text_color(c("txt2")).text_size(em(0.875))
}

fn actions() -> Div {
    div().flex().flex_wrap().gap(em(0.625)).mt(em(2.0))
}

fn card(line: Hsla) -> Div {
    raised(1.0, line).flex().gap(em(1.0)).px(em(1.0)).py(em(0.875))
}

fn next_box() -> Div {
    raised(0.875, ca("accent", 0.14)).mt(em(1.0)).px(em(1.0)).py(em(0.75)).text_color(c("txt2")).text_size(em(0.875)).line_height(relative(1.5))
}

fn bar(share: f32, k: Hsla) -> Div {
    if let Some(bar) = hand::bar(share, k, hand::RAIL) {
        return div().mt(em(0.5)).h(u(8.0)).child(bar);
    }
    let fill = div().h_full().w(relative(share.clamp(0.0, 1.0))).rounded_full().shadow(vec![shade(k.opacity(0.7), 0.0, 8.0)]).bg(linear_gradient(90.0, linear_color_stop(k.opacity(0.7), 0.0), linear_color_stop(k, 1.0)));
    div().mt(em(0.5)).h(em(0.375)).rounded_full().bg(warm_white(0.08)).overflow_hidden().child(fill)
}

/// The cards under a heading, coming in one after the other.
fn moments(id: &str, cards: Vec<Div>) -> Div {
    let each = cards.into_iter().enumerate().map(|(i, card)| arrive(SharedString::from(format!("nf-card-{i}-{id}")), i as u64 * 50, card));
    div().flex().flex_col().gap(em(0.625)).mt(em(1.25)).children(each)
}

/// One line of an update as a tile, what you voted for lit in amber.
fn tile(i: usize, l: &notes::Line) -> Div {
    let (topic, rest) = notes::parts(&l.text);
    let amber = c("amber");
    let base = if hand::own() {
        div().border_1().border_color(if l.voted { amber } else { orbiterm_ui::hair() })
    } else if l.voted {
        let light = vec![(0.0, amber.opacity(0.16)), (0.6, warm_white(0.03)), (1.0, warm_white(0.03))];
        div()
            .rounded(em(1.0))
            .shadow(vec![shade(amber.opacity(0.1), 0.0, 24.0)])
            .child(gradient::radial((0.0, 0.0), Far::Parts(1.3, 1.0), light, 16.0 * orbiterm_ui::TEXT / 16.0))
            .child(div().absolute().inset_0().rounded(em(1.0)).shadow(vec![edge(amber.opacity(0.55)), line_in(warm_white(0.07), 1.0)]))
    } else {
        raised(1.0, ca("accent", 0.14))
    };
    let voted = l.voted.then(|| {
        let tag = div()
            .flex()
            .items_center()
            .gap(u(5.0))
            .px(em(0.5))
            .py(em(0.25))
            .rounded(em(0.375))
            .bg(amber)
            .text_color(c("ink"))
            .font_family(orbiterm_ui::sysmono())
            .text_size(em(0.625))
            .line_height(relative(1.0))
            .font_weight(FontWeight::BOLD)
            .when(hand::own(), |d| d.text_size(u(11.0)).as_word(amber))
            .child(icon(STAR, either(0.625, 8.0 / orbiterm_ui::TEXT), either(c("ink"), amber)))
            .child(orbiterm_ui::shape::spaced(&t("inbox.votedCaps"), either(0.1, 0.04)));
        div().relative().flex().mb(em(0.625)).child(tag)
    });
    base.relative()
        .w_full()
        .p(em(1.0))
        .pb(em(1.125))
        .children(voted)
        .when(!topic.is_empty(), |d| d.child(div().relative().mb(em(0.375)).text_color(c(either("accent-soft", "sky"))).text_size(em(0.8125)).font_weight(FontWeight::BOLD).child(topic.to_owned())))
        .child(div().relative().text_color(c("txt")).text_size(em(0.875)).line_height(relative(1.5)).child(rich::text(("nf-tile", i), &cap(rest))))
}

/// One of a badge's tiers that you hold: a coin of its metal, joined to the one before it.
fn step(first: bool, now: bool, k: Hsla, name: String, need: String) -> Div {
    let shine = vec![(0.0, k.blend(white().opacity(0.53))), (0.45, k), (1.0, k)];
    let round = div().absolute().top(px(-5.0)).left(px(-5.0)).right(px(-5.0)).bottom(px(-5.0)).rounded_full().border_2().border_color(k);
    let own = hand::own();
    let coin = div()
        .relative()
        .size(em(either(1.75, 1.5)))
        .when(own, |d| d.my(em(0.125)).border_1().border_color(k).bg(if now { k.into() } else { checkerboard(k, 1.0) }))
        .rounded_full()
        .when(!own, |d| {
            d.bg(k)
                .shadow(vec![shade(k.opacity(0.45), 0.0, 12.0)])
                .child(gradient::radial((0.35, 0.3), Far::Corner, shine, 14.0 * orbiterm_ui::TEXT / 16.0))
                .child(div().absolute().inset_0().rounded_full().shadow(vec![line_in(black().opacity(0.25), -2.0)]))
                .when(now, |d| d.child(round))
        });
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .max_w(em(6.0))
        .min_w_0()
        .items_center()
        .gap(em(0.375))
        .when(!first, |d| d.child(div().absolute().top(em(0.875)).left(relative(-0.5)).right(relative(0.5)).mx(em(0.875)).map(|d| if own { d.h(px(1.0)).bg(k) } else { d.h(px(2.0)).bg(linear_gradient(90.0, linear_color_stop(k.opacity(0.5), 0.0), linear_color_stop(k.opacity(0.9), 1.0))) })))
        .text_size(em(0.75))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if now { either(c("hi"), hand::on()) } else { c("txt") })
        .child(coin)
        .child(name)
        .when(!need.is_empty(), |d| d.child(div().text_color(c("txt3")).text_size(u(10.0)).font_weight(FontWeight::MEDIUM).child(need)))
}

/// What a badge's tier asks for, in its unit ("5 h", "30 days"); nothing where its name says it already.
fn threshold(b: &serde_json::Value, i: usize) -> String {
    let (Some(v), Some(unit)) = (b["ladder"][i].as_f64(), b["unit"].as_str()) else { return String::new() };
    if matches!(b["id"].as_str(), Some("tenure" | "idea")) {
        return String::new();
    }
    let amount = |n: f64, unit: &str| tp(&format!("inbox.unit.{unit}"), &[("count", &(n as i64).to_string()), ("n", &items::num(n as i64))]);
    match unit {
        "h" => amount((v / 3600.0).round(), "h"),
        "days" if v >= 86400.0 => amount((v / 86400.0).round(), "day"),
        u => amount(v, u.trim_end_matches('s')),
    }
}

impl InboxPage {
    /// A button of a sheet that does `act`; one still on its way is dimmed.
    fn button(&self, id: impl Into<ElementId>, label: impl Into<SharedString>, look: Pill, act: Act, cx: &mut Context<Self>) -> Stateful<Div> {
        let off = act.key().is_some_and(|k| self.busy.contains(&k));
        if off {
            return pill_off(id, label, look);
        }
        pill_btn(id, label, look).on_click(cx.listener(move |this, _, window, cx| this.act(act.clone(), window, cx)))
    }

    pub(super) fn detail_pane(&mut self, narrow: bool, k: Option<Hsla>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let k = k.unwrap_or_else(|| c("accent"));
        let it = self.sel.as_ref().and_then(|s| find(&self.items, s)).cloned();
        let back = (narrow && self.reading).then(|| div().absolute().top(em(0.75)).left(em(0.75)).child(self.button("nf-back", format!("\u{2039} {}", t("inbox.title")), Pill::Glass, Act::Back, cx)));
        // In a narrow window the sheet stands under the way back, which stays where it is.
        let (side, top, foot) = if narrow { (1.25, 0.75 + 2.25 + 1.0, 2.5) } else { (2.5, 1.75, 3.0) };
        let sheet = it.map(|it| {
            let sheet = div().child(self.sheet(&it, k, window, cx));
            let id = SharedString::from(format!("nf-sheet-{}", it.id));
            if narrow {
                let push = Animation::new(Duration::from_millis(280)).with_easing(out);
                return sheet.relative().with_animation(id, push, |d, t| d.opacity(t).left(em(2.0 * (1.0 - t)))).into_any_element();
            }
            arrive(id, 0, sheet).into_any_element()
        });
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .when(!hand::own(), |d| d.bg(ca("glass-top", 0.1)).child(gradient::spot(k.opacity(0.15), (0.5, -0.08), Far::Parts(1.1, 0.55), 0.62)))
            .child(
                div()
                    .id("nf-detail")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.detail)
                    .scroll_bar(orbiterm_ui::scroll::thin())
                    .role(Role::Region)
                    .aria_label(t("inbox.one"))
                    .child(div().max_w(em(46.0)).mx_auto().px(em(side)).pt(em(top)).pb(em(foot)).children(sheet)),
            )
            .children(back)
            .into_any_element()
    }

    fn sheet(&mut self, it: &Item, k: Hsla, window: &mut Window, cx: &mut Context<Self>) -> Div {
        match it.kind {
            Kind::Release | Kind::Update => self.release_sheet(it, k, cx),
            Kind::Dev => self.dev_sheet(it, k, cx),
            Kind::Comment => self.comment_sheet(it, k, cx),
            Kind::Badge => self.badge_sheet(it, k, cx),
            Kind::Level => self.level_sheet(it, k, cx),
            Kind::Week => self.week_sheet(it, k, window, cx),
            Kind::Friend => self.friend_sheet(it, k, cx),
            Kind::Stack => self.stack_sheet(it, k, cx),
            Kind::Goal => self.goal_sheet(it, k, cx),
            Kind::NoteInvite => self.note_invite_sheet(it, k, cx),
            Kind::EnvInvite => self.env_invite_sheet(it, cx),
        }
    }

    fn release_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> Div {
        let upd = it.kind == Kind::Update;
        let rel = it.rel.clone().unwrap_or_default();
        let voted = if upd { Vec::new() } else { self.model.read(cx).votes_for(&rel.version) };
        let (mut top, more) = notes::arrange(&rel.notes, &voted);
        let n = top.len() + more.len();
        if top.is_empty() {
            top.push(notes::Line { text: t("inbox.release.fixes"), voted: false });
        }
        let amber = c("amber");
        let kind = if upd { t("inbox.release.eyebrow.update") } else if rel.build > 0 { tp("inbox.release.eyebrow.build", &[("build", &rel.build.to_string())]) } else { t("inbox.release.eyebrow") };
        let state = if upd {
            [note_pill(None, t("inbox.release.notInstalled"), amber), div().child(t("inbox.release.restart"))]
        } else {
            [note_pill(Some(CHECK), t("inbox.release.installed"), amber), div().child(tp("inbox.release.came", &[("ago", &since(it.at)), ("count", &n.to_string())]))]
        };
        let tiles = top.iter().enumerate().map(|(i, l)| div().flex().child(arrive(SharedString::from(format!("nf-tile-{i}-{}", it.id)), 60 + i as u64 * 50, tile(i, l))));
        let rest = more.iter().enumerate().map(|(i, l)| {
            let (topic, rest) = notes::parts(&l.text);
            div()
                .relative()
                .pl(em(1.25))
                .py(em(0.5))
                .when(i > 0, |d| if hand::own() { d.child(hand::dashes().absolute().top_0().left_0()) } else { d.border_t_1().border_color(ca("accent", 0.14)) })
                .text_color(c("txt"))
                .text_size(em(0.875))
                .line_height(relative(1.5))
                .child(if hand::own() { div().absolute().top(em(0.5)).left(em(0.125)).text_color(c("accent")).child("-") } else { div().absolute().top(em(1.05)).left(em(0.375)).size(em(0.3125)).rounded_full().bg(amber) })
                .child(rich::led(("nf-rest", i), topic, rest))
        });
        let busy = upd && self.st.updating.is_some();
        let update = upd.then(|| {
            if busy {
                return pill_off("nf-update", t("inbox.release.updating"), Pill::Main);
            }
            self.button("nf-update", t("inbox.release.updateNow"), Pill::Main, Act::Update, cx)
        });
        let vote = hooks::get(cx).open_roadmap.is_some().then(|| self.button("nf-vote", t("inbox.release.vote"), Pill::Glass, Act::Roadmap, cx));
        div()
            .child(eyebrow(&kind, it.at, k))
            .child(div().mt(em(1.5)).text_color(c("txt2")).text_size(em(1.0)).font_weight(FontWeight::SEMIBOLD).child("Orbiterm"))
            .child(molten_version(&rel.version, if self.narrow { 56.0 } else { 72.0 }))
            .child(line().mt(em(0.875)).children(state))
            .child(h_small(&t("inbox.release.highlights")))
            .child(div().grid().grid_cols(self.abreast.min(top.len() as u16)).gap(em(0.75)).children(tiles))
            .when(!more.is_empty(), |d| d.child(h_small(&tp("inbox.release.also", &[("version", &rel.version)]))).child(div().flex().flex_col().children(rest)))
            .child(actions().children(update).children(vote))
    }

    fn dev_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> Div {
        let (title, body) = (it.v["title"].as_str().unwrap_or_default(), it.v["body"].as_str().unwrap_or_default());
        let title = if rich::find(title).is_empty() {
            title_line(title).mt(em(1.25))
        } else {
            div().mt(em(1.25)).text_color(c("hi")).text_size(em(1.625)).line_height(relative(1.25)).font_weight(FontWeight(750.0)).child(rich::text("nf-dev-title", title))
        };
        let who = div()
            .child(div().text_color(c("hi")).text_size(em(1.0)).font_weight(FontWeight::BOLD).child("Atalay"))
            .child(div().text_color(c("txt3")).text_size(em(0.8125)).child(t("inbox.dev.role")));
        div()
            .child(eyebrow(&t("inbox.dev.from"), it.at, k))
            .child(div().flex().items_center().gap(em(0.75)).mt(em(1.5)).child(dev_avatar(3.0, 1.875)).child(who))
            .child(title)
            .when(!body.is_empty(), |d| d.child(div().max_w(em(40.0)).mt(em(0.875)).text_color(c("txt")).text_size(em(1.0)).line_height(relative(1.65)).child(rich::text("nf-dev-body", body))))
            .child(actions().when(hooks::get(cx).open_feedback.is_some(), |d| d.child(self.button("nf-feedback", t("inbox.dev.feedback"), Pill::Glass, Act::Feedback, cx))))
    }

    /// One moment of a friend's; in a stack with a way to message them.
    fn moment_card(&mut self, it: &Item, i: usize, say: bool, cx: &mut Context<Self>) -> Div {
        let (w, title, prev, how) = self.with_model(cx, |m, cx| (items::who(m, &it.v["who"]), items::friend_title(m, it, cx), items::friend_prev(m, it), items::badge_how(m, &it.v["badge"])));
        let when = items::ago_short(it.at);
        let b = &it.v["badge"];
        let (pic, text, small): (AnyElement, AnyElement, String) = if it.what == "badge" && !b.is_null() {
            let (id, tier) = (b["id"].as_str().unwrap_or_default(), b["tier"].as_i64().unwrap_or(1));
            let extra = if b["rare"].is_null() { String::new() } else { tp(if items::rare(&b["rare"]) { "inbox.moment.pct.rare" } else { "inbox.moment.pct" }, &[("pct", &items::pct(&b["rare"]))]) };
            let small = [how, extra].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" \u{b7} ");
            (art_lit(id, tier, 3.5, Some((8.0, 0.5)), cx), earned(&w, b, cx), small)
        } else {
            let glyph = match it.what.as_str() {
                "fire" => ("emoji-flame", "\u{1F525}"),
                "top" => ("emoji-trophy", "\u{1F3C6}"),
                _ => ("emoji-hands", "\u{1F91D}"),
            };
            (div().text_size(em(2.5)).line_height(relative(1.0)).text_center().when(hand::own(), |d| d.flex().justify_center().text_color(c("amber"))).child(glyphs::sign(glyph.0, glyph.1, 32.0)).into_any_element(), div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(title).into_any_element(), prev)
        };
        let said = div()
            .flex_1()
            .min_w_0()
            .child(div().text_color(c("txt")).text_size(em(0.875)).line_height(relative(1.45)).child(text))
            .child(div().mt(u(3.0)).text_color(c("txt3")).text_size(em(0.75)).child(if small.is_empty() { when.clone() } else { format!("{small} \u{b7} {when}") }));
        let message = (say && w.friend).then(|| self.button(("nf-say", i), t("inbox.message"), Pill::Say, Act::Chat(w.id.clone()), cx).aria_label(tp("inbox.message.to", &[("name", &w.name)])));
        card(ca("accent", 0.14)).items_center().child(div().flex_none().w(em(3.5)).child(pic)).child(said).children(message)
    }

    fn person_card(&self, w: &Who, cx: &mut Context<Self>) -> Div {
        let on = !w.presence.is_empty() && w.presence != "offline" && w.presence != "invisible";
        let word = on.then(|| cap(&t(&format!("social.presence.{}", w.presence))));
        let lvl = w.level.map(|l| tp("inbox.person.level", &[("level", &l.to_string()), ("rank", &w.rank)]));
        let lvl = word.into_iter().chain(lvl).collect::<Vec<_>>().join(" \u{b7} ");
        let ring = BoxShadow { spread_radius: px(3.0 * orbiterm_ui::scope::zoom()), ..shade(c("panel"), 0.0, 0.0) };
        let there = div().absolute().right(em(-0.25)).bottom(em(-0.25)).size(em(0.875)).rounded_full().bg(c("green")).map(|d| if hand::own() { d.border_2().border_color(c("bg")) } else { d.shadow(vec![ring]) });
        // On the name's own line of writing.
        let tag = w.tag.map(|n| div().relative().top(u(2.0)).line_height(u(22.0 * 1.35)).font_family(orbiterm_ui::sysmono()).font_weight(FontWeight::NORMAL).text_color(c("txt3")).text_size(em(0.9375)).child(format!("#{n:04}")));
        let name = div().flex().child(div().text_color(c("hi")).text_size(em(1.375)).font_weight(FontWeight(750.0)).child(w.name.clone())).children(tag);
        div()
            .flex()
            .items_center()
            .gap(em(0.875))
            .mt(em(1.5))
            .child(div().relative().flex_none().child(av_tile(w, 56.0, 10.0, 22.0, cx)).when(w.presence == "online", |d| d.child(there)))
            .child(
                div()
                    .child(div().flex().items_center().child(name).when(w.admin, |d| d.child(div().relative().top(u(5.0)).child(orbiterm_ui::scope::base(admin_mark(Mark::Row))))))
                    .when(!lvl.is_empty(), |d| d.child(div().mt(em(0.125)).text_color(w.rc).text_size(em(0.875)).font_weight(FontWeight::SEMIBOLD).child(lvl))),
            )
    }

    fn friend_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> Div {
        let w = items::who(self.model.read(cx), &it.v["who"]);
        let moment = self.moment_card(it, 0, false, cx);
        div()
            .child(eyebrow(&t("inbox.filter.friends"), it.at, k))
            .child(self.person_card(&w, cx))
            .child(moments(&it.id, vec![moment]))
            .when(w.friend, |d| d.child(actions().child(self.button("nf-chat", tp("inbox.message.to", &[("name", &w.name)]), Pill::Glass, Act::Chat(w.id.clone()), cx))))
    }

    fn stack_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> Div {
        let title = self.with_model(cx, |m, cx| items::title_of(m, it, cx));
        let cards = it.kids.iter().enumerate().map(|(i, kid)| self.moment_card(kid, i, true, cx)).collect();
        div().child(eyebrow(&t("inbox.filter.friends"), it.at, k)).child(title_line(&title)).child(moments(&it.id, cards))
    }

    fn goal_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> Div {
        let h = items::num(it.v["hours"].as_i64().unwrap_or(0));
        div()
            .child(eyebrow(&t("inbox.filter.friends"), it.at, k))
            .child(title_line(&t("inbox.goal.title")))
            .child(next_box().mt(em(1.25)).child(marked(&tp("inbox.goal.line", &[("h", &h)]), bold(c("hi")))).child(bar(1.0, c("accent"))))
            .child(actions().child(self.button("nf-board", t("inbox.board"), Pill::Glass, Act::Board, cx)))
    }

    fn comment_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> Div {
        let title = self.with_model(cx, |m, cx| items::title_of(m, it, cx));
        let more = items::comment_more(it);
        let cards = it.all.iter().take(12).map(|n| {
            let w = items::comment_who(self.model.read(cx), &n.v);
            let said = items::comment_text(&n.v);
            let name = div().flex().items_center().text_color(c("hi")).font_weight(FontWeight::BOLD).child(w.name.clone()).when(w.admin, |d| d.child(orbiterm_ui::scope::base(admin_mark(Mark::Small))));
            card(ca("accent", if n.unread { 0.42 } else { 0.14 })).when(hand::own() && n.unread, |d| d.border_color(c("amber"))).items_start().child(av_tile(&w, 48.0, 8.0, 16.0, cx)).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(em(0.875))
                    .line_height(relative(1.45))
                    .child(name)
                    .when(!said.is_empty(), |d| d.child(div().mt(em(0.25)).text_color(c("txt2")).child(quoted(&said, em(0.875), 12, None))))
                    .child(div().mt(u(3.0)).text_color(c("txt3")).text_size(em(0.75)).line_height(relative(1.35)).child(items::ago_short(n.at))),
            )
        });
        let cards = cards.collect();
        div()
            .child(eyebrow(&t("comments.inbox.eyebrow"), it.at, k))
            .child(title_line(&title))
            .when(!more.is_empty(), |d| d.child(line().child(more)))
            .child(moments(&it.id, cards))
            .child(actions().child(self.button("nf-comments", t("comments.inbox.open"), Pill::Glass, Act::Comments, cx)))
    }

    /// Whether flames rise behind this badge or level now, and how hot: only the first time it is opened unread.
    fn fire(&mut self, it: &Item, hot: bool, cx: &App) -> Option<bool> {
        let first = self.burned.insert(it.id.clone());
        if first && it.unread && !cx.reduce_motion() {
            self.burning = Some(it.id.clone());
        }
        (self.burning.as_ref() == Some(&it.id)).then_some(hot)
    }

    fn badge_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> Div {
        let b = it.v.clone();
        let (id, tier) = (b["id"].as_str().unwrap_or_default().to_owned(), b["tier"].as_i64().unwrap_or(1));
        let (name, own) = (items::badge_name(&b, cx), items::tier_name(&b, cx));
        let tiered = b["tiered"].as_bool().unwrap_or(b["tiers"].as_i64().unwrap_or(1) > 1) && !id.starts_with("service-");
        let top = b["top"].as_bool().unwrap_or(tier >= b["tiers"].as_i64().unwrap_or(i64::MAX));
        let n = b["ladder"].as_array().map_or(tier, |l| (l.len() as i64).min(tier));
        let word = hooks::get(cx).tier_name.clone();
        let steps: Vec<Div> = (1..=n.max(0))
            .map(|t| {
                let name = word.as_ref().map(|f| f(&id, t, Some(true), cx)).unwrap_or_default();
                step(t == 1, t == tier, items::metal(&id, t, cx), name, threshold(&b, t as usize - 1))
            })
            .collect();
        let shown = hooks::get(cx).featured.clone().and_then(|f| f(cx)).as_deref() == Some(id.as_str());
        let feature = if shown {
            pill_off("nf-feature", t("inbox.badge.shown"), Pill::Main)
        } else {
            self.button("nf-feature", t("inbox.badge.show"), Pill::Main, Act::Feature(id.clone()), cx)
        };
        let plain = ["mac", "windows", "both", "polyglot", "founder", "night", "comeback"].contains(&id.as_str());
        let fire = self.fire(it, !plain && tier >= 4, cx);
        let share = if b["rare"].is_null() { String::new() } else { format!("{} \u{b7} ", tp("inbox.badge.prev", &[("pct", &items::pct(&b["rare"]))])) };
        let what = if own.is_empty() { name } else { format!("{name} \u{b7}") };
        div()
            .child(eyebrow(&t("inbox.badge.eyebrow"), it.at, k))
            .child(hero(&it.id, k, art_lit(&id, tier, 10.0, Some((28.0, 0.65)), cx), fire))
            .child(big(&what, &own, k))
            .child(line().when(items::rare(&b["rare"]), |d| d.child(note_pill(Some(STAR_LINE), t("inbox.badge.rare"), c("amber")))).child(div().min_w_0().child(format!("{share}{}", b["how"].as_str().unwrap_or_default()))))
            .when(tiered && n > 0, |d| d.child(h_small(&t("inbox.badge.tiers"))).child(div().flex().mt(em(0.25)).children(steps)))
            .when(tiered && top, |d| d.child(next_box().child(t("inbox.badge.topTier"))))
            .child(
                actions()
                    .child(feature)
                    .child(self.button("nf-all", t("inbox.badge.all"), Pill::Glass, Act::Inventory, cx))
                    .child(self.button("nf-replay", format!("\u{21BB} {}", t("inbox.badge.replay")), Pill::Glass, Act::Replay(id, tier), cx).aria_label(t("inbox.badge.replay"))),
            )
    }

    fn level_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> Div {
        let l = &it.v;
        let level = l["level"].as_i64().unwrap_or(1);
        let r = xp::rank(level);
        let text = if items::rank_changed(l) {
            tp("inbox.level.newRank", &[("rank", &r.name()), ("color", &t(&format!("inbox.rankColor.{}", r.id)))])
        } else {
            match xp::RANKS.iter().find(|x| x.from > level) {
                Some(n) => tp("inbox.level.more", &[("count", &(n.from - level).to_string()), ("rank", &n.name())]),
                None => tp("inbox.level.isTop", &[("rank", &r.name())]),
            }
        };
        let boxed = self.st.xp.clone().map(|x| match x.to {
            Some(to) => next_box()
                .child(marked(&tp("inbox.level.atXp", &[("level", &(x.level + 1).to_string()), ("to", &items::num(to)), ("xp", &items::num(x.xp))]), bold(c("hi"))))
                .child(bar((xp::pct(&x).round() / 100.0) as f32, items::rank_color(x.level))),
            None => next_box().child(marked(&tp("inbox.level.topLevel", &[("level", &x.level.to_string()), ("xp", &items::num(x.xp))]), bold(c("hi")))),
        });
        let fire = self.fire(it, false, cx);
        div()
            .child(eyebrow(&t("inbox.level.eyebrow"), it.at, k))
            .child(hero(&it.id, k, emblem(level, k), fire))
            .child(big(&format!("{} \u{b7}", tp("inbox.level.title", &[("n", &level.to_string())])), &r.name(), k))
            .child(line().child(div().min_w_0().child(text)))
            .children(boxed)
            .child(actions().child(self.button("nf-board", t("inbox.board"), Pill::Glass, Act::Board, cx)))
    }

    fn week_sheet(&mut self, it: &Item, k: Hsla, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let w = &it.v;
        let start = w["week"].as_str().unwrap_or_default().to_owned();
        let [card, acts] = hooks::get(cx).week_card.clone().map_or([None, None], |f| f(&start, window, cx).map(Some));
        let place = format!("#{}", items::num(w["place"].as_i64().unwrap_or(0)));
        let of = tp("inbox.week.of", &[("total", &items::num(w["total"].as_i64().unwrap_or(0)))]);
        let dur = xp::dur(w["seconds"].as_i64().unwrap_or(0));
        // Under 44 rem of the page the card stands over the words.
        let one = self.slim;
        let words = div()
            .when(!one, |d| d.flex_1().min_w_0())
            .child(big(&place, &of, k).mt(em(0.25)))
            .child(line().child(format!("{} \u{b7} {}", items::week_word(&start, true), items::week_range(&start))))
            .child(div().mt(em(0.875)).text_color(c("txt2")).text_size(em(0.875)).line_height(relative(1.45)).child(marked(&tp("inbox.week.coded", &[("dur", &dur)]), HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() })))
            .children(acts.map(|a| div().mt(em(1.25)).child(a)))
            .child(div().mt(em(0.25)).text_color(c("txt3")).text_size(em(0.75)).child(t("inbox.week.note")));
        div().child(eyebrow(&t("inbox.week.eyebrow"), it.at, k)).child(
            div()
                .flex()
                .items_start()
                .gap(em(1.75))
                .mt(em(1.25))
                .when(one, |d| d.flex_col().items_stretch())
                .children(card.map(|c| div().flex_none().when(one, |d| d.flex().justify_center()).child(c)))
                .child(words),
        )
    }

    /// An invite's answers, or the sign-in in their place once it was asked for.
    fn answers(&self, id: &str, buttons: [Stateful<Div>; 2]) -> Div {
        match self.signing.as_ref().filter(|(at, _)| at == id) {
            Some((_, card)) => div().mt(em(2.0)).child(card.clone()),
            None => actions().children(buttons),
        }
    }

    fn note_invite_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> Div {
        let n = &it.v;
        let id = n["id"].as_str().unwrap_or_default().to_owned();
        let owner = items::who(self.model.read(cx), &n["owner"]);
        let name = |m: &serde_json::Value| {
            let name = m["name"].as_str().unwrap_or_default();
            if m["invited"].as_bool() == Some(true) { tp("inbox.noteInvite.invited", &[("name", name)]) } else { name.to_owned() }
        };
        let people: Vec<String> = n["members"].as_array().map(|a| a.iter().filter(|m| m["owner"].as_bool() != Some(true)).map(name).collect()).unwrap_or_default();
        let mut text = vec![tp("inbox.noteInvite.wants", &[("name", &owner.name)])];
        if !people.is_empty() {
            text.push(tp("inbox.noteInvite.also", &[("names", &crate::common::people(&people))]));
        }
        text.push(t("inbox.noteInvite.accept"));
        let say = |text: String| div().my(u(10.0)).text_color(c("txt")).child(orbiterm_ui::scope::fs(div().text_size(em(1.0)).child(text)));
        let yes = if items::guest(cx) {
            self.button("nf-n-in", t("inbox.noteInvite.signIn"), Pill::Glass, Act::NoteSignIn(id.clone()), cx)
        } else {
            self.button("nf-n-yes", t("inbox.noteInvite.acceptBtn"), Pill::Glass, Act::NoteAccept(id.clone()), cx)
        };
        let no = self.button("nf-n-no", t("inbox.noteInvite.decline"), Pill::Glass, Act::NoteDecline(id.clone()), cx);
        div()
            .child(eyebrow(&t("inbox.noteInvite.eyebrow"), it.at, k))
            .child(title_line(&items::note_title(n).unwrap_or_else(|| t("inbox.noteInvite.untitled"))))
            .child(say(text.join(" ")))
            .child(say(t("inbox.noteInvite.stored")))
            .child(self.answers(&id, [yes, no]))
    }

    fn env_invite_sheet(&mut self, it: &Item, cx: &mut Context<Self>) -> Div {
        let n = &it.v;
        let id = n["id"].as_str().unwrap_or_default().to_owned();
        let p = items::env_from(self.model.read(cx), n);
        let title = n["title"].as_str().unwrap_or_default().to_owned();
        let files: Vec<String> = n["files"].as_array().map(|a| a.iter().filter_map(|f| f["path"].as_str().filter(|s| !s.is_empty()).map(str::to_owned)).collect()).unwrap_or_default();
        let counts = [("files", tp("env.share.files", &[("count", &files.len().to_string())])), ("vars", tp("env.variables", &[("count", &n["vars"].as_i64().unwrap_or(0).to_string())]))];
        let two = n["members"].as_array().is_none_or(|a| a.iter().filter(|m| m["invited"].as_bool() != Some(true)).count() <= 1);
        let key = format!("inbox.envInvite.text.{}{}", if two { "two" } else { "many" }, if cfg!(windows) { ".win" } else { "" });
        let meta = div()
            .flex()
            .items_center()
            .gap(em(0.5))
            .text_size(em(0.75))
            .child(icon(SHARE, either(0.875, 16.0 / orbiterm_ui::TEXT), c(either("accent-soft", "amber"))))
            .child(div().text_color(c(either("accent-soft", "amber"))).font_weight(FontWeight(either(650.0, 700.0))).child(t("inbox.envInvite.eyebrow")))
            .when(it.at > 0.0, |d| d.child(time(it.at)));
        let hand = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .h(em(12.5))
            .mt(em(1.0))
            .mb(em(1.75))
            .rounded(em(1.25))
            .overflow_hidden()
            .map(|d| if hand::own() { d.border_1().border_color(orbiterm_ui::hair()) } else { d.bg(ca("deep", 0.45)).shadow(vec![edge(ca("accent", 0.28))]) })
            .when(!hand::own(), |d| d.child(div().absolute().top(em(6.25 - 10.0)).left_0().right_0().h(em(20.0)).flex().justify_center().child(div().relative().w(em(44.0)).h_full().child(gradient::spot(ca("accent", 0.2), (0.5, 0.5), Far::Parts(0.5, 0.5), 0.7)))))
            .child(div().relative().child(env_face(&p, 4.25, cx)))
            .child(bow())
            .child(div().relative().child(env_tile(&id, &title, 4.25, true, cx)));
        let chip = |f: &String| {
            div()
                .flex()
                .items_center()
                .gap(u(5.0))
                .h(em(1.625))
                .px(em(0.5))
                .rounded(u(7.0))
                .border_1()
                .border_color(orbiterm_ui::hand::rim(0.28))
                .bg(ca("deep", 0.3))
                .text_color(c("txt2"))
                .text_size(em(0.75))
                .font_weight(FontWeight::SEMIBOLD)
                .font_family(orbiterm_ui::sysmono())
                .when(hand::own(), |d| d.gap(em(0.5)).mr(em(0.75)).p_0().border_0().bg(transparent_black()).text_color(c("sky")).font_weight(FontWeight::NORMAL))
                .child(icon(PAPER, either(0.75, 16.0 / orbiterm_ui::TEXT), c(either("txt3", "sky"))))
                .child(orbiterm_ui::shape::spaced(f, either(-0.01, 0.0)))
        };
        let yes = if items::guest(cx) {
            self.button("nf-e-in", t("inbox.envInvite.signIn"), Pill::Main, Act::EnvSignIn(id.clone()), cx)
        } else {
            self.button("nf-e-open", t("inbox.envInvite.open"), Pill::Main, Act::EnvOpen(id.clone()), cx)
        };
        let no = self.button("nf-e-no", t("inbox.envInvite.decline"), Pill::Glass, Act::EnvDecline(id.clone()), cx);
        let pieces = orbiterm_ui::tagged::pieces(&t("inbox.envInvite.heading"), &[("name", &p.name), ("title", &title)]);
        let pieces: Vec<(&str, Hsla)> = pieces.iter().map(|(s, tone)| (s.as_str(), c(if *tone == orbiterm_ui::tagged::Tone::Plain { "hi" } else { either("accent-pale", "amber") }))).collect();
        div()
            .max_w(em(40.0))
            .mx_auto()
            .pt(em(1.25))
            .child(meta)
            .child(hand)
            .child(heading(&pieces, -0.02).text_size(em(1.625)).line_height(relative(1.25)))
            .child(div().mt(em(0.75)).text_color(c("txt2")).text_size(em(0.9375)).line_height(relative(1.55)).child(tp(&key, &[("files", &counts[0].1), ("vars", &counts[1].1)])))
            .when(!files.is_empty(), |d| d.child(div().flex().flex_wrap().gap(em(0.375)).mt(em(1.0)).children(files.iter().map(chip))))
            .child(self.answers(&id, [yes, no]).mt(em(1.75)))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(em(0.5))
                    .mt(em(1.5))
                    .text_color(c("txt3"))
                    .text_size(em(0.75))
                    .line_height(relative(1.45))
                    .child(icon(LOCK, either(0.8125, 16.0 / orbiterm_ui::TEXT), c("txt3")).mt(u(1.0)).flex_none())
                    .child(div().flex_1().min_w_0().child(t("inbox.envInvite.stored"))),
            )
    }
}

/// "Mira earned On Fire · Silver", the badge in its metal's colour; an admin's plate stands after the name.
fn earned(w: &Who, b: &serde_json::Value, cx: &mut App) -> AnyElement {
    let tier = items::tier_name(b, cx);
    let badge = format!("{}{}", items::badge_name(b, cx), if tier.is_empty() { String::new() } else { format!(" \u{b7} {tier}") });
    let k = items::metal(b["id"].as_str().unwrap_or_default(), b["tier"].as_i64().unwrap_or(1), cx);
    let name = if w.admin { "" } else { &w.name };
    let said = format!("{name}{}{} {badge}", if w.admin { "" } else { " " }, t("inbox.moment.earned"));
    let from = said.len() - badge.len();
    let said = StyledText::new(said).with_highlights([(0..name.len(), bold(c("hi"))), (from..from + badge.len(), bold(k))]);
    if !w.admin {
        return said.into_any_element();
    }
    let name = div().flex_none().text_color(c("hi")).font_weight(FontWeight::BOLD).child(w.name.clone());
    div().flex().items_center().child(name).child(orbiterm_ui::scope::base(admin_mark(Mark::Small))).child(div().min_w_0().child(said)).into_any_element()
}
