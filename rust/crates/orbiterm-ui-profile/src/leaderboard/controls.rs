//! What the bar's buttons and menus do.
use super::*;

impl Leaderboard {
    pub(super) fn set_metric(&mut self, tokens: bool, cx: &mut Context<Self>) {
        if tokens != self.tokens {
            self.tokens = tokens;
            self.slid = Some(("lb-what", Instant::now()));
            self.pick = Default::default();
            self.changed(true, cx);
        }
    }

    pub(super) fn set_all_time(&mut self, all: bool, cx: &mut Context<Self>) {
        if all != self.by_all {
            self.by_all = all;
            self.changed(true, cx);
        }
    }

    pub(super) fn set_friends(&mut self, friends: bool, cx: &mut Context<Self>) {
        if !self.picked() && friends != self.friends_pref {
            self.friends_pref = friends;
            self.slid = Some(("lb-who", Instant::now()));
            self.changed(true, cx);
        }
    }

    pub(crate) fn go_week(&mut self, week: Option<String>, cx: &mut Context<Self>) {
        let cur = self.bounds().1;
        self.by_all = false;
        self.week = week.filter(|w| *w < cur);
        self.changed(true, cx);
    }

    pub(super) fn step(&mut self, by: i64, cx: &mut Context<Self>) {
        let next = add_days(&self.active_week(), 7 * by).max(self.bounds().0);
        self.go_week(Some(next), cx);
    }

    pub(crate) fn toggle_whole(&mut self, cx: &mut Context<Self>) {
        self.whole = !self.whole;
        self.lay_out();
        cx.notify();
    }

    pub(crate) fn set_tool(&mut self, tool: &str, cx: &mut Context<Self>) {
        if self.pick[0] != tool {
            self.pick = [tool.to_owned(), String::new(), String::new()];
            self.changed(false, cx);
        }
    }

    pub(super) fn set_pick(&mut self, which: usize, value: String, cx: &mut Context<Self>) {
        self.pick[which] = value;
        if which == 1 {
            self.pick[2].clear();
        }
        self.changed(false, cx);
    }

    /// The models and efforts there are numbers for.
    pub(super) fn fill_menus(&mut self, cx: &mut Context<Self>) {
        let [tool, model, effort] = self.pick.clone();
        let options = cm::list(&self.board, "options");
        let of = |key: &str, now: &str, fits: &dyn Fn(&Value) -> bool| {
            let mut found: Vec<String> = Vec::new();
            for v in options.iter().filter(|o| fits(o)).map(|o| cm::s(o, key)).filter(|v| !v.is_empty()) {
                if !found.contains(&v) {
                    found.push(v);
                }
            }
            if !now.is_empty() && !found.iter().any(|v| v == now) {
                found.insert(0, now.to_owned());
            }
            found
        };
        let by_tool = |o: &Value| tool.is_empty() || cm::s(o, "tool") == tool;
        let models = of("model", &model, &by_tool);
        let efforts = of("effort", &effort, &|o| by_tool(o) && (model.is_empty() || cm::s(o, "model") == model));
        self.efforts = !efforts.is_empty();
        let any = [tp("leaderboard.anyModel", &[("ai", ai_name(&tool))]), t("leaderboard.anyEffort")];
        for (((menu, any), list), now) in self.menus.iter().zip(any).zip([models, efforts]).zip([model, effort]) {
            let all = std::iter::once((SharedString::default(), any.into())).chain(list.into_iter().map(|v| (v.clone().into(), v.into()))).collect();
            menu.update(cx, |m, cx| m.set(all, now, cx));
        }
    }

    pub(crate) fn open_person(&self, id: &str, window: &mut Window, cx: &mut App) {
        let seed = self.all.iter().find(|r| r.id == id).map(|r| r.raw.clone());
        let opts = crate::profile::Opts { from: Some("board".into()), list: self.all.iter().map(|r| r.raw.clone()).collect(), seed, edit: false };
        crate::profile::open_with(id, opts, window, cx);
    }

    /// Your own row to the middle of the list.
    pub(super) fn go_to_me(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(ix) = self.me_item else { return };
        let row = r(ROW).to_pixels(window.rem_size());
        let tall = |i: usize| self.list.bounds_for_item(i).map_or(if i == 0 { self.head_tall } else { row }, |b| b.size.height);
        // The room over it, filled upwards; what is too much of the last one taken lies above the edge.
        let (mut first, mut room) = (ix, (self.list.viewport_bounds().size.height - row) / 2.0);
        while first > 0 && room > px(0.0) {
            first -= 1;
            room -= tall(first);
        }
        self.list.glide_to(ListOffset { item_ix: first, offset_in_item: (-room).max(px(0.0)) }, cx);
    }

    /// Up and down go through the people, the podium's first place first.
    pub(super) fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.modified() || !matches!(key, "up" | "down" | "home" | "end") {
            return;
        }
        let podium = (0..self.podium()).map(|i| (0, i));
        let rows = self.items.iter().enumerate().filter_map(|(at, it)| if let Item::Row(i) = it { Some((at, *i)) } else { None });
        let people: Vec<(usize, String)> = podium.chain(rows).map(|(at, i)| (at, self.all[i].id.clone())).filter(|(_, id)| !id.is_empty()).collect();
        let Some(last) = people.len().checked_sub(1) else { return };
        let now = people.iter().position(|(_, id)| self.rows_focus.get(id).is_some_and(|f| f.is_focused(window)));
        if now.is_none() && matches!(key, "home" | "end") {
            return;
        }
        let next = match (key, now) {
            ("home", _) | (_, None) => 0,
            ("end", _) => last,
            ("down", Some(i)) => (i + 1).min(last),
            (_, Some(i)) => i.saturating_sub(1),
        };
        let (at, id) = &people[next];
        self.list.scroll_to_reveal_item(*at);
        self.focus_of(id, cx).focus(window, cx);
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn focus_of(&mut self, id: &str, cx: &mut App) -> FocusHandle {
        self.rows_focus.entry(id.to_owned()).or_insert_with(|| cx.focus_handle()).clone()
    }

    pub(super) fn in_front(cx: &App) -> bool {
        pages::in_front(KEY, cx)
    }
}
