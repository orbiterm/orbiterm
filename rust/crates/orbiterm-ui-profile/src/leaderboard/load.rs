//! Asking the server for a week and keeping the answers fresh.
use super::*;

impl Leaderboard {
    /// A heartbeat answered, or the connection came or went.
    pub(super) fn heard(&mut self, online: Entity<Online>, cx: &mut Context<Self>) {
        let state = &online.read(cx).state;
        let (working, off, there) = (state.working, state.link == Link::Unreachable, state.link == Link::Online && state.registered == Some(true));
        let back = self.offline && !off;
        if working.is_some() && working != self.working {
            // The first number of a visit is greeted three times, a change once.
            self.ping(if self.working.is_none() { 3 } else { 1 }, cx);
            self.ticked = self.working.map(|_| Instant::now());
        }
        if off != self.offline || working != self.working && (working.is_some() || there) {
            self.offline = off;
            if working.is_some() || there {
                self.working = working;
            }
            cx.notify();
        }
        if working.is_some() {
            (self.silent, self.live_wait) = (false, None);
        }
        self.wait_for_number(&online, cx);
        if back && matches!(self.shown, Shown::Failed(_)) {
            self.load(false, true, cx);
        }
    }

    /// An older server doesn't send the number: the card goes after more than a heartbeat without it.
    pub(super) fn wait_for_number(&mut self, online: &Entity<Online>, cx: &mut Context<Self>) {
        let state = &online.read(cx).state;
        if self.working.is_some() || self.silent || self.live_wait.is_some() || state.link != Link::Online || state.registered != Some(true) {
            return;
        }
        self.live_wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(70)).await;
            let _ = this.update(cx, |this, cx| {
                (this.live_wait, this.silent) = (None, true);
                cx.notify();
            });
        }));
    }

    pub(super) fn ping(&mut self, times: u64, cx: &mut Context<Self>) {
        self.pinging = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1600 * times)).await;
            let _ = this.update(cx, |this, cx| {
                this.pinging = None;
                cx.notify();
            });
        }));
    }

    /// A picked model or effort: the server then shows only you and your friends (picking one by one would give away a
    /// stranger's numbers), so the board is the friends one whatever the control was left on.
    pub(crate) fn picked(&self) -> bool {
        self.tokens && self.pick[1..].iter().any(|p| !p.is_empty())
    }

    pub(crate) fn friends(&self) -> bool {
        self.friends_pref || self.picked()
    }

    /// The first week there is a board for, and this one.
    pub(crate) fn bounds(&self) -> (String, String) {
        let w = self.board.get("weeks").or(self.weeks.as_ref());
        let of = |key: &str| w.and_then(|w| cm::opt(w, key));
        (of("first").unwrap_or_else(|| FIRST_WEEK.into()), of("current").unwrap_or_else(local_monday))
    }

    pub(crate) fn active_week(&self) -> String {
        self.week.clone().unwrap_or_else(|| self.bounds().1)
    }

    pub(super) fn is_current_week(&self) -> bool {
        self.week.as_ref().is_none_or(|w| *w >= self.bounds().1)
    }

    pub(crate) fn is_live_week(&self) -> bool {
        !self.by_all && self.is_current_week()
    }

    pub(super) fn query(&self) -> BoardQuery {
        BoardQuery { all_time: self.by_all, friends: self.friends(), week: self.week.clone().filter(|_| !self.by_all) }
    }

    pub(super) fn key_of(&self, q: &BoardQuery) -> String {
        format!("{}|{}", q.path(), if self.tokens { format!("tokens|{}", self.pick.join("|")) } else { "xp".into() })
    }

    /// Asks for a board as the page stands.
    pub(super) fn ask(&self, q: BoardQuery, cx: &mut Context<Self>) -> Task<Result<Value, ApiError>> {
        let (tokens, pick) = (self.tokens, self.pick.clone());
        online::ask(cx, move |client| if tokens { lb::tokens(client, &q, some(&pick[0]), some(&pick[1]), some(&pick[2])) } else { client.get::<Value>(&q.path()) })
    }

    /// A control changed: what is kept is shown at once, and asked for again when it is old. `enter`: people come in anew.
    pub(super) fn changed(&mut self, enter: bool, cx: &mut Context<Self>) {
        prefs::set("lb-metric", if self.tokens { "tokens" } else { "xp" });
        prefs::set("lb-by", if self.by_all { "all" } else { "week" });
        prefs::set("lb-who", if self.friends_pref { "friends" } else { "everyone" });
        self.whole = false;
        self.load(false, enter, cx);
    }

    /// `live`: the minute's refresh. It keeps what is shown when it fails, and whoever moved slides.
    pub(super) fn load(&mut self, live: bool, enter: bool, cx: &mut Context<Self>) {
        self.seq += 1;
        let seq = self.seq;
        // The minute's refresh isn't due while a board is on its way.
        self.timer = None;
        let q = self.query();
        let key = self.key_of(&q);
        let (metric, friends) = (if self.tokens { "tokens" } else { "xp" }, self.friends());
        let weeks_key = format!("{metric}|{friends}");
        if let Some(w) = self.weeks_kept.get(&weeks_key) {
            self.weeks = Some(w.clone());
        }
        let mut quiet = live;
        if !live {
            if let Some((at, data)) = cx.default_global::<Kept>().boards.get(&key).cloned() {
                self.show(data, at, enter, cx);
                let fresh = !self.by_all && !self.is_current_week() || at.elapsed() < STALE;
                if fresh && self.weeks_kept.contains_key(&weeks_key) {
                    return;
                }
                // It is asked for now: the next minute counts from here.
                self.loaded_at = Some(Instant::now());
                quiet = true;
            } else {
                // The week pane keeps the bounds it knows while the new board is on its way.
                self.board = Value::Null;
                self.all.clear();
                self.items.clear();
                self.shown = Shown::Loading;
                cx.notify();
            }
        }
        let board = self.ask(q, cx);
        let weeks = (!self.weeks_kept.contains_key(&weeks_key)).then(|| online::ask(cx, move |c| lb::weeks(c, metric, friends)));
        cx.spawn(async move |this, cx| {
            let r = board.await;
            let w = match weeks {
                Some(w) => w.await.ok(),
                None => None,
            };
            let _ = this.update(cx, |this, cx| {
                if seq != this.seq {
                    return;
                }
                let more = w.is_some();
                if let Some(w) = w {
                    this.weeks_kept.insert(weeks_key, w.clone());
                    this.weeks = Some(w);
                }
                match r {
                    Ok(data) => {
                        let now = Instant::now();
                        let boards = &mut cx.default_global::<Kept>().boards;
                        boards.insert(key, (now, data.clone()));
                        // A walk back through the weeks isn't all held.
                        while boards.len() > 8 {
                            let Some(old) = boards.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) else { break };
                            boards.remove(&old);
                        }
                        let before = quiet.then(|| this.places());
                        if quiet {
                            this.take(data, now, cx);
                        } else {
                            this.show(data, now, enter, cx);
                        }
                        if let Some(before) = before {
                            this.slide_from(before);
                        }
                        this.announce(cx);
                        this.goal_moment(cx);
                    }
                    Err(e) if quiet && !matches!(this.shown, Shown::Failed(_)) => {
                        tracing::debug!("the board's refresh failed: {}", e.code);
                        this.loaded_at = Some(Instant::now());
                        if more {
                            cx.notify();
                        }
                    }
                    Err(e) => {
                        this.shown = Shown::Failed(e.code);
                        this.loaded_at = Some(Instant::now());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// A board comes on the screen: its bars grow, its people come in, and everyone's hours count up the first time.
    pub(super) fn show(&mut self, data: Value, at: Instant, enter: bool, cx: &mut Context<Self>) {
        self.take(data, at, cx);
        let now = Some(Instant::now());
        self.grown = now;
        self.entered = now.filter(|_| enter);
        self.slide = None;
        if !self.counted && !self.tokens && self.is_live_week() {
            self.counted = true;
            self.counting = now;
        }
        self.prefetch(cx);
    }

    pub(super) fn take(&mut self, data: Value, at: Instant, cx: &mut Context<Self>) {
        staging::goal_set(false);
        self.board = data;
        self.loaded_at = Some(at);
        // Everyone on the board as it came: the top 100, the ones around you further down, and you, by place.
        let mut seen: HashMap<i64, Row> = HashMap::new();
        for v in cm::list(&self.board, "rows").iter().chain(cm::list(&self.board, "around")).chain(self.board.get("me").filter(|m| m.is_object())) {
            let row = Row::from(v);
            seen.entry(row.pos).or_insert(row);
        }
        self.all = seen.into_values().collect();
        self.all.sort_by_key(|r| r.pos);
        self.shown = Shown::Ready;
        self.lay_out();
        self.fill_menus(cx);
        cx.notify();
    }

    /// Warms the week before the one shown, once, so stepping back is instant.
    pub(super) fn prefetch(&mut self, cx: &mut Context<Self>) {
        let prev = add_days(&self.active_week(), -7);
        if self.by_all || prev < self.bounds().0 {
            return;
        }
        let q = BoardQuery { all_time: false, friends: self.friends(), week: Some(prev) };
        let key = self.key_of(&q);
        if cx.default_global::<Kept>().boards.contains_key(&key) || !self.prefetching.insert(key.clone()) {
            return;
        }
        let ask = self.ask(q, cx);
        cx.spawn(async move |this, cx| {
            let got = ask.await;
            let _ = this.update(cx, |this, cx| {
                this.prefetching.remove(&key);
                if let Ok(data) = got {
                    cx.default_global::<Kept>().boards.insert(key, (Instant::now(), data));
                }
            });
        })
        .detach();
    }

    /// This week's board refreshes every minute while the page is in front; one that comes back after longer at once.
    pub(super) fn keep_fresh(&mut self, cx: &mut Context<Self>) {
        if !self.is_live_week() || !Self::in_front(cx) {
            self.timer = None;
            return;
        }
        if self.timer.is_some() || matches!(self.shown, Shown::Loading) {
            return;
        }
        let left = REFRESH.saturating_sub(self.loaded_at.map_or(REFRESH, |at| at.elapsed()));
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left).await;
            let _ = this.update(cx, |this, cx| {
                this.timer = None;
                if this.is_live_week() && Self::in_front(cx) {
                    // The answer draws the page, which arms this again.
                    this.loaded_at = Some(Instant::now());
                    this.load(true, false, cx);
                    this.keep_fresh(cx);
                }
            });
        }));
    }

    /// Something on the page moves right now.
    pub(super) fn moving(&self) -> bool {
        since(self.entered) < 0.8 || since(self.grown) < 0.8 || since(self.counting) < 0.7 || since(self.ticked) < 0.3 || since(self.slide.as_ref().map(|s| s.0)) < 0.32 || since(self.goal) < 1.4 || since(self.slid.map(|s| s.1)) < 0.3
    }
}
