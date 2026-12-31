//! The last weeks in bars, a bar for each day (profile-stats.js `weeks`).

use super::*;

struct Weeks {
    start: String,
    joined: String,
    secs: Vec<Option<i64>>,
    /// Today's place among `secs`.
    today_at: i64,
    /// The first week drawn.
    first: usize,
    /// What the highest bar stands for.
    max: i64,
    /// Days a week.
    goal: i64,
    /// Whether every bar has room for its number, and for its flame.
    room: bool,
    flames: bool,
    rc: Hsla,
}

/// The title of the part and the bars with the records under them.
pub(super) fn drawn(hours: &Hours, data: &Value) -> (String, Div) {
    let (w, wide) = (Weeks::read(hours, data), hours.wide());
    let shown = w.secs.get(w.first * 7..).unwrap_or_default();
    let line = |s: &i64| div().absolute().right_0().bottom(u(w.high(*s) - 7.0)).text_color(c("txt3")).text_size(u(11.0)).line_height(u(14.0)).font_features(common::tabular()).child(tp("xp.dur.h", &[("h", &(s / H).to_string())]));
    let axis = div().relative().w(u(24.0)).flex_none().h(u(124.0)).children(w.lines().iter().map(line));
    let plot = div().flex().flex_1().min_w_0().gap(u(if wide <= 650.0 { 8.0 } else { 16.0 })).children((w.first..WEEKS).map(|i| w.week(i)));
    let title = if WEEKS - w.first == 1 { t("profile.thisWeek") } else { tp("profile.stats.lastWeeks", &[("n", &(WEEKS - w.first).to_string())]) };
    (title, div().child(div().flex().gap(u(8.0)).child(axis).child(plot)).child(records(shown, data, hours.is_self)))
}

impl Weeks {
    fn read(hours: &Hours, data: &Value) -> Weeks {
        let d = &data["days"];
        let (start, end) = (s(d, "start"), s(d, "end"));
        let mut secs: Vec<Option<i64>> = list(d, "seconds").iter().map(|v| v.as_f64().map(|f| f as i64)).collect();
        let today_at = match (day_ms(&start), day_ms(&end)) {
            (Some(a), Some(b)) => (b - a).num_days(),
            _ => 0,
        };
        // Your own today follows your XP between two loads.
        if hours.is_self && end == chrono::Local::now().format("%Y-%m-%d").to_string() && let Some(day) = usize::try_from(today_at).ok().and_then(|i| secs.get_mut(i)) {
            *day = Some(day.unwrap_or(0).max(hours.x.map_or(0, |x| int(x, "today"))));
        }
        let goal = hours.x.map(|x| int(x, "goal")).filter(|g| *g > 0).unwrap_or(3);
        let mut w = Weeks { start, joined: s(data, "joined"), secs, today_at, first: 0, max: 0, goal, room: false, flames: false, rc: hours.rc };
        w.first = w.first_drawn();
        w.max = w.secs.get(w.first * 7..).unwrap_or_default().iter().flatten().copied().max().unwrap_or(0).max(4 * H);
        // The numbers over today and each week's top day only, once the days are too narrow for one on every bar.
        let (wide, count) = (hours.wide(), WEEKS - w.first);
        w.room = wide > match count {
            5 => 1050.0,
            4 => 850.0,
            3 => 650.0,
            2 => 455.0,
            _ => 0.0,
        };
        w.flames = wide > 455.0 || count < 4;
        w
    }

    /// One without work that is before they joined, or the one they joined in, isn't drawn.
    fn first_drawn(&self) -> usize {
        let mut first = 0;
        while first < WEEKS - 1 {
            let week = self.secs.iter().skip(first * 7).take(7);
            let worked = week.clone().any(|v| v.unwrap_or(0) > 0);
            let before = week.enumerate().any(|(i, v)| v.is_none() && (first * 7 + i) as i64 <= self.today_at) || self.joined_in(&add_days(&self.start, first as i64 * 7));
            if worked || !before {
                break;
            }
            first += 1;
        }
        first
    }

