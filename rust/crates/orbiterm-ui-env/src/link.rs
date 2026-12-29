//! "Where should the files go?" (Swift EnvInviteView's LinkView): the folder of this computer a share is tied to, what adding
//! does to each file (names and counts only), and the one button that adds. The hub shows it at its right; an offer's
//! "Choose…" shows it in a sheet.

use crate::kit::{self, Kind, MARK, Orbit, Size, Step, btn, ic, r, sans};
use crate::{hub, icons};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_env::hub::PillKind;
use orbiterm_env::kit::{self as ek, os_key};
use orbiterm_env::link::{LinkModel, LinkState, Outcome, Phase, Preview};
use orbiterm_env::streamer;
use orbiterm_ui::{c, ca, hair, layer, line, mono, one_line, shape};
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
    let wide = |d: Div| div().px(r(2.5)).child(d.max_w(r(42.0)).mx_auto());
    let (content, foot) = match (&st.phase, &st.outcome) {
        (Phase::Done, Some(o)) => (done(&st, o, cx), div().flex().justify_end().child(btn("link-close", t("env.invite.done.close"), Kind::Second, Size::Md).click(on(m, |m| m.close())))),
        _ => (ask(m, &st, cx), foot(m, &st)),
    };
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(div().id("link-scroll").track_scroll(scroll).flex_initial().min_h_0().overflow_y_scroll().child(wide(content.pt(r(2.25)))))
        .child(wide(foot.py(r(1.5))).flex_none())
        .into_any_element()
}

fn ask(m: &Arc<LinkModel>, st: &LinkState, cx: &mut App) -> Div {
    let found = (st.candidates.len() > 1).then(|| kit::count("env.invite.folder.found", st.candidates.len()));
    div()
        .child(head(st, cx))
        .child(section(t("env.invite.folder"), found))
        .child(folder(m, st, cx))
        .when(st.linked_elsewhere, |d| d.child(warn(icons::WARN, t("env.invite.folder.linked")).pt(r(0.5))))
        .when(st.root.is_some() && !st.previews.is_empty(), |d| {
            d.child(section(t("env.invite.preview"), Some(t("env.invite.preview.note"))))
                .when(st.asking, |d| d.child(warn(icons::ARROW, t("env.invite.ask")).pb(r(0.625))))
                .child(kit::card(st.previews.iter().enumerate().map(|(i, p)| preview(m, st, i, p)).collect()))
        })
}

fn warn(svg: &'static str, text: String) -> Div {
    div().flex().gap(r(0.5)).px(r(0.25)).text_size(r(0.75)).text_color(c("amber")).child(div().pt(r(0.1)).child(ic(svg, 0.8, c("amber")))).child(div().flex_1().min_w_0().child(text))
}

fn section(title: String, trailing: Option<String>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(r(0.75))
        .px(r(0.25))
        .pt(r(1.75))
        .pb(r(0.625))
        .child(kit::section(title, None, false, false).flex_1())
        .children(trailing.map(|s| one_line(s).text_size(r(0.75)).text_color(c("txt3"))))
}

fn head(st: &LinkState, cx: &mut App) -> Div {
    let from = tp("env.invite.from", &[("name", MARK[0]), ("title", &st.title)]);
    div()
        .flex()
        .items_center()
        .gap(r(1.75))
        .pt(r(0.25))
        .child(kit::handoff(&st.from, &ek::tile_letter(&st.title), ek::tile_variant(&st.share.id), 3.0, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().flex().text_size(r(1.375)).font_weight(FontWeight::BOLD).text_color(c("hi")).child(crate::track::tight(t("env.invite.title"), -0.02)))
                .child(facts().pt(r(0.375)).child(kit::rich(&from, vec![kit::strong(&st.from.name, c("hi"))])).child(kit::dot()).children(counts(st))),
        )
}

fn facts() -> Div {
    div().flex().flex_wrap().items_center().gap(r(0.875)).whitespace_nowrap().text_size(r(0.75)).text_color(c("txt2"))
}

