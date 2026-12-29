//! Who is in a share (Swift EnvPeopleView): the people with what each did last, the invites still waiting, adding friends, the
//! names kept only on this computer, and stopping or leaving the share.

use crate::hub::HubPage;
use crate::kit::{self, Kind, Size, Step, btn, ic, r, round};
use crate::icons;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::Input;
use orbiterm_base::{t, tp};
use orbiterm_env::kit::{self as ek, Role as Part};
use orbiterm_env::people::{AddCard, AddStage, Ask, Danger, PeopleModel, Who};
use orbiterm_env::streamer;
use orbiterm_env::types::OnlyMeFile;
use orbiterm_ui::menu::{ButtonPlace, Item, Place};
use orbiterm_ui::{c, ca, mono, one_line, shape, tip};
use std::sync::Arc;

type Model = Arc<PeopleModel>;

/// Runs something on the model when what it is given to is pressed.
fn on(m: &Model, f: impl Fn(&Model) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let m = m.clone();
    move |_, _, _| f(&m)
}

pub(crate) fn pane(m: &Model, page: &HubPage, cx: &mut Context<HubPage>) -> AnyElement {
    let Some(st) = m.state() else { return div().into_any_element() };
    let can_add = st.manager && st.adding.is_none();
    let title = |d: Div| d.px(r(0.25)).pb(r(0.625));
    let inside = st.inside.iter().enumerate().map(|(i, w)| row(m, i, i + 1 == st.inside.len(), w, cx)).collect();
    let waiting: Vec<AnyElement> = st.waiting.iter().enumerate().map(|(i, w)| row(m, st.inside.len() + i, i + 1 == st.waiting.len(), w, cx)).collect();
    div()
        .child(
            title(div().flex().items_center().gap(r(0.75)).min_h(r(1.75)))
                .child(kit::section(t("env.share.manage.people"), Some(st.inside.len().to_string()), false, false).flex_1())
                .when(can_add, |d| d.child(btn("people-add", t("env.people.add"), Kind::Primary, Size::Sm).icon(icons::PERSON_ADD).click(on(m, |m| m.set_adding(true))))),
        )
        .children(st.adding.as_ref().map(|a| add_card(m, a, page, cx)))
        .child(kit::card(inside))
        .when(!waiting.is_empty(), |d| {
            d.child(title(kit::section(t("env.share.manage.waiting"), Some(waiting.len().to_string()), false, false).pt(r(1.75)))).child(kit::card(waiting))
        })
        .when(!st.manager, |d| d.child(kit::note(icons::INFO, tp("env.people.notManager", &[("name", &st.owner_name)])).px(r(0.25)).pt(r(0.625))))
        .when(!st.only_me.is_empty(), |d| {
            d.child(
                title(div().flex().items_center().gap(r(0.75)).pt(r(1.75)))
                    .child(kit::section(t("env.share.manage.onlyMe.title"), None, false, false).flex_1())
                    .child(one_line(t("env.people.onlyMe.sub")).text_size(r(0.75)).text_color(c("txt3"))),
            )
            .child(kit::card(st.only_me.iter().enumerate().map(|(i, f)| only_me(m, i, f, cx)).collect()))
            .child(kit::note(icons::INFO, t("env.people.onlyMe.note")).px(r(0.25)).pt(r(0.625)))
        })
        .child(danger(m, &st.danger).mt(r(1.75)))
        .into_any_element()
}

// ---------- a person ----------

