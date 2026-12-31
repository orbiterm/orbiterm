//! "Where should the files go?" (Swift EnvInviteView's LinkView): the folder of this computer a share is tied to, what adding
//! does to each file (names and counts only), and the one button that adds. The hub shows it at its right; an offer's
//! "Choose…" shows it in a sheet.

use crate::kit::{self, Lap, Move, Kind, MARK, Orbit, Size, Step, btn, ic, os, r};
use crate::{hub, icons};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_env::hub::PillKind;
use orbiterm_env::kit::{self as ek, os_key};
use orbiterm_env::link::{LinkModel, LinkState, Outcome, Phase, Preview};
use orbiterm_env::streamer;
use orbiterm_ui::hand::{self, Pieces};
use orbiterm_ui::{c, ca, hair, layer, one_line, shape};
use std::sync::Arc;

/// Return: add, or close when it is done.
pub(crate) fn go(m: &Arc<LinkModel>) {
    match m.state().phase {
        Phase::Choosing => m.add(),
        Phase::Done => m.close(),
        Phase::Adding => {}
    }
}

/// Esc: the question's "Cancel", else "Later".
pub(crate) fn back(m: &Arc<LinkModel>) {
    let st = m.state();
    if st.leave_busy || st.phase == Phase::Adding {
        return;
    }
    if st.leaving { m.ask_leave(false) } else { m.close() }
}

/// Runs something on the step when what it is given to is pressed.
fn on(m: &Arc<LinkModel>, f: impl Fn(&Arc<LinkModel>) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let m = m.clone();
    move |_, _, _| f(&m)
}

fn choose_folder(m: &Arc<LinkModel>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let m = m.clone();
    move |_, _, cx| {
        let m = m.clone();
        hub::choose_folder(cx, move |folder| m.choose(folder));
    }
}

/// The step: what it asks, scrolling, and its answers, which stay at the bottom when it is taller than the page.
pub(crate) fn pane(m: &Arc<LinkModel>, scroll: &ScrollHandle, cx: &mut App) -> AnyElement {
    let st = m.state();
    let win = cfg!(windows);
    let wide = |d: Div| div().px(r(2.5)).child(d.max_w(r(42.0)).mx_auto());
    let (content, foot) = match (&st.phase, &st.outcome) {
        (Phase::Done, Some(o)) => (done(&st, o), div().flex().justify_end().child(btn("link-close", t("env.invite.done.close"), if win { Kind::Primary } else { Kind::Second }, if win { Size::Lg } else { Size::Md }).click(on(m, |m| m.close())))),
        _ => (ask(m, &st, cx), foot(m, &st)),
    };
    let content = wide(content.pt(r(if win { 2.0 } else { 2.5 })).when(hand::own(), |d| d.pb(r(1.5))));
    // The Mac's last page comes anew.
    let content = kit::anew("link-page", !win && st.phase == Phase::Done, Move::Out(0.24), |k, _| kit::rise(content, k).into_any_element());
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(div().id("link-scroll").track_scroll(scroll).map(|d| if cfg!(windows) { d.flex_1() } else { d.flex_initial() }).min_h_0().overflow_y_scroll().scroll_bar(orbiterm_ui::scroll::light()).child(content))
        // What scrolls under the answers fades into their ground.
        .child(wide(foot.map(|d| if cfg!(windows) { d.pt(r(1.0)).pb(r(1.25)) } else { d.py(r(1.5)) })).flex_none().relative().bg(kit::fade_in(kit::win_bottom(), 0.35)).children(hand::parting()))
        .into_any_element()
}

fn ask(m: &Arc<LinkModel>, st: &LinkState, cx: &mut App) -> Div {
    let found = (st.candidates.len() > usize::from(cfg!(not(windows)))).then(|| kit::count("env.invite.folder.found", st.candidates.len()));
    div()
        .child(head(st, cx))
        .child(section(t("env.invite.folder"), found, folder(m, st)))
        .when(st.linked_elsewhere, |d| d.child(warn(icons::WARN, t("env.invite.folder.linked"), c(if hand::own() { "red" } else if cfg!(windows) { "red-soft" } else { "amber" })).pt(r(0.5))))
        .when(st.root.is_some() && !st.previews.is_empty(), |d| {
            let asks = (st.asking && cfg!(not(windows))).then(|| warn(icons::POINTING, t("env.invite.ask"), c("amber")).pb(r(0.625)));
            let list = kit::card(st.previews.iter().enumerate().map(|(i, p)| preview(m, st, i, p)).collect());
            d.child(section_with(t("env.invite.preview"), Some(t("env.invite.preview.note")), asks, list))
        })
}

