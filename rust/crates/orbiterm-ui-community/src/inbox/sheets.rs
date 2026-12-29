//! The reading pane: each kind its own sheet, and what its buttons do.

use super::hooks;
use super::items::{self, Item, Kind, Who, find};
use super::page::InboxPage;
use super::parts::*;
use crate::common::{arrive, bold, cap, drawing, hex, marked, since};
use crate::{notes, rich};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::{badges, social, xp};
use orbiterm_ui::online::{self, Online};
use orbiterm_ui::person::{Mark, admin_mark};
use orbiterm_ui::{c, ca, em, icon, icons};
use std::time::Duration;

#[derive(Clone)]
pub(super) enum Act {
    Back,
    Update,
    Roadmap,
    Board,
    Inventory,
    Comments,
    Feedback,
    Chat(String),
    Feature(String),
    Replay(String, i64),
    NoteAccept(String),
    NoteDecline(String),
    NoteSignIn(String),
    EnvOpen(String),
    EnvDecline(String),
    EnvSignIn(String),
}

impl Act {
    /// What keeps the button from being pressed twice.
    fn key(&self) -> Option<String> {
        Some(match self {
            Act::Update => "update".into(),
            Act::Feature(id) => format!("feature:{id}"),
            Act::NoteAccept(id) | Act::NoteDecline(id) => format!("note:{id}"),
            Act::EnvOpen(id) | Act::EnvDecline(id) => format!("env:{id}"),
            _ => return None,
        })
    }
}

fn big(text: impl Into<SharedString>) -> Div {
    div().mt(em(1.5)).text_color(c("hi")).text_size(em(2.0)).font_weight(FontWeight::EXTRA_BOLD).child(text.into())
}

fn title_line(text: impl Into<SharedString>) -> Div {
    div().mt(em(1.5)).text_color(c("hi")).text_size(em(1.625)).font_weight(FontWeight::BOLD).child(text.into())
}

fn line() -> Div {
    div().flex().flex_wrap().items_center().gap_x(em(0.75)).gap_y(em(0.5)).mt(em(0.625)).text_color(c("txt2")).text_size(em(0.875))
}

fn actions() -> Div {
    div().flex().flex_wrap().gap(em(0.625)).mt(em(2.0))
}

fn next_box() -> Div {
    raised().mt(em(1.0)).px(em(1.0)).py(em(0.75)).text_color(c("txt2")).text_size(em(0.875))
}

fn bar(share: f32, color: Hsla) -> Div {
    div().mt(em(0.5)).h(em(0.375)).rounded_full().bg(rgba(0xfff4e614)).overflow_hidden().child(div().h_full().w(relative(share.clamp(0.0, 1.0))).rounded_full().bg(color))
}

/// The level on a six-sided plate in its rank's colour.
fn emblem(level: i64, k: Hsla) -> Div {
    div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size(em(10.0))
        .child(
            drawing(format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="320" viewBox="0 0 100 100"><defs><linearGradient id="b" x1=".35" x2=".65" y2="1"><stop offset="0" stop-color="{k}"/><stop offset=".6" stop-color="{k}" stop-opacity=".5"/><stop offset="1" stop-color="#3c1905"/></linearGradient><radialGradient id="w" cx=".5" cy=".3" r=".5"><stop offset="0" stop-color="#fff" stop-opacity=".55"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient></defs><path id="h" d="M50 0 89 25V75L50 100 11 75V25Z" fill="url(#b)"/><path d="M50 0 89 25V75L50 100 11 75V25Z" fill="url(#w)"/></svg>"##,
                k = hex(k)
            ))
            .absolute()
            .inset_0()
            .size_full(),
        )
        .child(div().relative().text_color(rgb(0x1a0d00)).text_size(em(4.0)).font_weight(FontWeight::EXTRA_BOLD).child(level.to_string()))
}