/// What this account may do to a person: the "…" and the right-click menu are the same list.
fn actions(m: &Model, w: &Who) -> Vec<Item> {
    let mut items = Vec::new();
    let ask = |label: &str, a: Ask, red: bool| {
        let m = m.clone();
        let act = move |_: &mut Window, _: &mut App| m.set_ask(Some(a.clone()));
        if red { Item::danger(t(label), act) } else { Item::new(t(label), act) }
    };
    let id = w.person.id.clone();
    if w.role == Part::Invited {
        if w.can_remove {
            items.push(ask("env.share.manage.cancelInvite", Ask::Cancel(id), true));
        }
        return items;
    }
    if w.can_make_admin {
        let (m, id) = (m.clone(), id.clone());
        items.push(Item::new(t("env.share.manage.makeAdmin"), move |_, _| m.make_admin(&id)));
    }
    if w.can_demote {
        items.push(ask(if w.me { "env.share.manage.stopAdmin" } else { "env.share.manage.removeAdmin" }, Ask::Demote(id.clone()), false));
    }
    if w.can_remove {
        if !items.is_empty() {
            items.push(Item::Separator);
        }
        items.push(ask("env.share.manage.remove", Ask::Remove(id), true));
    }
    items
}

fn row(m: &Model, i: usize, last: bool, w: &Who, cx: &mut Context<HubPage>) -> AnyElement {
    let waits = w.role == Part::Invited;
    let busy = w.busy.as_ref().map(|b| b.render());
    let open = busy.is_none() && !actions(m, w).is_empty();
    let face = if waits {
        kit::face_waiting(&w.person, 2.25, cx)
    } else {
        kit::face(&w.person, 2.25, cx).when(w.me, |d| d.border(px(1.5)).border_color(c("accent-pale")))
    };
    let menu = |m: &Model, w: &Who| {
        let (m, w) = (m.clone(), w.clone());
        move |page: &mut HubPage, at: Place, window: &mut Window, cx: &mut Context<HubPage>| page.popup(actions(&m, &w), at, window, cx)
    };
    let (dots, right) = (menu(m, w), menu(m, w));
    let retry = w.person.id.clone();
    let cancel = w.person.id.clone();
    let line = div()
        .id(("person", i))
        .flex()
        .map(|d| if w.error.is_some() { d.items_start() } else { d.items_center() })
        .gap(r(0.75))
        .min_h(r(3.5))
        .py(r(0.5))
        .pl(r(1.0))
        .pr(r(0.875))
        .when(busy.is_some(), |d| d.opacity(0.62))
        .when(open, |d| d.on_mouse_down(MouseButton::Right, cx.listener(move |page, ev: &MouseDownEvent, window, cx| right(page, ev.position.into(), window, cx))))
        .child(face)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(r(0.375))
                        .child(one_line(w.person.name.clone()).text_size(r(0.875)).font_weight(FontWeight::SEMIBOLD).text_color(if waits { c("txt") } else { c("hi") }))
                        .children(ek::tag(w.person.tag).map(|tag| div().flex_none().font_family(mono()).text_size(r(0.6875)).text_color(c("txt3")).child(tag)))
                        .when(w.me, |d| d.child(div().flex_none().text_size(r(0.6875)).font_weight(FontWeight::SEMIBOLD).text_color(c("accent-soft")).child(t("env.kit.you")))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(r(0.375))
                        .pt(r(0.1875))
                        .child(kit::role_chip(w.role))
                        .children(w.detail.as_ref().map(|d| one_line(d.render()).text_size(r(0.75)).text_color(c("txt2")))),
                )
                .children(w.error.as_ref().map(|e| {
                    div()
                        .flex()
                        .items_center()
                        .gap(r(0.625))
                        .pt(r(0.375))
                        .child(kit::trouble(e.render()))
                        .child(btn(("person-retry", i), t("env.kit.retry"), Kind::Danger, Size::Xs).click(on(m, move |m| m.retry(&retry))))
                })),
        )
        .map(|d| match busy {
            Some(words) => d.child(div().flex().flex_none().items_center().gap(r(0.5)).text_size(r(0.75)).text_color(c("txt2")).child(kit::spinner(("person-spin", i), 0.875, c("txt2"), cx)).child(words)),
            None if waits && w.can_remove => d.child(btn(("person-back", i), t("env.share.manage.takeBack"), Kind::Ghost, Size::Sm).icon(icons::UNDO).click(on(m, move |m| m.set_ask(Some(Ask::Cancel(cancel.clone())))))),
            None if open => {
                let place = ButtonPlace::default();
                let more = place.clone();
                let button = round(("person-more", i), icons::DOTS, tp("env.kit.actions", &[("name", &w.person.name)]), Size::Sm)
                    .click(cx.listener(move |page, _, window, cx| dots(page, more.right_below(px(6.0)), window, cx)));
                d.child(div().relative().flex_none().child(place.mark()).child(button))
            }
            None => d,
        });
    let question = w.confirm.as_ref().map(|q| {
        let ask = kit::Confirm {
            id: i + 1,
            icon: match q.ask {
                Ask::Cancel(_) => icons::UNDO,
                Ask::Demote(_) => icons::SHIELD,
                _ => icons::PERSON_OFF,
            },
            title: q.title.render(),
            text: q.text.render(),
            button: q.button.render(),
            warm: false,
            busy: None,
            error: None,
        };
        kit::ends(ask.draw(on(m, |m| m.set_ask(None)), on(m, |m| m.confirm())), false, last)
    });
    div().child(line).children(question).into_any_element()
}