fn warn(svg: &'static str, text: String, color: Hsla) -> Div {
    div().flex().gap(r(0.5)).px(r(0.25)).text_size(r(0.75)).text_color(color).child(div().pt(r(0.1)).child(ic(svg, os(0.75, 0.8), color))).child(div().flex_1().min_w_0().child(text))
}

fn section(title: String, trailing: Option<String>, list: impl Styled + IntoElement + 'static) -> Div {
    section_with(title, trailing, None, list)
}

fn section_with(title: String, trailing: Option<String>, between: Option<Div>, list: impl Styled + IntoElement + 'static) -> Div {
    let end = trailing.map(|s| one_line(s).text_size(r(0.75)).text_color(c("txt3")).into_any_element());
    kit::listed(1.75, kit::section(title, None, false, false), end, between.map(IntoElement::into_any_element), list)
}

fn head(st: &LinkState, cx: &mut App) -> Div {
    let from = tp("env.invite.from", &[("name", MARK[0]), ("title", &st.title)]);
    div()
        .flex()
        .items_center()
        .gap(r(1.75))
        .when(cfg!(not(windows)), |d| d.pt(r(0.25)))
        .pb(r(1.75))
        .child(kit::handoff(&st.from, &ek::tile_letter(&st.title), ek::tile_variant(&st.share.id), 3.0, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().flex().child(kit::title(t("env.invite.title"), 1.375, 1.0)))
                .child(facts().pt(r(0.375)).child(kit::rich(&from, vec![kit::strong(&st.from.name, kit::name_ink())])).child(kit::dot()).children(counts(st).into_iter().take(if cfg!(windows) { 1 } else { 3 }))),
        )
}

fn facts() -> Div {
    div().flex().flex_wrap().items_center().gap(r(0.875)).whitespace_nowrap().text_size(r(0.75)).text_color(hand::either(c("txt2"), c("txt3")))
}

/// "**2** files · **12** variables".
fn counts(st: &LinkState) -> Vec<AnyElement> {
    let (files, vars) = (st.share.files.len(), st.share.vars.max(0) as usize);
    vec![
        kit::stress(&kit::count("env.share.files", files), &files.to_string()).into_any_element(),
        kit::dot().into_any_element(),
        kit::stress(&kit::count("env.variables", vars), &vars.to_string()).into_any_element(),
    ]
}

// ---------- the folder ----------

