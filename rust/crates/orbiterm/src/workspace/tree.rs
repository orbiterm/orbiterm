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
}

/// A tab's terminals: one, or a row or a column of nodes with the share each takes.
#[derive(Clone)]
pub enum Node {
    Leaf(EntityId),
    Split { axis: Axis, children: Vec<(Node, f32)> },
}

impl Node {
    pub(super) fn leaves(&self, out: &mut Vec<EntityId>) {
        match self {
            Node::Leaf(id) => out.push(*id),
            Node::Split { children, .. } => children.iter().for_each(|(n, _)| n.leaves(out)),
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

    /// The terminal beside `at` in its own split, and the side of it that `at` is on.
    pub(super) fn beside(&self, at: EntityId) -> Option<(EntityId, Side)> {
        let Node::Split { axis, children } = self else { return None };
        let Some(i) = children.iter().position(|(n, _)| matches!(n, Node::Leaf(id) if *id == at)) else {
            return children.iter().find_map(|(n, _)| n.beside(at));
        };
        let mut near = Vec::new();
        children[if i > 0 { i - 1 } else { 1 }].0.leaves(&mut near);
        let side = match (axis, i > 0) {
            (Axis::Horizontal, true) => Side::Right,
            (Axis::Horizontal, false) => Side::Left,
            (Axis::Vertical, true) => Side::Down,
            (Axis::Vertical, false) => Side::Up,
        };
        Some((*near.first()?, side))
    }

    /// Takes a terminal out; its room goes to the ones beside it. True when nothing is left.
    pub(super) fn remove(&mut self, at: EntityId) -> bool {
        match self {
            Node::Leaf(id) => *id == at,
            Node::Split { children, .. } => {
                children.retain_mut(|(n, _)| !n.remove(at));
                let total: f32 = children.iter().map(|(_, r)| r).sum();
                if total > 0.0 {
                    children.iter_mut().for_each(|(_, r)| *r /= total);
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

    /// Moves the divider nearest to `at` towards `side` by `step` of the split's room.
    fn push(&mut self, at: EntityId, side: Side, step: f32) -> bool {
        let Node::Split { axis, children } = self else { return false };
        let Some(i) = children.iter().position(|(n, _)| {
            let mut ids = Vec::new();
            n.leaves(&mut ids);
            ids.contains(&at)
        }) else {
            return false;
        };
        if children[i].0.push(at, side, step) {
            return true;
        }
        if *axis != side.axis() {
            return false;
        }
        let first = if i + 1 < children.len() { i } else { i.saturating_sub(1) };
        move_divider(children, first, if side.forward() { step } else { -step });
        true
    }
}

const SMALLEST: f32 = 0.08;
/// Between two terminals.
const GAP: f32 = 5.0;

fn move_divider(children: &mut [(Node, f32)], first: usize, by: f32) {
    let both = children[first].1 + children[first + 1].1;
    let to = (children[first].1 + by).clamp(SMALLEST.min(both / 2.0), (both - SMALLEST).max(both / 2.0));
    children[first].1 = to;
    children[first + 1].1 = both - to;
}

/// The divider being dragged: its split, by the terminal before it, and where the drag was last.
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
    pub(super) fn push_divider(&mut self, side: Side, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active)
            && tab.root.push(tab.active, side, 0.03)
        {
            cx.notify();
        }
    }

    pub(super) fn divider(&self, before: &Node, after: &Node, axis: Axis, cx: &mut Context<Self>) -> impl IntoElement {
        let edge = |n: &Node| {
            let mut ids = Vec::new();
            n.leaves(&mut ids);
            ids[0]
        };
        let (before, after) = (edge(before), edge(after));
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
            .on_drag(DividerDrag { before, after, axis }, |d, _, _, cx| cx.new(|_| DividerDrag { before: d.before, after: d.after, axis: d.axis }))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                // Double click: the two share their room evenly.
                if ev.click_count() == 2 {
                    this.with_divider(before, after, |children, i| {
                        let half = (children[i].1 + children[i + 1].1) / 2.0;
                        (children[i].1, children[i + 1].1) = (half, half);
                    });
                    cx.notify();
                }
            }))
            .child(line)
    }

    /// The split of the front tab where `after` starts right behind the part `before` starts.
    fn with_divider(&mut self, before: EntityId, after: EntityId, f: impl FnOnce(&mut Vec<(Node, f32)>, usize)) {
        fn find(node: &mut Node, before: EntityId, after: EntityId) -> Option<(&mut Vec<(Node, f32)>, usize)> {
            let Node::Split { children, .. } = node else { return None };
            let first = |n: &Node| {
                let mut ids = Vec::new();
                n.leaves(&mut ids);
                ids[0]
            };
            match children.windows(2).position(|w| first(&w[0].0) == before && first(&w[1].0) == after) {
                Some(i) => Some((children, i)),
                None => children.iter_mut().find_map(|(n, _)| find(n, before, after)),
            }
        }
        if let Some(tab) = self.tabs.get_mut(self.active)
            && let Some((children, i)) = find(&mut tab.root, before, after)
        {
            f(children, i);
        }
    }

    /// Where a dragged divider goes: the pointer's place between the far edges of the two parts beside it.
    pub(super) fn drag_divider(&mut self, ev: &DragMoveEvent<DividerDrag>, cx: &mut Context<Self>) {
        let drag = ev.drag(cx);
        let (before, after, axis) = (drag.before, drag.after, drag.axis);
        let drawn = self.drawn.clone();
        self.dividing = Some((before, after));
        self.with_divider(before, after, |children, i| {
            let span = |n: &Node| {
                let mut ids = Vec::new();
                n.leaves(&mut ids);
                let mut all = drawn.iter().filter(|(id, _)| ids.contains(id)).map(|(_, b)| *b);
                let first = all.next()?;
                Some(all.fold(first, |a, b| a.union(&b)))
            };
            let (Some(a), Some(b)) = (span(&children[i].0), span(&children[i + 1].0)) else { return };
            let (from, to, at) = match axis {
                Axis::Horizontal => (a.left(), b.right(), ev.event.position.x),
                Axis::Vertical => (a.top(), b.bottom(), ev.event.position.y),
            };
            if to <= from {
                return;
            }
            let both = children[i].1 + children[i + 1].1;
            let want = both * ((at - from) / (to - from)).clamp(0.0, 1.0);
            let by = want - children[i].1;
            move_divider(children, i, by);
        });
        cx.notify();
    }
}
