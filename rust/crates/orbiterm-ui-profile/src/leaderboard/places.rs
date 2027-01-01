//! Who stands where: the podium, the gaps and the words for them, and the goal and week moments.
use super::*;

impl Leaderboard {
    pub(crate) fn me(&self) -> Option<Row> {
        self.all.iter().find(|r| r.me).cloned()
    }

    pub(crate) fn total(&self) -> i64 {
        Some(cm::int(&self.board, "total")).filter(|t| *t > 0).unwrap_or(self.all.len() as i64)
    }

    /// How many stand on the podium instead of in the rows.
    pub(crate) fn podium(&self) -> usize {
        if self.all.len() > 3 { 3 } else { 0 }
    }

    /// You are far down: the middle of the board folds away.
    pub(crate) fn far(&self) -> bool {
        self.podium() > 0 && self.all.iter().any(|r| r.me && r.pos > 10)
    }

    /// The list's items: the head, the rows, the foot.
    pub(super) fn lay_out(&mut self) {
        let top = self.podium();
        let mine = self.all.iter().position(|r| r.me);
        let fold = (self.far() && !self.whole).then(|| mine.map_or(0, |i| self.all[i].pos));
        let mut items = vec![Item::Head];
        let mut last = top as i64;
        for (i, r) in self.all.iter().enumerate().skip(top) {
            if fold.is_some_and(|me| r.pos > 5 && (r.pos - me).abs() > 2) {
                continue;
            }
            if r.pos != last + 1 {
                items.push(Item::Gap(r.pos - last - 1));
            }
            items.push(Item::Row(i));
            last = r.pos;
        }
        items.push(Item::Foot);
        self.me_item = mine.and_then(|i| if i < top { Some(0) } else { items.iter().position(|it| *it == Item::Row(i)) });
        let scroll = self.list.logical_scroll_top();
        self.list.reset(items.len());
        if scroll.item_ix < items.len() {
            self.list.scroll_to(scroll);
        }
        self.items = items;
    }

    pub(super) fn places(&self) -> HashMap<String, usize> {
        self.items.iter().enumerate().filter_map(|(at, it)| if let Item::Row(i) = it { Some((self.all[*i].id.clone(), at)) } else { None }).filter(|(id, _)| !id.is_empty()).collect()
    }

    pub(super) fn slide_from(&mut self, before: HashMap<String, usize>) {
        let moved: HashMap<String, f32> = self.places().into_iter().filter_map(|(id, at)| before.get(&id).map(|was| *was as f32 - at as f32).filter(|d| *d != 0.0).map(|d| (id, d))).collect();
        self.slide = (!moved.is_empty()).then(|| (Instant::now(), moved));
    }

    /// Mondays start from nothing: a place against Sunday's says nothing.
    pub(crate) fn week_just_began(&self) -> bool {
        !self.by_all && chrono::Local::now().weekday() == chrono::Weekday::Mon
    }

    /// Says it when your place changed: since the last look, or once a day since yesterday.
    pub(super) fn announce(&mut self, cx: &mut Context<Self>) {
        let Some(me) = self.me().filter(|m| m.pos > 0) else { return };
        if !self.is_live_week() || self.tokens && self.pick.iter().any(|p| !p.is_empty()) {
            return;
        }
        let (who, what) = (if self.friends() { "friends" } else { "all" }, if self.tokens { "tokens" } else { "xp" });
        let board = format!("{what}-{who}");
        let where_ = t(&format!("leaderboard.where.{who}.week.{what}"));
        let pos = me.pos.to_string();
        let was = cx.default_global::<Kept>().places.insert(board.clone(), me.pos);
        if let Some(was) = was.filter(|w| *w != me.pos) {
            let key = if me.pos < was { "leaderboard.climbed" } else { "leaderboard.dropped" };
            return layer::toast(tp(key, &[("pos", &pos), ("where", &where_)]), cx);
        }
        let Some(prev) = me.prev.filter(|p| *p != me.pos && was.is_none() && !self.week_just_began()) else { return };
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let key = format!("lb-told-{board}");
        if prefs::string(&key).as_deref() == Some(&today) {
            return;
        }
        prefs::set(&key, today);
        let key = if prev > me.pos { "leaderboard.up" } else { "leaderboard.down" };
        layer::toast(tp(key, &[("count", &(prev - me.pos).abs().to_string()), ("pos", &pos), ("where", &where_)]), cx);
    }