impl InboxPage {
    pub(super) fn act(&mut self, a: Act, window: &mut Window, cx: &mut Context<Self>) {
        let h = hooks::get(cx);
        let go = |f: &Option<std::rc::Rc<dyn Fn(&mut Window, &mut App)>>, window: &mut Window, cx: &mut App| {
            if let Some(f) = f {
                f(window, cx)
            }
        };
        let k = a.key().unwrap_or_default();
        if !k.is_empty() {
            if !self.busy.insert(k.clone()) {
                return;
            }
            cx.notify();
        }
        match a.clone() {
            Act::Back => {
                self.reading = false;
                cx.notify();
            }
            Act::Roadmap => go(&h.open_roadmap, window, cx),
            Act::Board => go(&h.open_board, window, cx),
            Act::Inventory => go(&h.open_inventory, window, cx),
            Act::Comments => go(&h.open_comments, window, cx),
            Act::Feedback => go(&h.open_feedback, window, cx),
            Act::Update => {
                if let Some(online) = Online::global(cx) {
                    let cloud = online.read(cx).cloud.clone();
                    let done = cx.background_spawn(async move { cloud.install_update() });
                    self.release(k, done, cx);
                }
            }
            Act::Chat(id) => {
                if let Some(f) = h.open_chat.clone() {
                    f(&id, window, cx);
                }
            }
            Act::Feature(id) => {
                let task = online::ask(cx, {
                    let id = id.clone();
                    move |c| badges::feature(c, Some(&id))
                });
                cx.spawn(async move |this, cx| {
                    let r = task.await;
                    let _ = this.update(cx, |this, cx| {
                        this.busy.remove(&k);
                        if r.is_ok() {
                            this.model.update(cx, |m, cx| {
                                m.set_featured(&id);
                                cx.notify();
                            });
                        }
                        this.rebuild(cx);
                    });
                })
                .detach();
            }
            Act::Replay(id, tier) => {
                if let Some(f) = h.replay_badge.clone() {
                    f(&id, tier, window, cx);
                }
            }
            Act::NoteSignIn(id) | Act::EnvSignIn(id) => {
                let note = matches!(a, Act::NoteSignIn(_));
                // The sign-in starts here, in place of the buttons; once it is done the invite is answered (accepted, or opened).
                if let Some(card) = h.sign_in_card.clone() {
                    let (this, at) = (cx.weak_entity(), window.window_handle());
                    let after = id.clone();
                    let done: std::rc::Rc<dyn Fn(&mut App)> = std::rc::Rc::new(move |cx| {
                        let (this, after) = (this.clone(), after.clone());
                        let _ = at.update(cx, |_, window, cx| {
                            let _ = this.update(cx, |p, cx| {
                                p.signing = None;
                                p.act(if note { Act::NoteAccept(after) } else { Act::EnvOpen(after) }, window, cx);
                            });
                        });
                    });
                    self.signing = Some((id, card(done, cx)));
                    cx.notify();
                } else if let Some(f) = if note { h.note_sign_in.clone() } else { h.env_sign_in.clone() } {
                    f(&id, window, cx);
                }
            }
            Act::EnvOpen(id) | Act::EnvDecline(id) => {
                // The app answers the API and, for Open, shows where the files go.
                let open = matches!(a, Act::EnvOpen(_));
                if let Some(f) = h.env_invite.clone() {
                    f(&id, open, window, cx);
                }
                // An answer takes the invite from the list; a folder question that was cancelled leaves it here to answer again.
                let wait = cx.background_executor().timer(Duration::from_secs(3));
                self.release(k, wait, cx);
            }
            Act::NoteAccept(id) | Act::NoteDecline(id) => {
                let accept = matches!(a, Act::NoteAccept(_));
                let me = self.model.read(cx).me_id.clone();
                let task = online::ask(cx, {
                    let id = id.clone();
                    move |c| {
                        if accept {
                            return social::accept_note(c, &id).map(drop);
                        }
                        // The friends list, which says who you are, may not have come yet.
                        let me = if me.is_empty() { social::snapshot(c)?["me"]["id"].as_str().unwrap_or_default().to_owned() } else { me };
                        if me.is_empty() {
                            return Err(orbiterm_cloud::client::ApiError::new("offline"));
                        }
                        social::leave_note(c, &id, &me).map(drop)
                    }
                });
                let window_handle = window.window_handle();
                cx.spawn(async move |this, cx| {
                    let r = task.await;
                    let _ = this.update(cx, |this, cx| {
                        this.busy.remove(&k);
                        if r.is_ok() {
                            this.model.update(cx, |m, cx| m.drop_invite(&id, cx));
                            if accept && let Some(f) = hooks::get(cx).open_note.clone() {
                                let id = id.clone();
                                let _ = window_handle.update(cx, |_, window, cx| f(&id, window, cx));
                            }
                            this.sel = None;
                            this.reading = false;
                            this.rebuild(cx);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    /// Lets a button be pressed again once `done` is.
    fn release<T: 'static>(&self, key: String, done: impl Future<Output = T> + 'static, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            done.await;
            let _ = this.update(cx, |this, cx| {
                this.busy.remove(&key);
                cx.notify();
            });
        })
        .detach();
    }

    /// A button of a sheet that does `act`; one still on its way (or without its key) is dimmed.
    fn button(&self, id: impl Into<ElementId>, label: impl Into<SharedString>, primary: bool, act: Act, cx: &mut Context<Self>) -> Stateful<Div> {
        let off = act.key().is_some_and(|k| self.busy.contains(&k));
        let b = pill_btn(id, label, primary);
        if off {
            return b.opacity(0.6).cursor_default();
        }
        b.on_click(cx.listener(move |this, _, window, cx| this.act(act.clone(), window, cx)))
    }

    pub(super) fn detail_pane(&mut self, narrow: bool, k: Option<Hsla>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let k = k.unwrap_or_else(|| c("accent"));
        let it = self.sel.as_ref().and_then(|s| find(&self.items, s)).cloned();
        let back = (narrow && self.reading).then(|| self.button("nf-back", format!("‹ {}", t("inbox.title")), false, Act::Back, cx).m(em(0.75)));
        let sheet = it.map(|it| {
            let sheet = self.sheet(&it, k, window, cx);
            arrive(SharedString::from(format!("nf-sheet-{}", it.id)), 0, div().child(sheet))
        });
        div()
            .id("nf-detail")
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.detail)
            .role(Role::Region)
            .aria_label(t("inbox.one"))
            .bg(linear_gradient(180.0, linear_color_stop(k.opacity(0.15), 0.0), linear_color_stop(ca("glass-top", 0.1), 0.6)))
            .children(back)
            .child(div().max_w(em(46.0)).mx_auto().px(em(if narrow { 1.25 } else { 2.5 })).pt(em(1.75)).pb(em(3.0)).children(sheet))
            .into_any_element()
    }

    fn sheet(&mut self, it: &Item, k: Hsla, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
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
            Kind::EnvInvite => self.env_invite_sheet(it, k, cx),
        }
    }

    fn release_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let upd = it.kind == Kind::Update;
        let rel = it.rel.clone().unwrap_or_default();
        let voted = if upd { Vec::new() } else { self.model.read(cx).votes_for(&rel.version) };
        let (mut top, more) = notes::arrange(&rel.notes, &voted);
        let n = top.len() + more.len();
        if top.is_empty() {
            top.push(notes::Line { text: t("inbox.release.fixes"), voted: false });
        }
        let busy = upd && self.st.updating.is_some();
        let amber = c("amber");
        let eyebrow_text = if upd { t("inbox.release.eyebrow.update") } else if rel.build > 0 { tp("inbox.release.eyebrow.build", &[("build", &rel.build.to_string())]) } else { t("inbox.release.eyebrow") };
        let sub = if upd {
            div().flex().flex_wrap().items_center().gap(em(0.75)).child(note_pill(t("inbox.release.notInstalled"), amber)).child(t("inbox.release.restart"))
        } else {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(em(0.75))
                .child(note_pill(format!("✓ {}", t("inbox.release.installed")), amber))
                .child(tp("inbox.release.came", &[("ago", &since(it.at)), ("count", &n.to_string())]))
        };
        let tiles = top.iter().enumerate().map(|(i, l)| {
            let (topic, rest) = notes::parts(&l.text);
            div()
                .flex_1()
                .min_w(em(12.5))
                .p(em(1.0))
                .pb(em(1.125))
                .rounded(em(1.0))
                .border_1()
                .border_color(if l.voted { ca("amber", 0.55) } else { ca("accent", 0.14) })
                .bg(if l.voted { ca("amber", 0.1) } else { Hsla::from(rgba(0xfff4e609)) })
                .when(l.voted, |d| {
                    d.child(div().flex().mb(em(0.625)).child(div().flex().items_center().gap(em(0.31)).px(em(0.5)).py(em(0.25)).rounded(em(0.375)).bg(amber).text_color(c("ink")).text_size(em(0.625)).font_weight(FontWeight::BOLD).child(icon(icons::STAR_FILL, 0.625, c("ink"))).child(t("inbox.votedCaps"))))
                })
                .when(!topic.is_empty(), |d| d.child(div().mb(em(0.375)).text_color(c("accent-soft")).text_size(em(0.8125)).font_weight(FontWeight::BOLD).child(topic.to_owned())))
                .child(div().text_color(c("txt")).text_size(em(0.875)).line_height(relative(1.5)).child(rich::text(("nf-tile", i), &cap(rest))))
        });
        let rest_list = (!more.is_empty()).then(|| {
            div().flex().flex_col().children(more.iter().enumerate().map(|(i, l)| {
                let (topic, rest) = notes::parts(&l.text);
                div()
                    .flex()
                    .gap(em(0.6))
                    .py(em(0.5))
                    .when(i > 0, |d| d.border_t_1().border_color(ca("accent", 0.14)))
                    .text_size(em(0.875))
                    .child(div().flex_none().mt(em(0.5)).size(em(0.3125)).rounded_full().bg(amber))
                    .child(div().flex_1().text_color(c("txt")).child(rich::led(("nf-rest", i), topic, rest)))
            }))
        });
        div()
            .child(eyebrow(&eyebrow_text, it.at, k))
            .child(div().mt(em(1.5)).text_color(c("txt2")).text_size(em(1.0)).font_weight(FontWeight::SEMIBOLD).child("Orbiterm"))
            .child(div().text_color(rgb(0xff9a1f)).text_size(em(if self.narrow { 3.5 } else { 4.5 })).line_height(relative(1.0)).font_weight(FontWeight::EXTRA_BOLD).child(rel.version.clone()))
            .child(div().mt(em(0.875)).text_color(c("txt2")).text_size(em(0.875)).child(sub))
            .child(h_small(t("inbox.release.highlights")))
            .child(div().flex().flex_wrap().gap(em(0.75)).children(tiles))
            .when_some(rest_list, |d, l| d.child(h_small(tp("inbox.release.also", &[("version", &rel.version)]))).child(l))
            .child(
                actions()
                    .when(upd, |d| d.child(if busy { self.button("nf-update", t("inbox.release.updating"), true, Act::Update, cx).opacity(0.6) } else { self.button("nf-update", t("inbox.release.updateNow"), true, Act::Update, cx) }))
                    .when(hooks::get(cx).open_roadmap.is_some(), |d| d.child(self.button("nf-vote", t("inbox.release.vote"), false, Act::Roadmap, cx))),
            )
            .into_any_element()
    }

    fn dev_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let body = it.v["body"].as_str().unwrap_or_default();
        div()
            .child(eyebrow(&t("inbox.dev.from"), it.at, k))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(0.75))
                    .mt(em(1.5))
                    .child(dev_avatar(3.0, 1.875))
                    .child(div().child(div().text_color(c("hi")).text_size(em(1.0)).font_weight(FontWeight::BOLD).child("Atalay")).child(div().text_color(c("txt3")).text_size(em(0.8125)).child(t("inbox.dev.role")))),
            )
            .child(div().mt(em(1.25)).text_color(c("hi")).text_size(em(1.625)).font_weight(FontWeight::BOLD).child(rich::text("nf-dev-title", it.v["title"].as_str().unwrap_or_default())))
            .when(!body.is_empty(), |d| d.child(div().max_w(em(40.0)).mt(em(0.875)).text_color(c("txt")).text_size(em(1.0)).line_height(relative(1.65)).child(rich::text("nf-dev-body", body))))
            .child(actions().when(hooks::get(cx).open_feedback.is_some(), |d| d.child(self.button("nf-feedback", t("inbox.dev.feedback"), false, Act::Feedback, cx))))
            .into_any_element()
    }

    fn moment_card(&mut self, it: &Item, i: usize, say: bool, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.clone();
        let (w, title, prev, how) = model.update(cx, |m, cx| {
            let w = items::who(m, &it.v["who"]);
            (w, items::friend_title(m, it, cx), items::friend_prev(m, it), items::badge_how(m, &it.v["badge"]))
        });
        let when = items::ago_short(it.at);
        let (pic, text, small): (AnyElement, AnyElement, String) = if it.what == "badge" && !it.v["badge"].is_null() {
            let b = &it.v["badge"];
            let (id, tier) = (b["id"].as_str().unwrap_or_default(), b["tier"].as_i64().unwrap_or(1));
            let tn = items::tier_name(b, cx);
            let col = items::metal(id, tier, cx);
            let badge = format!("{}{}", items::badge_name(b, cx), if tn.is_empty() { String::new() } else { format!(" · {tn}") });
            let extra = if b["rare"].is_null() { String::new() } else { tp(if items::rare(&b["rare"]) { "inbox.moment.pct.rare" } else { "inbox.moment.pct" }, &[("pct", &items::pct(&b["rare"]).to_string())]) };
            let small = [how, extra].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            let earned = t("inbox.moment.earned");
            // An admin's plate stands between the name and the rest, which is a text of its own then.
            let name = if w.admin { "" } else { &w.name };
            let said = format!("{name}{}{earned} {badge}", if w.admin { "" } else { " " });
            let from = said.len() - badge.len();
            let said = StyledText::new(said).with_highlights([(0..name.len(), bold(c("hi"))), (from..from + badge.len(), bold(col))]);
            let text = if w.admin {
                div().flex().child(div().flex_none().text_color(c("hi")).font_weight(FontWeight::BOLD).child(w.name.clone())).child(admin_mark(Mark::Small).mt(em(0.2))).child(div().min_w_0().child(said)).into_any_element()
            } else {
                said.into_any_element()
            };
            (art(id, tier, 3.5, cx), text, small)
        } else {
            let glyph = match it.what.as_str() {
                "fire" => "🔥",
                "top" => "🏆",
                _ => "🤝",
            };
            (div().w(em(3.5)).text_size(em(2.5)).text_center().child(glyph).into_any_element(), div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(title).into_any_element(), prev)
        };
        let id = w.id.clone();
        let friend = w.friend;
        raised()
            .flex()
            .items_center()
            .gap(em(1.0))
            .px(em(1.0))
            .py(em(0.875))
            .child(div().flex_none().w(em(3.5)).child(pic))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(c("txt"))
                    .text_size(em(0.875))
                    .child(text)
                    .child(div().mt(em(0.19)).text_color(c("txt3")).text_size(em(0.75)).child(if small.is_empty() { when.clone() } else { format!("{small} · {when}") })),
            )
            .when(say && friend, |d| d.child(self.button(("nf-say", i), t("inbox.message"), false, Act::Chat(id.clone()), cx).h(em(2.0)).text_size(em(0.8125)).aria_label(tp("inbox.message.to", &[("name", &w.name)]))))
            .into_any_element()
    }

    fn person_card(&self, w: &Who, cx: &mut Context<Self>) -> Div {
        let on = !w.presence.is_empty() && w.presence != "offline" && w.presence != "invisible";
        let word = on.then(|| cap(&t(&format!("social.presence.{}", w.presence))));
        let lvl = w.level.map(|l| tp("inbox.person.level", &[("level", &l.to_string()), ("rank", &w.rank)]));
        let lvl = word.into_iter().chain(lvl).collect::<Vec<_>>().join(" · ");
        div()
            .flex()
            .items_center()
            .gap(em(0.875))
            .mt(em(1.5))
            .child(div().relative().child(av_tile(w, 3.5, cx)).when(w.presence == "online", |d| d.child(div().absolute().right(em(-0.25)).bottom(em(-0.25)).size(em(0.875)).rounded_full().bg(c("green")).border_2().border_color(c("panel")))))
            .child(
                div()
                    .child(div().flex().items_baseline().child(div().text_color(c("hi")).text_size(em(1.375)).font_weight(FontWeight::BOLD).child(w.name.clone())).when_some(w.tag, |d, t| d.child(div().font_family(orbiterm_ui::mono()).text_color(c("txt3")).text_size(em(0.9375)).child(format!("#{t:04}")))).when(w.admin, |d| d.child(div().ml(em(0.3)).child(admin_mark(Mark::Row)).self_center())))
                    .when(!lvl.is_empty(), |d| d.child(div().mt(em(0.125)).text_color(w.rc).text_size(em(0.875)).font_weight(FontWeight::SEMIBOLD).child(lvl))),
            )
    }

    fn friend_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let w = items::who(self.model.read(cx), &it.v["who"]);
        let card = self.person_card(&w, cx);
        let moment = self.moment_card(it, 0, false, cx);
        div()
            .child(eyebrow(&t("inbox.filter.friends"), it.at, k))
            .child(card)
            .child(div().flex().flex_col().gap(em(0.625)).mt(em(1.25)).child(moment))
            .when(w.friend, |d| d.child(actions().child(self.button("nf-chat", tp("inbox.message.to", &[("name", &w.name)]), false, Act::Chat(w.id.clone()), cx))))
            .into_any_element()
    }

    fn stack_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let title = self.with_model(cx, |m, cx| items::title_of(m, it, cx));
        let cards: Vec<AnyElement> = it.kids.iter().enumerate().map(|(i, kid)| self.moment_card(kid, i, true, cx)).collect();
        div()
            .child(eyebrow(&t("inbox.filter.friends"), it.at, k))
            .child(title_line(title))
            .child(div().flex().flex_col().gap(em(0.625)).mt(em(1.25)).children(cards))
            .into_any_element()
    }

    fn goal_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let h = items::num(it.v["hours"].as_i64().unwrap_or(0));
        div()
            .child(eyebrow(&t("inbox.filter.friends"), it.at, k))
            .child(title_line(t("inbox.goal.title")))
            .child(next_box().mt(em(1.25)).child(marked(&tp("inbox.goal.line", &[("h", &h)]), bold(c("hi")))).child(bar(1.0, c("accent"))))
            .child(actions().child(self.button("nf-board", t("inbox.board"), false, Act::Board, cx)))
            .into_any_element()
    }

    fn comment_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let title = self.with_model(cx, |m, cx| items::title_of(m, it, cx));
        let more = items::comment_more(it);
        let cards: Vec<AnyElement> = it
            .all
            .iter()
            .take(12)
            .map(|n| {
                let w = items::comment_who(self.model.read(cx), &n.v);
                let said = items::comment_plain(&n.v);
                raised()
                    .flex()
                    .items_center()
                    .gap(em(1.0))
                    .px(em(1.0))
                    .py(em(0.875))
                    .when(n.unread, |d| d.border_color(ca("accent", 0.5)))
                    .child(av_tile(&w, 3.0, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(em(0.875))
                            .child(div().flex().items_center().text_color(c("hi")).font_weight(FontWeight::BOLD).child(w.name.clone()).when(w.admin, |d| d.child(admin_mark(Mark::Small))))
                            .when(!said.is_empty(), |d| d.child(div().mt(em(0.2)).text_color(c("txt")).child(format!("\u{201c}{said}\u{201d}"))))
                            .child(div().mt(em(0.19)).text_color(c("txt3")).text_size(em(0.75)).child(items::ago_short(n.at))),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .child(eyebrow(&t("comments.inbox.eyebrow"), it.at, k))
            .child(title_line(title))
            .when(!more.is_empty(), |d| d.child(line().child(more)))
            .child(div().flex().flex_col().gap(em(0.625)).mt(em(1.25)).children(cards))
            .child(actions().child(self.button("nf-comments", t("comments.inbox.open"), false, Act::Comments, cx)))
            .into_any_element()
    }

    fn badge_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let b = it.v.clone();
        let (id, tier) = (b["id"].as_str().unwrap_or_default().to_owned(), b["tier"].as_i64().unwrap_or(1));
        let name = items::badge_name(&b, cx);
        let tn = items::tier_name(&b, cx);
        let tiered = b["tiered"].as_bool().unwrap_or(b["tiers"].as_i64().unwrap_or(1) > 1);
        let top = b["top"].as_bool().unwrap_or(tier >= b["tiers"].as_i64().unwrap_or(i64::MAX));
        let n = b["ladder"].as_array().map_or(tier, |l| (l.len() as i64).min(tier));
        let key = if id.starts_with("season-") { "season".to_owned() } else { id.clone() };
        let thr = |i: usize| -> String {
            let (v, unit) = (b["ladder"][i].as_f64(), b["unit"].as_str());
            let (Some(v), Some(u)) = (v, unit) else { return String::new() };
            if key == "tenure" || key == "idea" {
                return String::new();
            }
            let amount = |n: f64, unit: &str| tp(&format!("inbox.unit.{unit}"), &[("count", &(n as i64).to_string()), ("n", &items::num(n as i64))]);
            if u == "h" {
                amount((v / 3600.0).round(), "h")
            } else if u == "days" && v >= 86400.0 {
                amount((v / 86400.0).round(), "day")
            } else {
                amount(v, u.trim_end_matches('s'))
            }
        };
        let hooks_ = hooks::get(cx);
        let steps: Vec<AnyElement> = (0..n.max(0) as usize)
            .map(|i| {
                let ti = i as i64 + 1;
                let col = items::metal(&id, ti, cx);
                let nm = hooks_.tier_name.clone().map(|f| f(&id, ti, Some(true), cx)).unwrap_or_default();
                let need = thr(i);
                let (got, now) = (ti <= tier, ti == tier);
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(em(0.375))
                    .w(em(6.0))
                    .when(i > 0, |d| d.child(div().absolute().top(em(1.1)).left(em(-3.0)).w(em(6.0)).h(px(2.0)).bg(if got { col.opacity(0.7) } else { Hsla::from(rgba(0xfff4e61a)) })))
                    .text_size(em(0.75))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if now { c("hi") } else if got { c("txt") } else { c("txt3") })
                    .child(
                        div().relative().p(px(3.0)).size(em(2.2)).rounded_full().border_2().border_color(if now { col } else { transparent_black() }).when(now, |d| d.bg(c("panel"))).child(div().size_full().rounded_full().map(|d| {
                            if got { d.bg(linear_gradient(150.0, linear_color_stop(col.blend(white().opacity(0.35)), 0.0), linear_color_stop(col, 0.5))) } else { d.bg(rgba(0xfff4e60f)).border_1().border_color(rgba(0xfff4e62e)) }
                        })),
                    )
                    .child(nm)
                    .when(!need.is_empty(), |d| d.child(div().text_color(c("txt3")).font_weight(FontWeight::NORMAL).child(need)))
                    .into_any_element()
            })
            .collect();
        let shown = self.model.read(cx).featured().as_deref() == Some(id.as_str());
        let shown = shown || self.busy.contains(&format!("feature:{id}"));
        div()
            .child(eyebrow(&t("inbox.badge.eyebrow"), it.at, k))
            .child(hero(&it.id, k, art(&id, tier, 10.0, cx)))
            .child(big(format!("{name}{}", if tn.is_empty() { String::new() } else { format!(" · {tn}") })))
            .child(
                line()
                    .when(items::rare(&b["rare"]), |d| d.child(note_pill(format!("★ {}", t("inbox.badge.rare")), c("amber"))))
                    .child(format!("{}{}", if b["rare"].is_null() { String::new() } else { format!("{} · ", tp("inbox.badge.prev", &[("pct", &items::pct(&b["rare"]).to_string())])) }, b["how"].as_str().unwrap_or_default())),
            )
            .when(tiered && !id.starts_with("service-") && n > 0, |d| d.child(h_small(t("inbox.badge.tiers"))).child(div().flex().children(steps)))
            .when(tiered && top && !id.starts_with("service-"), |d| d.child(next_box().child(t("inbox.badge.topTier"))))
            .child(
                actions()
                    .child(if shown { self.button("nf-feature", t("inbox.badge.shown"), true, Act::Feature(id.clone()), cx).opacity(0.6) } else { self.button("nf-feature", t("inbox.badge.show"), true, Act::Feature(id.clone()), cx) })
                    .child(self.button("nf-all", t("inbox.badge.all"), false, Act::Inventory, cx))
                    .child(self.button("nf-replay", format!("↻ {}", t("inbox.badge.replay")), false, Act::Replay(id.clone(), tier), cx)),
            )
            .into_any_element()
    }

    fn level_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let l = &it.v;
        let level = l["level"].as_i64().unwrap_or(1);
        let r = xp::rank(level);
        let nx = xp::RANKS.iter().find(|x| x.from > level);
        let color_word = t(&format!("inbox.rankColor.{}", r.id));
        let text = if items::rank_changed(l) {
            tp("inbox.level.newRank", &[("rank", &r.name()), ("color", &color_word)])
        } else {
            match nx {
                Some(n) => tp("inbox.level.more", &[("count", &(n.from - level).to_string()), ("rank", &n.name())]),
                None => tp("inbox.level.isTop", &[("rank", &r.name())]),
            }
        };
        let x = self.st.xp.clone();
        let boxed = x.map(|x| match x.to {
            Some(to) => next_box()
                .child(marked(&tp("inbox.level.atXp", &[("level", &(x.level + 1).to_string()), ("to", &items::num(to)), ("xp", &items::num(x.xp))]), bold(c("hi"))))
                .child(bar((xp::pct(&x) / 100.0) as f32, items::rank_color(x.level))),
            None => next_box().child(marked(&tp("inbox.level.topLevel", &[("level", &x.level.to_string()), ("xp", &items::num(x.xp))]), bold(c("hi")))),
        });
        div()
            .child(eyebrow(&t("inbox.level.eyebrow"), it.at, k))
            .child(hero(&it.id, k, emblem(level, k)))
            .child(div().mt(em(1.5)).flex().gap(em(0.4)).text_size(em(2.0)).font_weight(FontWeight::EXTRA_BOLD).text_color(c("hi")).child(tp("inbox.level.title", &[("n", &level.to_string())])).child("·").child(div().text_color(k).child(r.name())))
            .child(line().child(text))
            .children(boxed)
            .child(actions().child(self.button("nf-board", t("inbox.board"), false, Act::Board, cx)))
            .into_any_element()
    }

    fn week_sheet(&mut self, it: &Item, k: Hsla, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let w = &it.v;
        let start = w["week"].as_str().unwrap_or_default().to_owned();
        let card = hooks::get(cx).week_card.clone().map(|f| f(&start, window, cx));
        let dur = xp::dur(w["seconds"].as_i64().unwrap_or(0));
        div()
            .child(eyebrow(&t("inbox.week.eyebrow"), it.at, k))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(em(1.5))
                    .mt(em(1.25))
                    .children(card.map(|c| div().flex_none().child(c)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(em(16.0))
                            .child(div().flex().items_baseline().gap(em(0.4)).text_color(c("hi")).text_size(em(2.0)).font_weight(FontWeight::EXTRA_BOLD).child(format!("#{}", items::num(w["place"].as_i64().unwrap_or(0)))).child(div().text_color(k).child(tp("inbox.week.of", &[("total", &items::num(w["total"].as_i64().unwrap_or(0)))]))))
                            .child(line().child(format!("{} · {}", items::week_word(&start, true), items::week_range(&start))))
                            .child(div().mt(em(0.875)).text_color(c("txt2")).text_size(em(0.875)).child(marked(&tp("inbox.week.coded", &[("dur", &dur)]), bold(c("hi")))))
                            .child(div().mt(em(0.75)).text_color(c("txt3")).text_size(em(0.75)).child(t("inbox.week.note"))),
                    ),
            )
            .into_any_element()
    }

    fn note_invite_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let n = &it.v;
        let guest = items::guest(cx);
        let id = n["id"].as_str().unwrap_or_default().to_owned();
        let owner = items::who(self.model.read(cx), &n["owner"]);
        let people: Vec<String> = n["members"].as_array().map(|a| a.iter().filter(|m| m["owner"].as_bool() != Some(true)).map(|m| {
            let name = m["name"].as_str().unwrap_or_default();
            if m["invited"].as_bool() == Some(true) { tp("inbox.noteInvite.invited", &[("name", name)]) } else { name.to_owned() }
        }).collect()).unwrap_or_default();
        let title = items::note_title(n).unwrap_or_else(|| t("inbox.noteInvite.untitled"));
        let mut text = tp("inbox.noteInvite.wants", &[("name", &owner.name)]);
        if !people.is_empty() {
            text.push(' ');
            text.push_str(&tp("inbox.noteInvite.also", &[("names", &crate::common::people(&people))]));
        }
        text.push(' ');
        text.push_str(&t("inbox.noteInvite.accept"));
        div()
            .child(eyebrow(&t("inbox.noteInvite.eyebrow"), it.at, k))
            .child(title_line(title))
            .child(div().mt(em(1.0)).text_color(c("txt")).child(text))
            .child(div().mt(em(1.0)).text_color(c("txt")).child(t("inbox.noteInvite.stored")))
            .children(self.signing.as_ref().filter(|(k, _)| *k == id).map(|(_, card)| div().mt(em(2.0)).child(card.clone())))
            .children(self.signing.as_ref().is_none_or(|(k, _)| *k != id).then(|| {
                actions()
                    .child(if guest { self.button("nf-n-in", t("inbox.noteInvite.signIn"), false, Act::NoteSignIn(id.clone()), cx) } else { self.button("nf-n-yes", t("inbox.noteInvite.acceptBtn"), false, Act::NoteAccept(id.clone()), cx) })
                    .child(self.button("nf-n-no", t("inbox.noteInvite.decline"), false, Act::NoteDecline(id), cx))
            }))
            .into_any_element()
    }

    fn env_invite_sheet(&mut self, it: &Item, k: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let n = &it.v;
        let guest = items::guest(cx);
        let id = n["id"].as_str().unwrap_or_default().to_owned();
        let from = if n["invitedBy"].is_object() { n["invitedBy"].clone() } else { n["owner"].clone() };
        let p = items::who(self.model.read(cx), &from);
        let title = n["title"].as_str().unwrap_or_default().to_owned();
        let files: Vec<String> = n["files"].as_array().map(|a| a.iter().filter_map(|f| f["path"].as_str().filter(|s| !s.is_empty()).map(str::to_owned)).collect()).unwrap_or_default();
        let counts_files = tp("env.share.files", &[("count", &files.len().to_string())]);
        let counts_vars = tp("env.variables", &[("count", &n["vars"].as_i64().unwrap_or(0).to_string())]);
        let two = n["members"].as_array().is_none_or(|a| a.iter().filter(|m| m["invited"].as_bool() != Some(true)).count() <= 1);
        let key = format!("inbox.envInvite.text.{}{}", if two { "two" } else { "many" }, if cfg!(windows) { ".win" } else { "" });
        let hero = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(em(1.0))
            .h(em(12.5))
            .mt(em(1.0))
            .mb(em(1.75))
            .relative()
            .rounded(em(1.25))
            .child(glow(c("accent"), 0.2, c("deep")))
            .child(div().absolute().inset_0().rounded(em(1.25)).border_1().border_color(ca("accent", 0.28)))
            .child(av_tile(&p, 4.25, cx).rounded_full())
            .child(bow())
            .child(env_tile(&id, &title, 4.25, true));
        let heading = marked(&tp("inbox.envInvite.heading", &[("name", &p.name), ("title", &title)]), HighlightStyle { color: Some(c("accent-pale")), ..Default::default() });
        div()
            .max_w(em(40.0))
            .mx_auto()
            .child(eyebrow(&t("inbox.envInvite.eyebrow"), it.at, k))
            .child(hero)
            .child(div().text_color(c("hi")).text_size(em(1.625)).font_weight(FontWeight::BOLD).child(heading))
            .child(div().mt(em(0.75)).text_color(c("txt2")).text_size(em(0.9375)).child(tp(&key, &[("files", &counts_files), ("vars", &counts_vars)])))
            .when(!files.is_empty(), |d| {
                d.child(div().flex().flex_wrap().gap(em(0.375)).mt(em(1.0)).children(files.iter().map(|f| div().flex().items_center().h(em(1.625)).px(em(0.5)).rounded(em(0.44)).border_1().border_color(ca("accent", 0.28)).bg(ca("deep", 0.3)).text_color(c("txt2")).text_size(em(0.75)).font_family(orbiterm_ui::mono()).child(f.clone()))))
            })
            .children(self.signing.as_ref().filter(|(k, _)| *k == id).map(|(_, card)| div().mt(em(1.75)).child(card.clone())))
            .children(self.signing.as_ref().is_none_or(|(k, _)| *k != id).then(|| {
                actions()
                    .mt(em(1.75))
                    .child(if guest { self.button("nf-e-in", t("inbox.envInvite.signIn"), true, Act::EnvSignIn(id.clone()), cx) } else { self.button("nf-e-open", t("inbox.envInvite.open"), true, Act::EnvOpen(id.clone()), cx) })
                    .child(self.button("nf-e-no", t("inbox.envInvite.decline"), false, Act::EnvDecline(id), cx))
            }))
            .child(div().flex().items_start().gap(em(0.5)).mt(em(1.5)).text_color(c("txt3")).text_size(em(0.75)).child(icon(icons::PIN, 0.8, c("txt3"))).child(t("inbox.envInvite.stored")))
            .into_any_element()
    }
}
