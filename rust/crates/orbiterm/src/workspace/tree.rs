//! A tab's splits: the tree of its terminals and the dividers between them.

use super::Workspace;
use crate::ui::scope::cpx;
use crate::ui::{c, ca};
use gpui::prelude::*;
use gpui::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

impl Side {
    pub(super) fn axis(self) -> Axis {
        if matches!(self, Side::Left | Side::Right) { Axis::Horizontal } else { Axis::Vertical }
    }

    fn forward(self) -> bool {
        matches!(self, Side::Right | Side::Down)
    }

    /// How far `to` is from `from` that way, twice as far for each point off to the side. None: not at least `least` points that way.
    pub fn far(self, from: Point<Pixels>, to: Point<Pixels>, least: f32) -> Option<f32> {
        let way = to - from;
        let along = f32::from(way.along(self.axis())) * if self.forward() { 1.0 } else { -1.0 };
        (along > least).then(|| along + 2.0 * f32::from(way.along(self.axis().invert())).abs())
    }
}

/// A tab's terminals: one, or a row or a column of nodes with the share each takes.
#[derive(Clone)]
pub enum Node {
    Leaf(EntityId),
    Split { axis: Axis, children: Vec<(Node, f32)> },
}

impl Node {
    fn leaves(&self, out: &mut Vec<EntityId>) {
        match self {
            Node::Leaf(id) => out.push(*id),
            Node::Split { children, .. } => children.iter().for_each(|(n, _)| n.leaves(out)),
        }
    }

    pub(super) fn ids(&self) -> Vec<EntityId> {
        let mut out = Vec::new();
        self.leaves(&mut out);
        out
    }

    /// The places its children have in `area`, one gap apart.
    fn parts(&self, area: Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
        let Node::Split { axis, children } = self else { return vec![area] };
        let room = area.size.along(*axis) - px(GAP) * children.len().saturating_sub(1) as f32;
        let all: f32 = children.iter().map(|(_, share)| share).sum();
        let mut from = area.origin.along(*axis);
        let part = |(_, share): &(Node, f32)| {
            let long = room * (share / all.max(f32::EPSILON));
            let at = from;
            from += long + px(GAP);
            Bounds { origin: area.origin.apply_along(*axis, |_| at), size: area.size.apply_along(*axis, |_| long) }
        };
        children.iter().map(part).collect()
    }

    /// Where each of its terminals is in `area`.
    pub(super) fn places(&self, area: Bounds<Pixels>) -> Vec<(EntityId, Bounds<Pixels>)> {
        match self {
            Node::Leaf(id) => vec![(*id, area)],
            Node::Split { children, .. } => children.iter().zip(self.parts(area)).flat_map(|((n, _), part)| n.places(part)).collect(),
        }
    }

    /// Puts `new` at a side of `at`; in a split of the same direction it becomes one more child, with half of its neighbour's
    /// room. Given back when `at` isn't here.
    pub(super) fn join(&mut self, at: EntityId, side: Side, new: Node) -> Result<(), Node> {
        let axis = side.axis();
        match self {
            Node::Leaf(id) if *id == at => {
                let mut children = vec![(Node::Leaf(at), 0.5), (new, 0.5)];
                if !side.forward() {
                    children.reverse();
                }
                *self = Node::Split { axis, children };
                Ok(())
            }
            Node::Leaf(_) => Err(new),
            Node::Split { axis: own, children } => {
                if *own == axis && let Some(i) = children.iter().position(|(n, _)| matches!(n, Node::Leaf(id) if *id == at)) {
                    let half = children[i].1 / 2.0;
                    children[i].1 = half;
                    children.insert(if side.forward() { i + 1 } else { i }, (new, half));
                    return Ok(());
                }
                let mut new = new;
                for (n, _) in children {
                    match n.join(at, side, new) {
                        Ok(()) => return Ok(()),
                        Err(back) => new = back,
                    }
                }
                Err(new)
            }
        }
    }