    /// The staging strip's PLAY: the goal's moment now, as if the goal were reached.
    pub(crate) fn play_goal(cx: &mut App) {
        if let Some(page) = cx.default_global::<Kept>().page.as_ref().and_then(WeakEntity::upgrade) {
            page.update(cx, |p, cx| p.goal_moment(cx));
        }
    }

    /// Everyone's goal of the week reached: once a week the bar fills with flame, with a short sound.
    pub(super) fn goal_moment(&mut self, cx: &mut Context<Self>) {
        let c = self.board.get("community").cloned().unwrap_or_default();
        let goal = cm::n(&c, "goal");
        let forced = staging::goal_now();
        if self.tokens || self.friends() || !self.is_live_week() || goal <= 0.0 || (cm::n(&c, "seconds") < goal && !forced) {
            return;
        }
        let week = cm::opt(&c, "week").unwrap_or_else(local_monday);
        if !forced {
            if prefs::string("lb-goal-moment").as_deref() == Some(&week) {
                return;
            }
            prefs::set("lb-goal-moment", week);
        }
        orbiterm_ui::sound::play("accept");
        self.goal = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(4600)).await;
            let _ = this.update(cx, |this, cx| {
                this.goal = None;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn score(&self, u: &Row) -> i64 {
        if self.tokens {
            u.tokens
        } else if self.by_all {
            u.xp
        } else {
            u.week
        }
    }

    pub(crate) fn score_text(&self, u: &Row) -> String {
        if self.tokens {
            cm::tokens(u.tokens as f64)
        } else if self.by_all {
            xp::num(u.xp)
        } else {
            format!("+{}", xp::num(u.week))
        }
    }

    pub(crate) fn unit(&self) -> String {
        if self.tokens { t("leaderboard.unitTokens") } else { "XP".into() }
    }

    pub(super) fn gap_text(&self, n: i64) -> String {
        format!("{} {}", if self.tokens { cm::tokens(n as f64) } else { xp::num(n) }, self.unit())
    }

    /// "120 XP behind #3".
    pub(crate) fn behind(&self, me: &Row) -> Option<String> {
        let above = self.all.iter().find(|x| x.pos == me.pos - 1)?;
        let (gap, pos) = (self.score(above) - self.score(me), above.pos.to_string());
        Some(if gap > 0 { tp("leaderboard.behind", &[("gap", &self.gap_text(gap)), ("pos", &pos)]) } else { tp("leaderboard.level", &[("pos", &pos)]) })
    }

    pub(crate) fn ahead(&self, me: &Row) -> Option<String> {
        let below = self.all.iter().find(|x| me.pos == 1 && x.pos == 2)?;
        Some(tp("leaderboard.ahead", &[("gap", &self.gap_text(self.score(me) - self.score(below)))]))
    }

    /// "5–11 Nov": the week as a range of days.
    pub(crate) fn range_text(&self, start: &str) -> String {
        let Some(a) = parse_day(start) else { return String::new() };
        let b = a + chrono::Duration::days(6);
        let (from, to) = (a.day().to_string(), b.day().to_string());
        let (m1, m2) = (orbiterm_ui::fmt::month(a), orbiterm_ui::fmt::month(b));
        if a.month() == b.month() {
            tp("leaderboard.rangeSame", &[("from", &from), ("to", &to), ("month", m2)])
        } else {
            tp("leaderboard.rangeDiff", &[("from", &from), ("fromMonth", m1), ("to", &to), ("toMonth", m2)])
        }
    }

    /// "This week" and its days, or only the days of an older one.
    pub(crate) fn week_name(&self, start: &str) -> (String, String) {
        let cur = self.bounds().1;
        if start == cur {
            (t("leaderboard.thisWeek"), self.range_text(start))
        } else if start == add_days(&cur, -7) {
            (t("leaderboard.lastWeek"), self.range_text(start))
        } else {
            (self.range_text(start), String::new())
        }
    }
}