/// "**2** files · **12** variables".
fn counts(st: &LinkState) -> [AnyElement; 3] {
    let (files, vars) = (st.share.files.len(), st.share.vars.max(0) as usize);
    [
        kit::stress(&kit::count("env.share.files", files), &files.to_string()).into_any_element(),
        kit::dot().into_any_element(),
        kit::stress(&kit::count("env.variables", vars), &vars.to_string()).into_any_element(),
    ]
}

// ---------- the folder ----------

fn folder(m: &Arc<LinkModel>, st: &LinkState, cx: &mut App) -> AnyElement {
    if !st.searched {
        let row = div()
            .flex()
            .items_center()
            .gap(r(0.625))
            .py(r(1.0))
            .px(r(1.125))
            .text_color(c("txt2"))
            .child(kit::spinner("link-looking", 0.875, c("txt3"), cx))
            .child(t(&os_key("env.invite.folder.searching")));
        return kit::card(vec![row.into_any_element()]).into_any_element();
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
                    .border_1()
                    .border_dashed()
                    .border_color(c("faint"))
                    .bg(ca("deep", 0.5))
                    .child(ic(icons::FOLDER, 1.0, c("txt3"))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c("hi")).child(t("env.invite.folder.none.title")))
                    .child(div().pt(r(0.1875)).text_size(r(0.75)).text_color(c("txt3")).child(t("env.invite.folder.none.text"))),
            )
            .child(btn("link-choose", t("env.invite.folder.choose"), Kind::Second, Size::Sm).icon(icons::FOLDER).click(choose_folder(m)));
        return kit::card(vec![row.into_any_element()]).into_any_element();
    }
    let many = st.candidates.len() > 1;
    let mut rows: Vec<AnyElement> = Vec::new();
    for (i, known) in st.candidates.iter().enumerate() {
        let why = t(if !known.same {
            "env.invite.folder.maybe.why"
        } else if known.worktree {
            "env.invite.folder.same.worktree"
        } else if many {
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
    kit::card(rows).id("link-folders").role(Role::RadioGroup).aria_label(t("env.invite.folder")).into_any_element()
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
        .when(picked, |d| d.bg(linear_gradient(90.0, linear_color_stop(ca("accent", 0.16), 0.0), linear_color_stop(ca("accent", 0.04), 1.0))))
        .when(free, |d| {
            d.cursor(shape::pointer())
                .tab_index(0)
                .focus_visible(|s| s.bg(ca("accent", 0.2)))
                .when(!picked, |d| d.hover(|s| s.bg(ca("txt", 0.045))))
                .on_click(on(m, move |m| m.choose(&to)))
        })
        .child(kit::radio(picked))
        .child(ic(icons::FOLDER, 0.9375, c("accent-soft")))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(one_line(shown).font_family(mono()).font_weight(FontWeight::SEMIBOLD).text_color(c("hi")))
                .child(one_line(why).pt(r(0.1875)).text_size(r(0.75)).text_color(c("txt3"))),
        )
        .children(same.map(|same| {
            if same { kit::tag(t("env.invite.folder.same"), Some(icons::CHECK), PillKind::Ok) } else { kit::tag(t("env.invite.folder.maybe"), None, PillKind::Off) }
        }))
        .into_any_element()
}

// ---------- the preview ----------

fn preview(m: &Arc<LinkModel>, st: &LinkState, i: usize, p: &Preview) -> AnyElement {
    let file = p.path.rsplit('/').next().unwrap_or_default();
    let free = st.phase == Phase::Choosing;
    let tags: Vec<Div> = if p.no_folder.is_some() {
        vec![kit::tag(t("env.invite.preview.skipped"), Some(icons::WARN), PillKind::Warn)]
    } else if p.creates {
        vec![kit::tag(t("env.invite.preview.create"), Some(icons::PLUS), PillKind::Ok)]
    } else if p.blind {
        vec![kit::tag(t(&os_key("env.invite.preview.here")), Some(icons::CHECK), PillKind::Off)]
    } else {
        let n = |key: &str, n: usize, kind| kit::tag(kit::count(key, n), None, kind);
        let mut v = vec![n("env.invite.preview.same", p.same, PillKind::Off)];
        if !p.different.is_empty() {
            v.push(n("env.invite.preview.different", p.different.len(), PillKind::Warn));
        }
        if !p.mine.is_empty() {
            v.push(n("env.invite.preview.mine", p.mine.len(), PillKind::Off));
        }
        v
    };
    let what = |svg: &'static str, color: Hsla, text: String| {
        div().flex().gap(r(0.4375)).pt(r(0.375)).pl(r(1.5)).text_size(r(0.75)).text_color(color).child(div().pt(r(0.1)).child(ic(svg, 0.75, color))).child(div().flex_1().min_w_0().child(text))
    };
    let says = if let Some(dir) = &p.no_folder {
        Some(what(icons::WARN, c("amber"), tp("env.invite.preview.noFolder", &[("dir", &streamer::alias_dir(dir)), ("file", file)])))
    } else if p.creates {
        let text = if st.accepted { tp("env.invite.preview.created", &[("file", file), ("vars", &kit::count("env.variables", p.total))]) } else { tp("env.invite.preview.createdBlind", &[("file", file)]) };
        Some(what(icons::INFO, c("txt2"), text))
    } else if p.blind {
        Some(what(icons::INFO, c("txt2"), t("env.invite.preview.compare")))
    } else {
        None
    };
    let differ = p.different.iter().enumerate().map(|(j, name)| {
        let (path, n, model) = (p.path.clone(), name.clone(), m.clone());
        let both = vec![(false, t("env.invite.preview.theirs"), None), (true, t("env.invite.preview.keepMine"), None)];
        let shown = streamer::alias_name(name);
        div()
            .flex()
            .items_center()
            .gap(r(0.75))
            .pt(r(0.625))
            .pl(r(1.5))
            .child(div().flex_1().min_w_0().flex().child(kit::var(&shown)))
            .child(div().id(ElementId::Name(format!("link-differ-{i}-{j}").into())).child(kit::segments("mine", shown, &st.keeps(&p.path, name), both, true, !free, move |mine, _, _| model.set_keep(&path, &n, *mine))))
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
            .border_color(ca("red", 0.3))
            .bg(ca("red", 0.08))
            .text_size(r(0.75))
            .child(ic(icons::SHIELD, 0.875, c("red-soft")))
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
                    .when(free, |d| d.cursor(shape::pointer()).tab_index(0).focus_visible(|s| s.bg(ca("accent", 0.2))).on_click(on(m, move |m| m.set_add(&path, &n, !ticked))))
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
                .child(ic(if p.creates { icons::DOC_IN } else { icons::DOC }, 1.0, c("txt")))
                .child(div().flex_1().min_w_0().child(kit::path(&streamer::alias_path(&p.path), 0.8125)))
                .child(div().flex().flex_none().gap(r(0.375)).children(tags)),
        )
        .children(says)
        .children(differ)
        .children(danger)
        .when(!p.mine.is_empty(), |d| d.child(only_mine(&p.mine)))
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
    let sure = (st.can_leave && st.leaving).then(|| {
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
            busy: st.leave_busy.then(|| t(if st.joined { "env.invite.leave.busy" } else { "env.invite.card.declining" })),
            error: st.leave_error.as_ref().map(|e| e.render()),
        }
        .draw(on(m, |m| m.ask_leave(false)), on(m, |m| m.leave()))
        .rounded(r(0.75))
        .overflow_hidden()
    });
    let left = if st.can_leave {
        Some(btn("link-leave", t("env.invite.leave"), Kind::GhostDanger, Size::Md).off(!free || st.leaving).click(on(m, |m| m.ask_leave(true))))
    } else if st.root.is_some() {
        Some(btn("link-not-here", t("env.invite.notHere"), Kind::Ghost, Size::Md).help(t("env.invite.notHere.help")).off(!free).click(on(m, |m| m.not_here())))
    } else {
        None
    };
    let later = t(if st.accepted || st.joined { "env.invite.later.help" } else { "env.invite.later.help.waiting" });
    div()
        .flex()
        .flex_col()
        .gap(r(0.625))
        .children(sure)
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
                        .step(if !free { Step::Busy } else if st.error.is_some() { Step::Failed } else { Step::Idle }, if free { t("env.invite.add") } else { t("env.invite.adding") })
                        .click(on(m, |m| m.add())),
                ),
        )
}