    /// Those in the split `at` is in share its room evenly.
    pub(super) fn even(&mut self, at: EntityId) {
        let Node::Split { children, .. } = self else { return };
        if children.iter().any(|(n, _)| matches!(n, Node::Leaf(id) if *id == at)) {
            let share = 1.0 / children.len() as f32;
            children.iter_mut().for_each(|(_, s)| *s = share);
        } else {
            children.iter_mut().for_each(|(n, _)| n.even(at));
        }
    }

    /// The terminal beside `at` in its own split, and the side of it that `at` is on.
    pub(super) fn beside(&self, at: EntityId) -> Option<(EntityId, Side)> {
        let Node::Split { axis, children } = self else { return None };
        let Some(i) = children.iter().position(|(n, _)| matches!(n, Node::Leaf(id) if *id == at)) else {
            return children.iter().find_map(|(n, _)| n.beside(at));
        };
        let near = children[if i > 0 { i - 1 } else { 1 }].0.ids();
        let side = match (axis, i > 0) {
            (Axis::Horizontal, true) => Side::Right,
            (Axis::Horizontal, false) => Side::Left,
            (Axis::Vertical, true) => Side::Down,
            (Axis::Vertical, false) => Side::Up,
        };
        Some((*near.first()?, side))
    }

    /// Takes a terminal out. On the Mac its room goes to the one before it, or after it when it was the first; on Windows each of the
    /// others gets its share of it. True when nothing is left.
    pub(super) fn remove(&mut self, at: EntityId) -> bool {
        match self {
            Node::Leaf(id) => *id == at,
            Node::Split { children, .. } => {
                if let Some(i) = children.iter_mut().position(|(n, _)| n.remove(at)) {
                    let (_, room) = children.remove(i);
                    let near = children.get_mut(i.saturating_sub(1));
                    if cfg!(target_os = "macos") {
                        near.into_iter().for_each(|(_, share)| *share += room);
                    } else {
                        children.iter_mut().for_each(|(_, share)| *share /= (1.0 - room).max(f32::EPSILON));
                    }
                }
                match children.len() {
                    0 => true,
                    1 => {
                        *self = children.remove(0).0;
                        false
                    }
                    _ => false,
                }
            }
        }
    }

    /// Moves the divider nearest to `at` that runs across `side` 40 points that way.
    fn push(&mut self, at: EntityId, side: Side, area: Bounds<Pixels>) -> bool {
        let parts = self.parts(area);
        let Node::Split { axis, children } = self else { return false };
        let Some(i) = children.iter().position(|(n, _)| n.ids().contains(&at)) else { return false };
        if children[i].0.push(at, side, parts[i]) {
            return true;
        }
        if *axis != side.axis() {
            return false;
        }
        let first = i.min(children.len().saturating_sub(2));
        let to = parts[first].bottom_right().along(*axis) + px(if side.forward() { 40.0 } else { -40.0 });
        set_divider(*axis, children, first, &parts, to);
        true
    }
}

/// Between two terminals.
pub(super) const GAP: f32 = 5.0;

/// The divider behind child `i` goes to `to`: the two beside it share their room anew, neither under 60 points on the Mac and a tenth of
/// it on Windows.
fn set_divider(axis: Axis, children: &mut [(Node, f32)], i: usize, parts: &[Bounds<Pixels>], to: Pixels) {
    let [a, b] = parts[i..=i + 1] else { return };
    let (both, share) = (f32::from(a.size.along(axis) + b.size.along(axis)), children[i].1 + children[i + 1].1);
    if both <= 0.0 {
        return;
    }
    let first = f32::from(to - a.origin.along(axis));
    let first = if cfg!(target_os = "macos") { first.max(60.0).min(both - 60.0) / both } else { (first / both).clamp(0.1, 0.9) };
    children[i].1 = share * first;
    children[i + 1].1 = share * (1.0 - first);
}

/// The divider being dragged, by the first terminals of the two parts beside it.
#[derive(Clone, Copy)]
pub(super) struct DividerDrag {
    before: EntityId,
    after: EntityId,
    axis: Axis,
}