fn folder(m: &Arc<LinkModel>, st: &LinkState) -> Stateful<Div> {
    if !st.searched {
        let row = div()
            .flex()
            .items_center()
            .gap(r(0.625))
            .py(r(1.0))
            .px(r(1.125))
            .map(|d| if cfg!(windows) { d.text_size(r(0.75)).text_color(c("txt3")) } else { d.text_color(c("txt2")) })
            .child(kit::spinner(0.875, c("txt3")))
            .child(t(&os_key("env.invite.folder.searching")));
        return kit::card(vec![row.into_any_element()]).id("link-searching");
    }
    if st.candidates.is_empty() && st.root.is_none() {
        let row = div()
            .flex()
            .items_center()
            .gap(r(1.0))
            .py(r(1.0))
            .pl(r(1.125))
            .pr(r(1.0))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(r(2.5))
                    .rounded(r(0.75))
                    .relative()
                    .bg(hand::either(ca("deep", 0.5), transparent_black()))
                    .child(kit::dashes(1.0, Some(0.75), hand::either(c("faint"), kit::hair2()), [3.0, 2.5]).inset_0())
                    .child(ic(icons::FOLDER, os(0.875, 1.0), c("txt3"))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(kit::name_ink()).child(t("env.invite.folder.none.title")))
                    .child(kit::spread(div(), 0.75, 15.0, 0.3, 1.45).pt(r(0.1875)).text_color(c("txt3")).child(t("env.invite.folder.none.text"))),
            )
            .child(btn("link-choose", t("env.invite.folder.choose"), Kind::Second, Size::Sm).icon(icons::FOLDER).click(choose_folder(m)));
        return kit::card(vec![row.into_any_element()]).id("link-none");
    }
    let many = st.candidates.len() > 1;
    let mut rows: Vec<AnyElement> = Vec::new();
    for (i, known) in st.candidates.iter().enumerate() {
        let why = t(if !known.same {
            "env.invite.folder.maybe.why"
        } else if known.worktree {
            "env.invite.folder.same.worktree"
        } else if many && cfg!(not(windows)) {
            "env.invite.folder.same"
        } else {
            "env.invite.folder.same.matched"
        });
        rows.push(option(m, st, i, &known.known.root, Some(known.same), why));
    }
    if let Some(root) = st.root.as_ref().filter(|_| st.picked) {
        rows.push(option(m, st, rows.len(), root, None, t("env.invite.folder.picked")));
    }
    let other = btn("link-other", t("env.invite.folder.other"), Kind::Second, Size::Xs).icon(icons::FOLDER).off(st.phase != Phase::Choosing).click(choose_folder(m));
    rows.push(div().flex().justify_end().py(r(0.5)).px(r(0.75)).child(other).into_any_element());
    kit::card(rows).id("link-folders").role(Role::RadioGroup).aria_label(t("env.invite.folder"))
}

/// One folder to pick: its path and why it is there, and whether it is the same repo.
fn option(m: &Arc<LinkModel>, st: &LinkState, i: usize, root: &str, same: Option<bool>, why: String) -> AnyElement {
    let picked = st.root.as_deref() == Some(root);
    let shown = streamer::folder_text(root);
    let (to, free) = (root.to_owned(), st.phase == Phase::Choosing);
    kit::ends(div(), i == 0, false)
        .id(("link-folder", i))
        .role(Role::RadioButton)
        .aria_label(format!("{shown}, {why}"))
        .aria_toggled(kit::toggled(picked))
        .flex()
        .items_center()
        .gap(r(0.75))
        .min_h(r(3.0))
        .py(r(0.5))
        .pl(r(1.0))
        .pr(r(0.875))
        .when(picked && hand::own(), |d| d.as_your_row())
        .when(picked && !hand::own(), |d| d.bg(linear_gradient(90.0, linear_color_stop(ca("accent", 0.16), 0.0), linear_color_stop(ca("accent", 0.04), 1.0))))
        .when(free, |d| {
            d.cursor(shape::pointer())
                .tab_index(0)
                .focus_visible(|s| s.bg(hand::touch(0.2)))
                .when(!picked, |d| d.hover(|s| s.bg(hand::either(ca("txt", 0.045), hand::touch(0.0)))))
                .on_click(on(m, move |m| m.choose(&to)))
        })
        .child(kit::radio(picked))
        .child(ic(icons::FOLDER, os(0.8125, 0.9375), c(hand::either("accent-soft", "amber"))))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(kit::folder(shown).font_weight(FontWeight::SEMIBOLD).text_color(if picked { hand::either(c("hi"), hand::on()) } else { hand::either(c("hi"), c("sky")) }))
                .child(one_line(why).pt(r(0.1875)).text_size(r(0.75)).text_color(c("txt3"))),
        )
        .children(same.or(cfg!(windows).then_some(false)).map(|same| {
            if same { kit::tag(t("env.invite.folder.same"), Some(icons::CHECK), PillKind::Ok) } else { kit::tag(t("env.invite.folder.maybe"), None, PillKind::Off) }
        }))
        .into_any_element()
}

// ---------- the preview ----------