// ---------- adding people ----------

fn add_card(m: &Model, a: &AddCard, page: &HubPage, cx: &mut Context<HubPage>) -> Div {
    let working = matches!(a.stage, AddStage::Busy | AddStage::Added);
    let quiet = |text: String| div().text_color(c("txt2")).child(text).into_any_element();
    let friends = if a.pool == 0 {
        quiet(t(if a.no_friends { "env.share.sheet.noFriends" } else { "env.people.addNone" }))
    } else if a.shown.is_empty() {
        quiet(tp("env.share.picker.none", &[("query", &a.query)]))
    } else {
        let tiles: Vec<AnyElement> = a
            .shown
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let (m, id) = (m.clone(), p.id.clone());
                kit::friend(("add-friend", i), p, a.picked.contains(&p.id), cx, move |_, _| m.toggle_pick(&id)).into_any_element()
            })
            .collect();
        div().id("add-friends").grid().grid_cols(3).gap(r(0.5)).max_h(r(18.0)).overflow_y_scroll().when(working, |d| d.opacity(0.5)).children(tiles).into_any_element()
    };
    let n = a.picked.len();
    let words = if n > 1 { tp("env.share.manage.invite_other", &[("count", &n.to_string())]) } else { t("env.share.manage.invite_one") };
    let (step, said) = match a.stage {
        AddStage::Idle => (Step::Idle, String::new()),
        AddStage::Busy => (Step::Busy, t("env.share.manage.inviting")),
        AddStage::Added => (Step::Done, t("env.share.manage.invitedDone")),
        AddStage::Failed => (Step::Failed, t("env.kit.retry")),
    };
    let body = div()
        .p(r(1.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(r(0.625))
                .pb(r(0.75))
                .child(kit::search(Input::new(&page.search), None).flex_1())
                .child(div().flex_none().text_size(r(0.75)).text_color(c("txt2")).child(kit::count("env.people.addable", a.pool))),
        )
        .child(friends)
        .children(a.error.as_ref().map(|e| kit::trouble(e.render()).pt(r(0.625))))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(r(0.5))
                .pt(r(0.875))
                .child(btn("add-cancel", t("env.kit.cancel"), Kind::Second, Size::Md).off(working).click(on(m, |m| m.set_adding(false))))
                .child(btn("add-go", words, Kind::Primary, Size::Md).off(!a.can_add && !working).step(step, said).click(on(m, |m| m.add()))),
        );
    kit::card(vec![body.into_any_element()]).mb(r(0.75))
}

// ---------- names kept only here ----------

