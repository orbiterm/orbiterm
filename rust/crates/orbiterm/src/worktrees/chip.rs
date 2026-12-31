//! A worktree in the head of its terminals (WorktreeChip.swift, `#wt` and `#ship` of the Windows pages): the chip with its branch and
//! what there is in it, and the button with its next step and a menu of all of them.

use super::{linked, open_menu, step};
use crate::head::Facts;
use crate::marks::{self, Mark, cut};
use crate::ui::scope::cpx;
use crate::ui::{self, c, ca, hand, menu, one_line, shape, sysmono};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_git::ship::{ChecksKind, Phase, WorktreeStatus, phase};
use orbiterm_git::ship_state::create_keys;
use orbiterm_git::{model_source, ship_state};
use orbiterm_model::streamer;
use orbiterm_ui_git as git;

fn checks(kind: ChecksKind, cx: &App) -> Option<AnyElement> {
    let small = cut(8.5, FontWeight::BOLD, 9.0, 2.2);
    match kind {
        ChecksKind::Pass => Some(marks::TICK.draw(small, c("accent-soft")).into_any_element()),
        ChecksKind::Fail => Some(marks::CROSS.draw(small, c("red")).into_any_element()),
        ChecksKind::Run => Some(marks::ring(9.0, ca("amber", 0.3), c("amber"), cx).into_any_element()),
        ChecksKind::None => None,
    }
}

fn quiet(key: &str) -> Div {
    div().text_color(c(hand::either("dim", "txt3"))).child(t(key))
}

/// What follows the branch's name in the chip.
fn tail(s: &WorktreeStatus, compact: bool, cx: &App) -> Option<Div> {
    let row = || div().flex().flex_none().items_center();
    let word = |text: String| div().text_color(c("txt2")).font_weight(FontWeight::SEMIBOLD).child(text);
    let number = s.pr.as_ref().map_or(0, |p| p.number).to_string();
    match (phase(s), &s.pr) {
        (Phase::Gone, _) => Some(quiet("wtship.chip.folderGone")),
        (Phase::Work, Some(pr)) if pr.state == "CLOSED" => Some(row().child(word(tp("wtship.chip.closed", &[("number", &number)])))),
        (Phase::Work, _) if !compact => {
            let numbers = row().gap(cpx(if cfg!(windows) { 4.0 } else { 5.0 }));
            let more = div().when(hand::own(), |d| d.text_color(c("green"))).child(format!("+{}", s.add));
            Some(numbers.child(more).child(div().text_color(c(hand::either("red-soft", "red"))).child(format!("\u{2212}{}", s.del))))
        }
        (Phase::Pr, Some(pr)) if pr.draft => Some(row().child(word(tp("wtship.chip.draft", &[("number", &number)])))),
        (Phase::Pr, Some(pr)) => Some(row().gap(cpx(4.0)).child(word(format!("#{number}"))).children(checks(pr.checks.kind, cx))),
        (Phase::Merged, _) => Some(row().gap(cpx(4.0)).child(word(t("wtship.chip.merged"))).children(checks(ChecksKind::Pass, cx))),
        _ => None,
    }
}

/// The chip of a terminal in a linked worktree. A click shows the changes. `compact`: without their numbers.
pub fn chip(f: &Facts, compact: bool, cx: &mut App) -> Option<AnyElement> {
    let tree = linked(&f.opened)?;
    let (ship, hidden, width) = (model_source::ship(), streamer::on(), f.width * ui::TEXT);
    let (status, deleted) = (ship.status(&tree.top), ship.is_deleted(&tree.top));
    let branch = status.as_ref().map_or(&tree.branch, |s| &s.branch).clone();
    let words = if deleted { Some(ship_state::deleted_chip(&branch, hidden)) } else { ship.chip(&tree.top, hidden) };
    let gone = deleted || status.as_ref().is_some_and(|s| phase(s) == Phase::Gone);
    let can = !gone && status.as_ref().is_some_and(|s| phase(s) != Phase::Nothing);
    let (soft, dim) = (c(hand::either("accent-soft", "sky")), c(hand::either("dim", "txt3")));
    let ink = if gone { dim } else { soft };
    let tail = if deleted { Some(quiet("wtship.chip.deleted")) } else { status.as_ref().and_then(|s| tail(s, compact, cx)) };
    let branch = if hidden { streamer::fake("branch", &branch) } else { branch };
    let label = words.as_ref().map_or_else(|| tp("wtship.chip.name", &[("branch", &branch)]), |w| w.label.clone());
    // The line takes room of its own on Windows.
    let (sides, after) = if cfg!(windows) { (7.0, 4.0) } else { (6.0, 5.0) };
    let edge = marks::edge(3.0, if gone { dim.opacity(0.5) } else { soft.opacity(0.55) });
    Some(
        div()
            .id(ElementId::from(SharedString::from(format!("wt-{}", f.session))))
            .group("worktree")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(cpx(5.0))
            .h(cpx(20.0))
            .px(cpx(sides))
            .rounded(cpx(3.0))
            .when(!gone && !hand::own(), |d| d.bg(ca("accent", 0.06)))
            .whitespace_nowrap()
            .font_family(sysmono())
            .text_size(cpx(10.5))
            .text_color(ink)
            .aria_label(SharedString::from(label))
            .when_some(words.map(|w| w.tip).filter(|t| !t.is_empty()), |d, tip| d.tooltip(ui::tip(tip)))
            .when(can, |d| {
                d.cursor_pointer().hover(|s| s.bg(hand::touch(0.14))).on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    git::ship_action("changes", &tree.top, window, cx);
                })
            })
            .child(marks::BRANCH.draw(cut(9.0, FontWeight::NORMAL, 10.0, 1.4), ink))
            .when(width >= 960.0, |d| d.child(div().flex_none().text_color(c("txt3")).child(format!("{} \u{b7}", t("wtship.chip.worktree")))))
            .child(one_line(branch).font_weight(hand::either(FontWeight::SEMIBOLD, FontWeight::BOLD)))
            .when_some(tail, |d, t| {
                let line = div().flex_none().w(cpx(1.0)).h(cpx(10.0)).bg(soft.opacity(if gone { 0.24 } else { 0.4 }));
                d.child(div().flex().flex_none().items_center().gap(cpx(after)).child(line).child(t))
            })
            .child(if can { edge.group_hover("worktree", move |s| s.border_color(soft).text_color(soft)) } else { edge })
            .into_any_element(),
    )
}