/// How many names are the same, differ or are only here, or that the file is new.
fn marks(p: &Preview) -> Vec<Div> {
    let win = cfg!(windows);
    let mut out = Vec::new();
    if p.no_folder.is_some() && !win {
        return vec![kit::tag(t("env.invite.preview.skipped"), Some(icons::WARN), PillKind::Warn)];
    }
    if p.creates {
        out.push(kit::tag(t("env.invite.preview.create"), Some(icons::PLUS), PillKind::Ok));
    } else if !p.blind {
        for (key, n, kind) in [("same", p.same, PillKind::Off), ("different", p.different.len(), PillKind::Warn), ("mine", p.mine.len(), PillKind::Off)] {
            if n > 0 || (key == "same" && !win) {
                out.push(kit::tag(kit::count(&format!("env.invite.preview.{key}"), n), None, kind));
            }
        }
    } else if !win {
        out.push(kit::tag(t("env.invite.preview.here"), Some(icons::CHECK), PillKind::Off));
    }
    if p.no_folder.is_some() {
        out.push(kit::tag(t("env.invite.preview.skipped"), None, PillKind::Off));
    }
    out
}

/// What adding does to the file, in a line.
fn says(p: &Preview, accepted: bool) -> Option<Div> {
    let win = cfg!(windows);
    let shown = streamer::alias_path(&p.path);
    let last = shown.rsplit('/').next().unwrap_or_default();
    let file = if win { &shown } else { last };
    let (svg, color, text) = if let Some(dir) = &p.no_folder {
        let text = tp("env.invite.preview.noFolder", &[("dir", &streamer::alias_dir(dir)), ("file", last)]);
        if win { (icons::INFO, c("txt2"), text) } else { (icons::WARN, c("amber"), text) }
    } else if p.creates {
        let blind = p.blind || if win { p.total == 0 } else { !accepted };
        let text = if blind { tp("env.invite.preview.createdBlind", &[("file", file)]) } else { tp("env.invite.preview.created", &[("file", file), ("vars", &kit::count("env.variables", p.total))]) };
        (icons::INFO, c("txt2"), text)
    } else if p.blind && !win {
        (icons::INFO, c("txt2"), t("env.invite.preview.compare"))
    } else {
        return None;
    };
    Some(div().flex().gap(r(0.4375)).pt(r(0.375)).pl(r(1.5)).text_size(r(0.75)).text_color(color).child(div().pt(r(0.1)).child(ic(svg, os(0.6875, 0.75), color))).child(div().flex_1().min_w_0().child(text)))
}

