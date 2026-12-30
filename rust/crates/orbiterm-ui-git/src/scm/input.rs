//! Keys, clicks, menus and dragging in the side list.
use super::*;

impl SourceControl {
    /// The keys the card takes before the app does. True: taken.
    pub(super) fn key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.shown(window, cx) || layer::has_sheet(window, cx) || self.menu.is_some() || !self.focus.contains_focused(window, cx) {
            return false;
        }
        let m = &k.modifiers;
        let command = if cfg!(target_os = "macos") { m.platform && !m.control } else { m.control && !m.platform };
        let front = self.front(cx);
        if command && !m.alt && !m.shift && k.key == "w" && let Some(tab) = front {
            self.close_tab(tab, window, cx);
            return true;
        }
        if m.control && !m.platform && !m.alt && k.key == "tab" {
            let tabs = self.tabs(cx);
            if tabs.len() < 2 {
                return false;
            }
            let at = tabs.iter().position(|t| Some(*t) == front).unwrap_or(0);
            let next = (at + if m.shift { tabs.len() - 1 } else { 1 }) % tabs.len();
            self.pick(tabs[next], window, cx);
            return true;
        }
        match front {
            Some(Tab::File(id)) => self.files.read(cx).view(id).is_some_and(|v| v.update(cx, |v, cx| v.key(k, window, cx))),
            _ => false,
        }
    }

    /// Up and down move through a list's rows, Enter opens, left and right fold (VS Code's list keys).
    pub(crate) fn list_key(&mut self, graph: bool, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.modified() || !matches!(key, "up" | "down" | "left" | "right" | "enter") {
            return;
        }
        let keys: Vec<(usize, String)> = if graph {
            (0..self.lines.len()).filter_map(|i| Some((i, self.line_key(i)?))).collect()
        } else {
            (0..self.rows.len()).filter_map(|i| Some((i, self.row_key(i)?))).collect()
        };
        let now = keys.iter().position(|(_, k)| Some(k) == self.sel.as_ref());
        match (key, now) {
            ("up" | "down", _) => {
                let to = match now {
                    Some(i) if key == "down" => (i + 1).min(keys.len().saturating_sub(1)),
                    Some(i) => i.saturating_sub(1),
                    None => 0,
                };
                let Some((ix, k)) = keys.get(to) else { return };
                self.sel = Some(k.clone());
                if graph {
                    self.graph_scroll.scroll_to_item(*ix, ScrollStrategy::Nearest);
                } else {
                    self.changes.scroll_to_reveal_item(*ix);
                }
                if k.starts_with("f:") || k.starts_with("h:") {
                    self.click(graph, *ix, window, cx);
                }
            }
            ("enter", Some(i)) => self.click(graph, keys[i].0, window, cx),
            (_, Some(i)) => {
                let k = &keys[i].1;
                let open = key == "right";
                if let Some(hash) = k.strip_prefix("c:") {
                    if open != self.opened.contains_key(hash) {
                        self.click(graph, keys[i].0, window, cx);
                    }
                } else if k.starts_with("r:") || k.starts_with("g:") {
                    if open { self.shut.remove(k) } else { self.shut.insert(k.clone()) };
                    self.rebuild(cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn row_key(&self, i: usize) -> Option<String> {
        match *self.rows.get(i)? {
            CRow::Repo(r) => Some(format!("r:{}", self.view.repos[r].repo.root)),
            CRow::Group(r, g) => Some(group_key(&self.view.repos[r].repo.root, self.view.repos[r].groups[g].kind)),
            CRow::File(r, g, f) => {
                let f = &self.view.repos[r].groups[g].files[f];
                Some(format!("f:{}|{}|{}", self.view.repos[r].repo.root, f.change.path, u8::from(f.staged)))
            }
            _ => None,
        }
    }

    pub(crate) fn line_key(&self, i: usize) -> Option<String> {
        match *self.lines.get(i)? {
            GLine::Commit(r) => Some(format!("c:{}", self.graph.rows[r].item.id)),
            GLine::File(r, f) => {
                let id = &self.graph.rows[r].item.id;
                Some(format!("h:{id}|{}", self.opened.get(id)?.as_ref()?.get(f)?.path))
            }
            GLine::More => None,
        }
    }

    /// A row's click, the mouse's or Enter's.
    pub(crate) fn click(&mut self, graph: bool, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let key = if graph { self.line_key(i) } else { self.row_key(i) };
        if key.is_some() {
            self.sel = key.clone();
            window.focus(&self.lists[usize::from(graph)], cx);
        }
        if graph {
            match self.lines.get(i).copied() {
                Some(GLine::More) => self.load_graph(true, window, cx),
                Some(GLine::Commit(r)) => {
                    let row = &self.graph.rows[r];
                    if !matches!(row.kind, RowKind::Incoming | RowKind::Outgoing) {
                        self.toggle_commit(row.item.id.clone(), window, cx);
                    }
                }
                Some(GLine::File(r, f)) => {
                    let item = &self.graph.rows[r].item;
                    let Some(f) = self.opened.get(&item.id).and_then(|o| o.as_ref()?.get(f)) else { return };
                    let spec = Spec {
                        root: self.graph.root.clone().unwrap_or_default(),
                        path: f.path.clone(),
                        staged: false,
                        commit: item.id.clone(),
                        parent: item.parent_ids.first().cloned(),
                        status: f.status.clone(),
                    };
                    self.open_diff(spec, cx);
                }
                None => {}
            }
            return;
        }
        let Some(row) = self.rows.get(i).copied() else { return };
        let (CRow::Repo(ri) | CRow::Input(ri) | CRow::Button(ri) | CRow::Group(ri, _) | CRow::File(ri, ..)) = row;
        let root = self.view.repos[ri].repo.root.clone();
        self.use_repo(&root, window, cx);
        match row {
            // A group folds with a click anywhere on it; a repo with its twistie (its row has buttons).
            CRow::Group(..) => self.fold(key.unwrap_or_default(), cx),
            CRow::File(_, gi, fi) => {
                let f = &self.view.repos[ri].groups[gi].files[fi];
                let spec = Spec { root, path: f.change.path.clone(), staged: f.staged, commit: String::new(), parent: None, status: f.change.status.clone() };
                self.open_diff(spec, cx);
            }
            _ => {}
        }
    }

    pub(crate) fn fold(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.shut.remove(&key) {
            self.shut.insert(key);
        }
        self.rebuild(cx);
    }

    pub(crate) fn toggle_pane(&mut self, which: usize, cx: &mut Context<Self>) {
        self.pane_shut[which] = !self.pane_shut[which];
        prefs::set(if which == 0 { "git.shut.changes" } else { "git.shut.graph" }, self.pane_shut[which]);
        cx.notify();
    }

    pub(crate) fn open_menu(&mut self, items: Vec<Item>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let before = window.focused(cx);
        let menu = menu::Menu::system(items, at, window, cx);
        let gone = cx.subscribe_in(&menu, window, move |this, menu, _: &DismissEvent, window, cx| {
            // The keyboard goes back to where it was.
            if menu.focus_handle(cx).is_focused(window)
                && let Some(f) = &before
            {
                window.focus(f, cx);
            }
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }

    /// A menu's row that does something to the page.
    pub(crate) fn item(cx: &Context<Self>, label: String, f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> Item {
        let this = cx.weak_entity();
        Item::new(label, move |window, cx| {
            let _ = this.update(cx, |this, cx| f(this, window, cx));
        })
    }

    /// Both sizes are kept as at the normal text size: they grow with it.
    pub(super) fn dragged(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let side = self.side_at;
        let real = |x: Pixels| x / window.rem_size() * orbiterm_ui::TEXT;
        match self.drag {
            Some(Drag::Side) => self.side_w = real(at.x - side.left()).min(real(px(self.page_w)) - MIN_CARD).max(MIN_SIDE),
            Some(Drag::Graph) => self.graph_h = real(side.bottom() - at.y).min(real(side.size.height) - 35.0 - MIN_PANE).max(MIN_PANE),
            None => return,
        }
        cx.notify();
    }

    pub(super) fn drop_sash(&mut self, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Side) => prefs::set("git.sideWidth", self.side_w.round() as f64),
            Some(Drag::Graph) => prefs::set("git.graphHeight", self.graph_h.round() as f64),
            None => return,
        }
        cx.notify();
    }
}