impl Render for DividerDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Workspace {
    /// The room the terminals of the tab in front share, from the last frame.
    pub(super) fn area(&self) -> Option<Bounds<Pixels>> {
        self.drawn.iter().map(|(_, b)| *b).reduce(|a, b| a.union(&b))
    }

    /// All of it but its head.
    pub fn under_head(&self) -> Bounds<Pixels> {
        let whole = self.whole.bounds();
        Bounds::from_corners(whole.origin + point(px(0.0), px(crate::head::HEIGHT)), whole.bottom_right())
    }

    /// A key moves the nearest divider. With one terminal alone over the others the Mac shows them all first; Windows does nothing.
    pub(super) fn push_divider(&mut self, side: Side, cx: &mut Context<Self>) {
        let Some(area) = self.area() else { return };
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        if cfg!(windows) && tab.maximized {
            return;
        }
        tab.maximized = false;
        tab.root.push(tab.active, side, area);
        cx.notify();
    }

    pub(super) fn divider(&self, before: &Node, after: &Node, axis: Axis) -> impl IntoElement + use<> {
        let (before, after) = (before.ids()[0], after.ids()[0]);
        let across = axis == Axis::Horizontal;
        // Windows' lights up under the pointer and while it is dragged.
        let (color, thick) = match (cfg!(windows), self.dividing == Some((before, after))) {
            (true, false) => (ca("accent", 0.2), 1.0),
            (true, true) => (c("accent"), 2.0),
            (false, _) => (ca("accent", 0.45), 1.5),
        };
        let line = div().bg(color).when(across, |d| d.w(cpx(thick)).h_full()).when(!across, |d| d.h(cpx(thick)).w_full());
        let line = line.when(cfg!(windows), |d| {
            d.group_hover("divider", move |s| {
                let s = s.bg(c("accent"));
                if across { s.w(cpx(2.0)) } else { s.h(cpx(2.0)) }
            })
        });
        div()
            .id(SharedString::from(format!("divider-{before}-{after}")))
            .group("divider")
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .when(axis == Axis::Horizontal, |d| d.w(cpx(GAP)).h_full().cursor_col_resize())
            .when(axis == Axis::Vertical, |d| d.h(cpx(GAP)).w_full().cursor_row_resize())
            .on_drag(DividerDrag { before, after, axis }, |d, _, _, cx| cx.new(|_| *d))
            .child(line)
    }

    /// The split of the front tab where `after` starts right behind the part `before` starts, and where its parts are.
    fn split_at(&mut self, before: EntityId, after: EntityId) -> Option<(&mut Vec<(Node, f32)>, usize, Vec<Bounds<Pixels>>)> {
        fn find(node: &mut Node, before: EntityId, after: EntityId, area: Bounds<Pixels>) -> Option<(&mut Vec<(Node, f32)>, usize, Vec<Bounds<Pixels>>)> {
            let parts = node.parts(area);
            let Node::Split { children, .. } = node else { return None };
            match children.windows(2).position(|w| w[0].0.ids()[0] == before && w[1].0.ids()[0] == after) {
                Some(i) => Some((children, i, parts)),
                None => children.iter_mut().zip(parts).find_map(|((n, _), part)| find(n, before, after, part)),
            }
        }
        let area = self.area()?;
        find(&mut self.tabs.get_mut(self.active)?.root, before, after, area)
    }

    /// The divider is dragged: its middle goes with the pointer.
    pub(super) fn drag_divider(&mut self, ev: &DragMoveEvent<DividerDrag>, cx: &mut Context<Self>) {
        let DividerDrag { before, after, axis } = *ev.drag(cx);
        self.dividing = Some((before, after));
        if let Some((children, i, parts)) = self.split_at(before, after) {
            set_divider(axis, children, i, &parts, ev.event.position.along(axis) - px(GAP / 2.0));
        }
        cx.notify();
    }
}