fn preview(m: &Arc<LinkModel>, st: &LinkState, i: usize, p: &Preview) -> AnyElement {
    let free = st.phase == Phase::Choosing;
    // Windows says what adding does after the names, the Mac before them.
    let (before, after) = if cfg!(windows) { (None, says(p, st.accepted)) } else { (says(p, st.accepted), None) };
    let differ = p.different.iter().enumerate().map(|(j, name)| {
        let (path, n, model) = (p.path.clone(), name.clone(), m.clone());
        let both = [t("env.invite.preview.theirs"), t("env.invite.preview.keepMine")];
        let shown = streamer::alias_name(name);
        div()
            .flex()
            .items_center()
            .gap(r(0.75))
            .pt(r(0.625))
            .pl(r(1.5))
            .child(div().flex_1().min_w_0().flex().child(kit::var(&shown)))
            .child(kit::either(ElementId::Name(format!("link-differ-{i}-{j}").into()), shown, both, st.keeps(&p.path, name), !free, move |mine, _, _| model.set_keep(&path, &n, mine)))
    });
    let danger = p.danger.iter().enumerate().filter(|_| p.no_folder.is_none()).map(|(j, name)| {
        let ticked = st.adds(&p.path, name);
        let (path, n, shown) = (p.path.clone(), name.clone(), streamer::alias_name(name));
        div()
            .flex()
            .items_center()
            .gap(r(0.625))
            .mt(r(0.625))
            .ml(r(1.5))
            .py(r(0.5))
            .px(r(0.625))
            .rounded(r(0.625))
            .border_1()
            .map(|d| if hand::own() { d.relative().border_color(transparent_black()).child(kit::dashes(1.0, None, c("red"), [3.0, 3.0])) } else { d.border_color(ca("red", 0.3)).bg(ca("red", 0.08)) })
            .text_size(r(0.75))
            .child(ic(os(icons::SHIELD_WARN, icons::SHIELD), os(0.75, 0.875), c(hand::either("red-soft", "red"))))
            .child(div().flex_1().min_w_0().child(kit::rich(&tp("env.invite.preview.danger", &[("key", MARK[0])]), vec![kit::name_tag(&shown, true)])))
            .child(
                div()
                    .id(ElementId::Name(format!("link-danger-{i}-{j}").into()))
                    .role(Role::CheckBox)
                    .aria_label(format!("{} {shown}", t("env.invite.preview.dangerAdd")))
                    .aria_toggled(kit::toggled(ticked))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(r(0.375))
                    .rounded(r(0.3125))
                    .text_color(c("txt2"))
                    .when(free, |d| d.cursor(shape::pointer()).tab_index(0).focus_visible(|s| s.bg(hand::touch(0.2))).on_click(on(m, move |m| m.set_add(&path, &n, !ticked))))
                    .child(kit::tick(ticked, false))
                    .child(t("env.invite.preview.dangerAdd")),
            )
    });
    div()
        .py(r(0.875))
        .px(r(1.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(r(0.5))
                .child(ic(if p.creates { icons::DOC_IN } else { icons::DOC }, os(0.8125, 1.0), c("txt")))
                .child(div().flex_1().min_w_0().child(kit::path(&streamer::alias_path(&p.path), hand::either(c("hi"), c("txt3")), kit::name_ink())))
                .child(div().flex().flex_none().gap(r(0.375)).children(marks(p))),
        )
        .children(before)
        .children(differ)
        .children(danger)
        .when(!p.mine.is_empty(), |d| d.child(only_mine(&p.mine)))
        .children(after)
        .into_any_element()
}

/// "LOCAL_PORT is only yours; it stays here and isn't sent." Three names at most, then "+n".
fn only_mine(names: &[String]) -> Div {
    let shown = names.len().min(3);
    let more = names.len() - shown;
    let marks = MARK[..shown].join(" ") + &if more > 0 { format!(" {}", kit::count("env.kit.faces.plus", more)) } else { String::new() };
    let line = orbiterm_env::api::Msg::with("env.invite.preview.onlyMine", &[("names", marks), ("count", names.len().to_string())]).render();
    div()
        .flex()
        .gap(r(0.4375))
        .pt(r(0.625))
        .pl(r(1.5))
        .text_size(r(0.75))
        .text_color(c("txt2"))
        .child(div().pt(r(0.1)).child(ic(icons::LOCK, 0.75, c("txt2"))))
        .child(div().flex_1().min_w_0().child(kit::rich(&line, names.iter().take(shown).map(|n| kit::name_tag(&streamer::alias_name(n), false)).collect())))
}

// ---------- the answers ----------

fn foot(m: &Arc<LinkModel>, st: &LinkState) -> Div {
    let free = st.phase == Phase::Choosing;
    let ask = (st.can_leave && st.leaving).then(|| {
        let (title, text, go) = if st.joined {
            (tp("env.invite.leave.title", &[("title", &st.title)]), t("env.invite.leave.text"), t("env.invite.leave.go"))
        } else {
            (t("env.invite.decline.title"), tp(&os_key("env.invite.decline.text"), &[("name", &st.from.name)]), t("env.invite.decline.go"))
        };
        kit::Confirm {
            id: 0,
            icon: if st.joined { icons::DOOR } else { icons::CROSS },
            title,
            text,
            button: go,
            warm: false,
            busy: st.leave_busy.then(|| t("env.invite.leave.busy")),
            error: st.leave_error.as_ref().map(|e| e.render()),
        }
    });
    let win = cfg!(windows);
    let sure = (st.can_leave && (ask.is_some() || !win)).then(|| kit::asking("link-ask", ask, |d| d.rounded(r(0.75)).overflow_hidden(), on(m, |m| m.ask_leave(false)), on(m, |m| m.leave())));
    let left = if st.can_leave {
        Some(btn("link-leave", t("env.invite.leave"), Kind::GhostDanger, Size::Md).off(!free || (st.leaving && !win)).click(on(m, |m| m.ask_leave(true))))
    } else if win || st.root.is_some() {
        Some(btn("link-not-here", t("env.invite.notHere"), if win { Kind::GhostDanger } else { Kind::Ghost }, Size::Md).help(t("env.invite.notHere.help")).off(!free).click(on(m, |m| m.not_here())))
    } else {
        None
    };
    // The question opens above the buttons on the Mac, under them on Windows.
    let (before, after) = if win { (None, sure) } else { (sure, None) };
    let later = t(if st.accepted { "env.invite.later.help" } else { "env.invite.later.help.waiting" });
    div()
        .flex()
        .flex_col()
        .gap(r(0.625))
        .children(before)
        .when(st.asking && win, |d| d.child(warn(icons::WARN, t("env.invite.ask"), c("amber"))))
        .children(st.error.as_ref().map(|e| kit::trouble(e.render()).px(r(0.25))))
        .child(
            div()
                .flex()
                .items_center()
                .gap(r(0.625))
                .children(left)
                .child(div().flex_1())
                .child(btn("link-later", t("env.invite.later"), Kind::Second, Size::Md).help(later).off(!free || st.leave_busy).click(on(m, |m| m.close())))
                .child(
                    btn("link-add", t("env.invite.add"), Kind::Primary, Size::Lg)
                        .icon(icons::CHECK)
                        .off(!st.can_add || st.leave_busy)
                        .step(if !free { Step::Busy } else if st.error.is_some() && !win { Step::Failed } else { Step::Idle }, if free { t("env.invite.add") } else { t("env.invite.adding") })
                        .click(on(m, |m| m.add())),
                ),
        )
        .children(after)
}

// ---------- added ----------

/// The step's own end, when no hub takes over: what was added, and the project with its people.
fn done(st: &LinkState, o: &Outcome) -> Div {
    let seats: Vec<_> = std::iter::once(st.share.owner.clone())
        .chain(st.share.members.iter().filter(|p| p.invited != Some(true) && p.id != st.share.owner.id).map(|p| p.person()))
        .map(|p| (p, false))
        .collect();
    let role = st.role.map(|role| {
        let role = t(role.key());
        div().flex().items_center().gap(r(0.875)).child(kit::dot()).child(kit::stress(&format!("{}{role}", t("env.invite.done.you")), &role))
    });
    div()
        .child(added(o, 1.25))
        .child(
            div()
                .flex()
                .items_center()
                .gap(r(1.75))
                .pt(r(0.25))
                .child(Orbit { letter: &ek::tile_letter(&st.title), variant: ek::tile_variant(&st.share.id), seats: &seats, width: 11.0, lit: true, landing: true, ember: Lap::Fast, ..Default::default() }.draw())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(kit::project_title(st.title.clone()))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(r(0.375))
                                .pt(r(0.5))
                                .text_color(c("txt2"))
                                .child(ic(icons::FOLDER, 0.75, c("txt2")))
                                .child(kit::folder(streamer::folder_text(&o.root)).font_weight(FontWeight::MEDIUM).when(hand::own(), |d| d.text_color(c("sky")))),
                        )
                        .child(facts().pt(r(0.875)).children(counts(st)).children(role)),
                ),
        )
}