fn only_me(m: &Model, i: usize, f: &OnlyMeFile, cx: &mut Context<HubPage>) -> AnyElement {
    let keep = (!f.others.is_empty()).then(|| {
        let (m, file) = (m.clone(), f.clone());
        let place = ButtonPlace::default();
        let under = place.clone();
        let button = btn(("only-keep", i), t("env.people.onlyMe.keep"), Kind::Second, Size::Xs).icon(icons::PLUS).click(cx.listener(move |page, ev: &ClickEvent, window, cx| {
            let items = file
                .others
                .iter()
                .map(|n| {
                    let (m, path, n) = (m.clone(), file.path.clone(), n.clone());
                    Item::new(streamer::alias_name(&n), move |_, _| m.set_only_me(&path, &n, true))
                })
                .collect();
            // The Mac's comes at the pointer.
            page.popup(items, if cfg!(target_os = "macos") { ev.position().into() } else { under.right_below(px(6.0)) }, window, cx);
        }));
        div().relative().flex_none().child(place.mark()).child(button)
    });
    let names = f.mine.iter().enumerate().map(|(j, n)| {
        let (m, path, name) = (m.clone(), f.path.clone(), n.clone());
        let help = t("env.share.manage.onlyMe.remove");
        kit::chip(streamer::alias_name(n), Some(icons::LOCK), true).pr(r(0.375)).child(
            div()
                .id(ElementId::Name(format!("only-{i}-{j}").into()))
                .role(Role::Button)
                .aria_label(format!("{help}: {}", streamer::alias_name(n)))
                .tooltip(tip(help))
                .flex()
                .items_center()
                .justify_center()
                .size(r(1.125))
                .rounded(r(0.25))
                .cursor(shape::pointer())
                .tab_index(0)
                .focus_visible(|s| s.bg(ca("accent", 0.3)))
                .hover(|s| s.bg(ca("accent", 0.18)))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(move |_, _, _| m.set_only_me(&path, &name, false))
                .child(ic(icons::CROSS, 0.6875, c("txt3"))),
        )
    });
    div()
        .flex()
        .flex_col()
        .gap(r(0.625))
        .py(r(0.875))
        .px(r(1.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(r(0.4375))
                .child(ic(icons::DOC, 0.875, c("txt2")))
                .child(div().flex_1().min_w_0().child(kit::path(&streamer::alias_path(&f.path), 0.8125)))
                .children(keep),
        )
        .map(|d| {
            if f.mine.is_empty() {
                d.child(div().text_size(r(0.75)).text_color(c("txt3")).child(t("env.people.onlyMe.none")))
            } else {
                d.child(div().flex().flex_wrap().gap(r(0.375)).children(names))
            }
        })
        .into_any_element()
}

// ---------- the end ----------

fn danger(m: &Model, d: &Danger) -> Div {
    let icon = if d.owner { icons::STOP } else { icons::DOOR };
    let ask = if d.owner { Ask::Stop } else { Ask::Leave };
    let line = div()
        .flex()
        .items_center()
        .gap(r(1.0))
        .py(r(0.875))
        .px(r(1.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(r(0.875)).font_weight(FontWeight::SEMIBOLD).text_color(c("hi")).child(d.label.render()))
                .child(div().pt(r(0.1875)).text_size(r(0.75)).text_color(c("txt3")).child(d.text.render())),
        )
        .child(btn("end", d.label.render(), Kind::Danger, Size::Sm).icon(icon).off(d.confirm.is_some()).click(on(m, move |m| m.set_ask(Some(ask.clone())))));
    let question = d.confirm.as_ref().map(|q| {
        let ask = kit::Confirm { id: 0, icon, title: q.title.render(), text: q.text.render(), button: q.button.render(), warm: false, busy: d.busy.as_ref().map(|b| b.render()), error: d.error.as_ref().map(|e| e.render()) };
        kit::ends(ask.draw(on(m, |m| m.set_ask(None)), on(m, |m| m.confirm())), false, true).into_any_element()
    });
    kit::card(vec![div().child(line).children(question).into_any_element()])
}
