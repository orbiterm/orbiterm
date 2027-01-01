//! The tabs and splits as they are written down for the next launch, and how they come back from there.

use super::{Workspace, WorkspaceEvent};
use super::closed::{Folded, Shut, next_number};
use super::tree::Node;
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::session::Restored;
use orbiterm_term::Session;
use orbiterm_term::session::Launch;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use gpui::prelude::*;
use gpui::*;

impl Workspace {
    /// The tabs as they stand, by the terminals' session names, for the next launch.
    pub fn layout(&self, cx: &App) -> Value {
        let name = |id: &EntityId| self.pane(*id).or_else(|| self.parked.iter().find(|p| p.view.entity_id() == *id)).map(|p| p.view.read(cx).session().name());
        fn node(n: &Node, name: &impl Fn(&EntityId) -> Option<String>) -> Value {
            match n {
                Node::Leaf(id) => json!(name(id)),
                Node::Split { axis, children } => json!({
                    "column": *axis == Axis::Vertical,
                    "parts": children.iter().map(|(n, share)| json!([node(n, name), share])).collect::<Vec<_>>(),
                }),
            }
        }
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.page.is_none())
            .map(|(i, t)| json!({ "root": node(&t.root, &name), "active": name(&t.active), "front": i == self.active }))
            .collect();
        let named: HashMap<String, String> = self.panes.iter().chain(&self.parked).filter_map(|p| Some((p.view.read(cx).session().name(), p.named.clone()?))).collect();
        let parked: Vec<String> = self.parked.iter().map(|p| p.view.read(cx).session().name()).collect();
        // The windows closed with their terminals running: they come back as windows too.
        let closed: Vec<Value> = self
            .shut
            .iter()
            .filter_map(|(_, s)| match s {
                Shut::Window(Folded { tabs, front, own, number, .. }) => Some(json!({
                    "own": own.as_ref().and_then(&name), "number": number,
                    "tabs": tabs.iter().enumerate().map(|(i, (root, active))| json!({ "root": node(root, &name), "active": name(active), "front": i == *front })).collect::<Vec<_>>(),
                })),
                _ => None,
            })
            .collect();
        // Which window the closed ones were closed out of, by its number.
        let out_of: HashMap<String, u64> = self.parked.iter().filter_map(|p| Some((p.view.read(cx).session().name(), p.out_of?))).collect();
        json!({ "tabs": tabs, "names": named, "parked": parked, "closed": closed, "own": self.own.as_ref().and_then(&name), "number": self.number, "out_of": out_of })
    }

    /// The terminals of the last run start again, as the Mac's and Windows' do: hidden, each window with the tabs and splits it had
    /// (one the file doesn't know gets a window of its own), to be opened from the chats list.
    /// The ones that could not be started are given back.
    pub fn restore(&mut self, restored: Vec<Restored>, layout: Option<Value>, window: &mut Window, cx: &mut Context<Self>) -> Vec<Restored> {
        let mut lost = Vec::new();
        let mut ids: HashMap<String, EntityId> = HashMap::new();
        let mut order = Vec::new();
        let (cols, rows) = self.grid(window);
        for r in restored {
            let command = r.args.clone().map(|a| if orbiterm_model::launch::is_other_ai(&a) { a } else { std::iter::once("claude".to_owned()).chain(a).collect() });
            let account = r.account.as_deref().and_then(|id| ClaudeAccounts::account(Some(id)));
            let launch = Launch { cwd: PathBuf::from(&r.cwd), command, account_dir: account.and_then(|a| a.env_dir().map(PathBuf::from)) };
            match Session::start(&r.name, launch, cols, rows) {
                Ok(s) => {
                    // Kept for a shell that starts anew: one that never stopped shows its own screen.
                    let first = crate::restore::first_text(&r);
                    let first = if s.replayed() { "" } else { &first };
                    let id = self.adopt(s, first, window, cx);
                    order.push(id);
                    ids.insert(r.name, id);
                }
                Err(e) => {
                    tracing::error!("cannot start a terminal again: {e:#}");
                    lost.push(r);
                }
            }
        }
        let back = self.windows_of(&layout.unwrap_or_default(), &ids, order);
        for p in std::mem::take(&mut self.panes) {
            p.view.clone().update(cx, |v, _| v.blur());
            self.parked.push(p);
        }
        // With a layout that keeps the terminals here, the tabs this window had itself are its tabs again.
        let (mine, closed): (Vec<_>, Vec<_>) = back.into_iter().partition(|(_, own)| *own && self.docked);
        self.shut.extend(closed.into_iter().map(|(f, _)| (0, Shut::Window(f))));
        for (folded, _) in mine {
            self.unfold_here(folded, window, cx);
        }
        cx.emit(WorkspaceEvent::Changed);
        cx.notify();
        lost
    }

    /// The windows as `layout` has them, with the terminals that are back (`ids` by their names, `order` as they came). True with the
    /// one that is this window's own tabs.
    fn windows_of(&mut self, layout: &Value, ids: &HashMap<String, EntityId>, mut order: Vec<EntityId>) -> Vec<(Folded, bool)> {
        fn node(v: &Value, ids: &HashMap<String, EntityId>) -> Option<Node> {
            if let Some(name) = v.as_str() {
                return ids.get(name).map(|id| Node::Leaf(*id));
            }
            let parts = v.get("parts")?.as_array()?;
            let mut children: Vec<(Node, f32)> = parts.iter().filter_map(|p| Some((node(p.get(0)?, ids)?, p.get(1)?.as_f64()?.clamp(0.01, 1.0) as f32))).collect();
            let total: f32 = children.iter().map(|(_, s)| s).sum();
            children.iter_mut().for_each(|(_, s)| *s /= total);
            match children.len() {
                0 => None,
                1 => Some(children.remove(0).0),
                _ => Some(Node::Split { axis: if v["column"] == true { Axis::Vertical } else { Axis::Horizontal }, children }),
            }
        }
        // The windows of the last run; the older runs kept their tabs in the dashboard's own, which is the file's top level.
        let windows: Vec<&Value> = layout["windows"].as_array().into_iter().flatten().chain(layout["closed"].as_array().into_iter().flatten()).chain(std::iter::once(layout)).collect();
        let mut back = Vec::new();
        // The windows' numbers of the last run, and their new ones.
        let mut numbers: HashMap<u64, u64> = HashMap::new();
        let mut number = |v: &Value| v.as_u64().map(|n| *numbers.entry(n).or_insert_with(next_number));
        for w in &windows {
            for (name, of) in w["out_of"].as_object().into_iter().flatten() {
                if let Some(p) = ids.get(name).and_then(|id| self.pane_mut(*id)) {
                    p.out_of = number(of);
                }
            }
            for (name, given) in w["names"].as_object().into_iter().flatten() {
                if let (Some(id), Some(given)) = (ids.get(name), given.as_str())
                    && let Some(p) = self.pane_mut(*id)
                {
                    p.named = Some(given.to_owned());
                }
            }
            let mut front = None;
            let mut tabs = Vec::new();
            for tab in w["tabs"].as_array().into_iter().flatten() {
                let Some(root) = node(&tab["root"], ids) else { continue };
                let leaves = root.ids();
                // A terminal is in one place only, whatever the file says.
                if leaves.iter().any(|id| !order.contains(id)) {
                    continue;
                }
                order.retain(|id| !leaves.contains(id));
                let active = tab["active"].as_str().and_then(|n| ids.get(n)).copied().filter(|id| leaves.contains(id)).unwrap_or(leaves[0]);
                if tab["front"] == true {
                    front = Some(tabs.len());
                }
                tabs.push((root, active));
            }
            if !tabs.is_empty() {
                let all: Vec<EntityId> = tabs.iter().flat_map(|(root, _): &(Node, EntityId)| root.ids()).collect();
                let own = w["own"].as_str().and_then(|n| ids.get(n)).copied().filter(|id| all.contains(id)).or(all.first().copied());
                back.push((Folded { tabs, front: front.unwrap_or(0), own, number: number(&w["number"]).unwrap_or(0), ..Default::default() }, std::ptr::eq(*w, layout)));
            }
        }
        for id in order {
            let own = self.any_pane(id).filter(|p| p.out_of.is_none()).map(|_| id);
            back.push((Folded { tabs: vec![(Node::Leaf(id), id)], own, ..Default::default() }, false));
        }
        back
    }
}