    fn joined_in(&self, monday: &str) -> bool {
        !self.joined.is_empty() && self.joined.as_str() >= monday && self.joined <= add_days(monday, 6)
    }

    /// The height of a bar, in css pixels.
    fn high(&self, sec: i64) -> f32 {
        (sec as f32 / self.max as f32 * 96.0).round()
    }

    /// The hours with a line of their own.
    fn lines(&self) -> Vec<i64> {
        [4 * H, 8 * H].into_iter().filter(|s| *s <= self.max).collect()
    }

    fn is_today(&self, w: usize, i: usize) -> bool {
        (w * 7 + i) as i64 == self.today_at
    }

    fn week(&self, w: usize) -> Stateful<Div> {
        let monday = add_days(&self.start, w as i64 * 7);
        let at = |i: usize| (w * 7 + i) as i64;
        let week: Vec<Option<i64>> = (0..7).map(|i| self.secs.get(w * 7 + i).copied().flatten()).collect();
        // Days before they joined have nothing, not even the baseline.
        let pre = (0..7).find(|i| week[*i].is_some() || at(*i) >= self.today_at).unwrap_or(7);
        let rules = (pre < 7).then(|| {
            let left = relative(pre as f32 / 7.0);
            let rule = move |bottom: f32| div().absolute().right_0().left(left).bottom(u(bottom));
            div()
                .absolute()
                .inset_0()
                .children(self.lines().iter().map(|s| rule(self.high(*s)).map(|d| if hand::own() { d.child(hand::dashes()) } else { d.h(px(1.0)).child(dashes(ca("accent", 0.24))) })))
                .child(rule(0.0).h(px(1.0)).bg(if hand::own() { orbiterm_ui::line() } else { self.rc.opacity(0.35) }))
        });
        let letters = div().flex().gap(u(4.0)).mt(u(4.0)).text_size(u(11.0)).line_height(u(14.0)).children((0..7).map(|i| {
            let today = self.is_today(w, i);
            div().flex_1().min_w_0().flex().justify_center().text_color(if today { hand::heading(c("hi")) } else { c("txt3") }).when(today, |d| d.font_weight(FontWeight::BOLD)).child(letter(i))
        }));
        let now = div().flex().gap(u(4.0)).h(u(14.0)).text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD).text_size(u(10.0)).line_height(u(14.0)).children((0..7).map(|i| div().flex_1().min_w_0().flex().justify_center().whitespace_nowrap().when(self.is_today(w, i), |d| d.child(t("xp.today")))));
        let (name, sum) = self.words(w, &monday, &week);
        let words = div()
            .flex()
            .flex_col()
            .mt(u(2.0))
            .pl(u(4.0))
            .text_size(u(12.0))
            .line_height(u(16.0))
            .child(orbiterm_ui::one_line(name).text_color(c("txt2")).font_weight(FontWeight::SEMIBOLD))
            // The two themes' letters are wider: without room they go on in a second line.
            .child(div().map(|d| if hand::own() { d.min_h(u(16.0)) } else { d.h(u(16.0)).overflow_hidden().whitespace_nowrap().text_ellipsis() }).font_features(common::tabular()).text_color(c("txt3")).child(common::rich_in(&sum, FontWeight::SEMIBOLD, c("txt2"))));
        let days = (0..7).map(|i| self.day(w, i, &week, pre, &add_days(&monday, i as i64)));
        div().id(("ps-wk", w)).flex().flex_col().flex_1().min_w_0().child(div().relative().flex().gap(u(4.0)).h(u(124.0)).children(rules).children(days)).child(letters).child(now).child(words)
    }

    /// One day's bar with its number and flame; a dot for one to come.
    fn day(&self, w: usize, i: usize, week: &[Option<i64>], pre: usize, date: &str) -> Stateful<Div> {
        let (today, name) = (self.is_today(w, i), dated(date));
        let at = w * 7 + i;
        let slot = div().id(at).relative().flex().flex_col().items_center().justify_end().flex_1().min_w_0().h_full();
        if at as i64 > self.today_at {
            return slot.child(div().size(u(3.0)).rounded_full().bg(c("txt3")).mb(u(-1.0))).tooltip(tip(format!("{name} · {}", t("profile.stats.future"))));
        }
        let Some(sec) = week[i] else {
            return slot.tooltip(tip(if i < pre { format!("{name} · {}", t("profile.stats.beforeJoining")) } else { name }));
        };
        let said = format!("{} · {}", if today { t("profile.stats.todayCap") } else { name }, if sec > 0 { dur(sec) } else { t("profile.stats.noTime") });
        let slot = slot.tooltip(tip(said));
        if sec <= 0 {
            return slot;
        }
        let numbered = self.room || today || Some(sec) == week.iter().flatten().copied().max();
        let flame = || div().id("five").flex_none().h(u(12.0)).aria_label(t("profile.stats.fiveHours")).map(|d| {
            if hand::own() { d.child(orbiterm_ui::picture(crate::flame::GLYPH).size(u(8.0)).text_color(c("warn"))) } else { d.child(svg().data(crate::flame::GLYPH.as_bytes()).w(u(9.0)).h(u(11.0)).text_color(c("accent-soft"))) }
        });
        let number = div().flex_none().mb(u(2.0)).text_size(u(11.0)).line_height(u(14.0)).font_features(common::tabular()).whitespace_nowrap().font_weight(if today { FontWeight::BOLD } else { FontWeight::MEDIUM }).text_color(c(if today { "hi" } else { "txt2" })).when(!numbered, |d| d.opacity(0.0)).child(bar_text(sec));
        let (rc, (a, b)) = (self.rc, if today { (1.0, 0.55) } else { (0.85, 0.35) });
        let bar = if hand::own() { div().flex_none().w_full().max_w(u(22.0)).h(u(self.high(sec).max(3.0))).child(hand::high_column(if today { rc } else { rc.opacity(0.75) })) } else { div()
            .flex_none()
            .w_full()
            .max_w(u(22.0))
            .h(u(self.high(sec).max(3.0)))
            .rounded_t(u(3.0))
            .bg(linear_gradient(180.0, linear_color_stop(rc.opacity(a), 0.0), linear_color_stop(rc.opacity(b), 1.0)))
            .when(today, |d| d.shadow(vec![BoxShadow { color: rc.opacity(0.5), offset: point(px(0.0), px(0.0)), blur_radius: px(8.0), spread_radius: px(0.0), inset: false }]))
        };
        slot.when(sec >= FIRE && (self.flames || numbered), |d| d.child(flame())).child(number).child(bar)
    }

    /// Under a week: its name, its hours and whether it reached the goal.
    fn words(&self, w: usize, monday: &str, week: &[Option<i64>]) -> (String, String) {
        let joined_here = self.joined_in(monday) && self.joined != monday;
        let name = if w == WEEKS - 1 { t("profile.stats.thisWeekLower") } else if joined_here { tp("profile.stats.joinedOn", &[("date", &short(&self.joined))]) } else { short(monday) };
        let total: i64 = week.iter().flatten().sum();
        let good = week.iter().flatten().filter(|s| **s >= GOOD_DAY).count() as i64;
        let sum = if week.iter().all(Option::is_none) {
            String::new()
        } else if good >= self.goal {
            format!("{} · <b>{}</b>", week_text(total), t("profile.stats.goalMark"))
        } else if joined_here {
            week_text(total)
        } else {
            format!("{} · {}", week_text(total), tp("profile.stats.ofDays", &[("n", &good.to_string()), ("goal", &self.goal.to_string())]))
        };
        (name, sum)
    }
}