fn face_mark(kind: &str) -> Mark {
    match kind {
        "delete" => marks::TRASH,
        "openpr" => marks::OUT,
        "create" => marks::PULL,
        _ => marks::MERGE,
    }
}

/// The button beside it: the worktree's next step, and a second part with every one.
pub fn button(f: &Facts, cx: &mut App) -> Option<AnyElement> {
    let tree = linked(&f.opened)?;
    let ship = model_source::ship();
    if ship.is_deleted(&tree.top) {
        return None;
    }
    let face = ship.face(&tree.top, streamer::on(), create_keys())?;
    let busy = ship.busy(&tree.top);
    let own = hand::own();
    let (can, soft) = (busy.is_none() && face.enabled, c(if own { "accent" } else { "accent-soft" }));
    let over = if own { hand::on() } else { c("hi") };
    // A step that can't be done now.
    let off = !can && busy.is_none();
    let (top, session, asks) = (tree.top.clone(), f.session.clone(), f.session.clone());
    // The picture turns light with its text under the pointer.
    let lit = |mark: Mark, size: f32, weight: FontWeight, line: f32, group: &'static str| mark.draw(cut(size, weight, size, line), soft).group_hover(group, |s| s.text_color(over));
    let sign = match &busy {
        Some(_) => marks::ring(10.0, soft.opacity(0.3), soft, cx).into_any_element(),
        None if can => lit(face_mark(face.kind), 12.0, FontWeight::NORMAL, 1.4, "ship").into_any_element(),
        None => face_mark(face.kind).draw(cut(12.0, FontWeight::NORMAL, 12.0, 1.4), if own { c("txt3") } else { soft }).into_any_element(),
    };
    let main = div()
        .id("ship")
        .group("ship")
        .flex()
        .items_center()
        .gap(cpx(5.0))
        .h_full()
        // Its line takes room of its own on Windows.
        .pl(cpx(if cfg!(windows) { 9.0 } else { 8.0 }))
        .pr(cpx(9.0))
        .rounded_l(cpx(6.0))
        .when(off, |d| if own { d.text_color(c("txt3")) } else { d.opacity(0.42) })
        .when(busy.is_none() && !face.tip.is_empty(), |d| d.tooltip(ui::tip(face.tip.clone())))
        .aria_label(SharedString::from(busy.clone().unwrap_or_else(|| format!("{}. {}", face.label, face.tip))))
        .when(can, |d| {
            let top = tree.top.clone();
            d.cursor_pointer().hover(|s| s.bg(hand::touch(0.14)).text_color(over)).on_click(move |_, window, cx| {
                cx.stop_propagation();
                step(face.kind, &top, &asks, window, cx);
            })
        })
        .child(sign)
        .child(busy.unwrap_or(face.label));
    let place = menu::ButtonPlace::default();
    let under = place.clone();
    let seen = tree.top.clone();
    let more_label = if streamer::on() { t("wtship.chip.more.label") } else { tp("wtship.chip.more.labelBranch", &[("branch", &tree.branch)]) };
    let more = div()
        .id("ship-more")
        .group("ship-more")
        .relative()
        .child(place.mark())
        .flex()
        .items_center()
        .justify_center()
        .h_full()
        .w(cpx(if cfg!(windows) { 19.0 } else { 18.0 }))
        .when(cfg!(windows), |d| d.pr(cpx(1.0)))
        .rounded_r(cpx(6.0))
        .cursor_pointer()
        .hover(|s| s.bg(hand::touch(0.14)))
        .aria_label(SharedString::from(more_label))
        .tooltip(ui::tip(t("wtship.chip.more.tip")))
        // The menu shows what was last read: a commit made in the terminal is looked at before the press.
        .on_hover(move |over, _, _| {
            if *over {
                model_source::ship().refresh(&seen, false, false);
            }
        })
        .on_click(move |ev, window, cx| {
            cx.stop_propagation();
            // Windows' hangs from the button, the Mac's from the pointer.
            let at = if cfg!(windows) { under.below(px(2.0)) } else { ev.position() + point(px(0.0), px(6.0)) };
            open_menu(&session, &top, at, window, cx);
        })
        .child(lit(marks::DOWN, 9.0, FontWeight::SEMIBOLD, 2.0, "ship-more"));
    let whole = div().relative().flex().flex_none().items_center().h(cpx(24.0)).whitespace_nowrap().font_family(shape::system()).text_size(cpx(hand::either(11.5, 11.0))).font_weight(hand::either(FontWeight::SEMIBOLD, FontWeight::BOLD)).text_color(soft);
    // Only the Mac's has a line between the two parts.
    let line = (own || !cfg!(windows)).then(|| div().flex_none().w(cpx(1.0)).h(cpx(22.0)).bg(hand::rim(0.5)));
    Some(whole.child(main).children(line).child(more).child(marks::key_edge(6.0, c(if own && off { "dim2" } else { "accent" }))).into_any_element())
}