/// `added_band` with `gap` rem under it; Windows' rises.
pub(crate) fn added(o: &Outcome, gap: f32) -> AnyElement {
    let band = added_band(o).mb(r(gap));
    if cfg!(windows) { kit::risen("added-in", Move::Glide(0.32), 0.0, band).into_any_element() } else { band.into_any_element() }
}

/// "Shared env added to ~/Repos/api", what happened to each file, and "Open env".
fn added_band(o: &Outcome) -> Div {
    let list = |paths: &[String]| kit::names(&paths.iter().map(|p| streamer::alias_path(p)).collect::<Vec<_>>());
    let line = |key: &str, what: &'static str, words: String, n: usize| (n > 0).then(|| orbiterm_env::api::Msg::with(key, &[(what, words), ("count", n.to_string())]).render());
    let files: Vec<String> = [line("env.invite.done.updated", "files", list(&o.updated), o.updated.len()), line("env.invite.done.created", "files", list(&o.created), o.created.len())].into_iter().flatten().collect();
    let mut kept: Vec<String> = o.kept.iter().take(3).map(|n| streamer::alias_name(n)).collect();
    if o.kept.len() > 3 {
        kept.push(kit::count("env.invite.done.more", o.kept.len() - 3));
    }
    let parts: Vec<String> = [(!files.is_empty()).then(|| files.join(", ")), line("env.invite.done.kept", "names", kit::names(&kept), o.kept.len())].into_iter().flatten().collect();
    let root = o.root.clone();
    div()
        .flex()
        .items_center()
        .gap(r(1.0))
        .py(r(0.875))
        .px(r(1.0))
        .rounded(r(0.875))
        .border_1()
        .border_color(hand::either(ca("accent", 0.4), c("accent")))
        .when(!hand::own(), |d| d.bg(linear_gradient(90.0, linear_color_stop(ca("accent", 0.2), 0.0), linear_color_stop(ca("accent", 0.05), 1.0))))
        .shadow(vec![kit::shade(ca("accent", 0.12), 0.0, 2.0)])
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(r(2.25))
                .rounded_full()
                .map(|d| if hand::characters() {
                    d.child(ic(icons::CHECK_HEAVY, 1.5, c("accent")))
                } else {
                    d.bg(c("accent")).shadow(vec![kit::shade(ca("accent", 0.6), 0.0, 1.25)]).child(ic(icons::CHECK_HEAVY, 1.0, c("ink")))
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(one_line(tp("env.invite.done.title", &[("root", &streamer::folder_text(&o.root))])).when(cfg!(target_os = "macos"), |d| d.text_ellipsis_middle()).font_weight(FontWeight::SEMIBOLD).text_color(hand::either(c("hi"), c("accent"))))
                .when(!parts.is_empty(), |d| d.child(div().pt(r(0.125)).text_size(r(0.75)).text_color(c("txt2")).child(parts.join(" · ")))),
        )
        .child(btn("added-open", t("env.invite.done.open"), Kind::Second, Size::Sm).icon(icons::TERMINAL).click(move |_, window, cx| crate::open_env(&root, window, cx)))
}

// ---------- in a sheet ----------

/// The step on its own over the window: an offer's "Add here" (its folder is chosen).
struct LinkSheet {
    model: Arc<LinkModel>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    closed: bool,
    _seen: Subscription,
}

/// An offer's "Add here": the step for the share, with the offer's folder chosen.
pub(crate) fn from_offer(id: &str, root: &str, window: &mut Window, cx: &mut App) {
    let sync = crate::sync(cx);
    let Some(share) = sync.share(id) else { return };
    let env = crate::rev_source(cx);
    let view = cx.new(|cx| LinkSheet {
        model: LinkModel::for_share(&sync, share, Some(root.to_owned())),
        focus: cx.focus_handle(),
        scroll: ScrollHandle::new(),
        closed: false,
        _seen: cx.observe_in(&env, window, |this: &mut LinkSheet, _, window, cx| {
            if this.model.state().closed && !std::mem::replace(&mut this.closed, true) {
                window.defer(cx, layer::close_sheet);
            }
            cx.notify();
        }),
    });
    layer::sheet_bare(view, window, cx);
}

impl Focusable for LinkSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for LinkSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::sheet::backdrop().child(kit::drop_in(
            crate::sheet::window(50.0, 44.0, false)
                .id("env-link")
                .text_selectable(cfg!(windows))
                .track_focus(&self.focus)
                .role(Role::Dialog)
                .aria_label(t("env.invite.window.title"))
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    let k = &ev.keystroke;
                    match k.key.as_str() {
                        "escape" => back(&this.model),
                        // On a button, Return is that button's.
                        "enter" if this.focus.is_focused(window) => go(&this.model),
                        _ => return,
                    }
                    cx.stop_propagation();
                }))
                .child(div().flex().flex_none().items_center().justify_center().h(r(2.5)).border_b_1().border_color(hair()).text_size(r(0.8125)).font_weight(FontWeight::SEMIBOLD).text_color(hand::heading(c("txt2"))).child(t("env.invite.window.title")))
                .child(div().flex_1().min_h_0().child(pane(&self.model, &self.scroll, cx))),
        ))
    }
}