// ---------- added ----------

/// The step's own end, when no hub takes over: what was added, and the project with its people.
fn done(st: &LinkState, o: &Outcome, cx: &mut App) -> Div {
    let seats: Vec<_> = std::iter::once(st.share.owner.clone())
        .chain(st.share.members.iter().filter(|p| p.invited != Some(true) && p.id != st.share.owner.id).map(|p| p.person()))
        .map(|p| (p, false))
        .collect();
    let role = st.role.map(|role| {
        let role = t(role.key());
        div().flex().items_center().gap(r(0.875)).child(kit::dot()).child(kit::stress(&format!("{}{role}", t("env.invite.done.you")), &role))
    });
    div()
        .child(added_band(o).mb(r(1.25)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(r(1.75))
                .pt(r(0.25))
                .child(Orbit { letter: &ek::tile_letter(&st.title), variant: ek::tile_variant(&st.share.id), seats: &seats, width: 11.0, lit: true, ember: true, ..Default::default() }.draw(cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(crate::track::tight(st.title.clone(), -0.025).text_size(r(1.75)).line_height(relative(1.2)).font_weight(FontWeight::EXTRA_BOLD).text_color(c("hi")))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(r(0.375))
                                .pt(r(0.5))
                                .text_color(c("txt2"))
                                .child(ic(icons::FOLDER, 0.75, c("txt2")))
                                .child(one_line(streamer::folder_text(&o.root)).font_family(mono()).font_weight(FontWeight::MEDIUM)),
                        )
                        .child(facts().pt(r(0.875)).children(counts(st)).children(role)),
                ),
        )
}

/// "Shared env added to ~/Repos/api", what happened to each file, and "Open env".
pub(crate) fn added_band(o: &Outcome) -> Div {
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
        .border_color(ca("accent", 0.4))
        .bg(linear_gradient(90.0, linear_color_stop(ca("accent", 0.2), 0.0), linear_color_stop(ca("accent", 0.05), 1.0)))
        .child(div().flex().flex_none().items_center().justify_center().size(r(2.25)).rounded_full().bg(c("accent")).child(ic(icons::CHECK, 1.0, c("ink"))))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(one_line(tp("env.invite.done.title", &[("root", &streamer::folder_text(&o.root))])).font_weight(FontWeight::SEMIBOLD).text_color(c("hi")))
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
        crate::sheet::backdrop().child(
            crate::sheet::window(50.0, 44.0)
                .id("env-link")
                .track_focus(&self.focus)
                .role(Role::Dialog)
                .aria_label(t("env.invite.window.title"))
                .font_family(sans())
                .text_size(r(0.8125))
                .text_color(c("txt"))
                .border_color(line())
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    let k = &ev.keystroke;
                    match k.key.as_str() {
                        "escape" => back(&this.model),
                        // On a button, Return is that button's.
                        "enter" if this.focus.is_focused(window) => go(&this.model),
                        "tab" if k.modifiers.shift => window.focus_prev(cx),
                        "tab" => window.focus_next(cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }))
                .child(div().flex().flex_none().items_center().justify_center().h(r(2.5)).border_b_1().border_color(hair()).text_size(r(0.8125)).font_weight(FontWeight::SEMIBOLD).text_color(c("txt2")).child(t("env.invite.window.title")))
                .child(div().flex_1().min_h_0().child(pane(&self.model, &self.scroll, cx))),
        )
    }
}
