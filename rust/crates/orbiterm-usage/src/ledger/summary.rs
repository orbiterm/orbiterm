//! The dashboard's question: what was spent, on which project.
use super::*;

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Day,
    Week,
    Month,
}

struct Project {
    cost: f64,
    by_model: HashMap<String, f64>,
    series: Vec<f64>,
}

impl Ledger {
    /// The spend panel's history (web/app.js): the last 7 or 30 days, 12 weeks or 12 months up to today (today's figures
    /// live, `today`), by project: a project is a git repo (a chat in one of its folders or worktrees counts there), else
    /// the folder. The `top` projects that cost most, the rest as one. `range`: "7d", "30d", "12w" or "12m".
    pub fn summary(&self, range: &str, day0: f64, today: &Day, top: usize) -> Value {
        let today_date = date_of_ms(day0);
        let (unit, starts) = spans(range, today_date);
        let Some(&first) = starts.first() else { return json!({}) };
        let today_key = key_of_date(today_date);

        // Today's figures are the live ones; a day the transcripts haven't been read for yet is the engine's own count.
        let day_of = |k: &str| -> Option<&Day> {
            if k == today_key {
                Some(today)
            } else {
                self.book.days.get(k).or_else(|| self.provisional.get(k))
            }
        };

        let (projects, by_model, totals) = by_project(first, today_date, &starts, day_of);

        let total: f64 = totals.iter().sum();
        let round = |v: f64| (v * 10_000.0).round() / 10_000.0;
        let share = |c: f64| if total > 0.0 { c / total } else { 0.0 };
        let list = project_rows(projects, top, starts.len(), round, share);
        // Every model's total over the span, the costliest first (one without a list price costs 0 and says so).
        let mut model_totals: Vec<(&String, &Agg)> = by_model.iter().filter(|(_, a)| a.calls > 0).collect();
        model_totals.sort_by(|(_, x), (_, y)| if x.cost != y.cost { y.cost.total_cmp(&x.cost) } else { y.calls.cmp(&x.calls) });
        let models: Vec<Value> = model_totals
            .iter()
            .map(|(model, a)| json!({"model": model, "cost": round(a.cost), "share": share(a.cost), "calls": a.calls, "out": a.tok_out}))
            .collect();
        let spent = |d: &Day| d.values().any(|ms| ms.values().any(|a| a.cost > 0.0));
        let since = self
            .book
            .days
            .iter()
            .chain(self.provisional.iter().filter(|(k, _)| !self.book.days.contains_key(*k)))
            .filter(|(k, d)| k.as_str() != today_key && spent(d))
            .map(|(k, _)| k.clone())
            .chain(spent(today).then(|| today_key.clone()))
            .min();
        json!({
            "range": range,
            "unit": match unit { Unit::Day => "day", Unit::Month => "month", Unit::Week => "week" },
            "starts": starts.iter().map(|d| key_of_date(*d)).collect::<Vec<_>>(),
            "totals": totals.iter().map(|v| round(*v)).collect::<Vec<_>>(),
            "total": round(total),
            "projects": list, "models": models, "since": since, "reading": self.reading,
        })
    }
}

/// The first day of every bar, the oldest first, and what a bar is.
fn spans(range: &str, today: NaiveDate) -> (Unit, Vec<NaiveDate>) {
    let (unit, count) = match range {
        "7d" => (Unit::Day, 7),
        "12w" => (Unit::Week, 12),
        "12m" => (Unit::Month, 12),
        _ => (Unit::Day, 30),
    };
    let current = match unit {
        Unit::Day => today,
        Unit::Week => today - Duration::days(i64::from(today.weekday().num_days_from_monday())),
        Unit::Month => today.with_day(1).unwrap_or(today),
    };
    let back = |k: i32| -> NaiveDate {
        match unit {
            Unit::Day => current - Duration::days(i64::from(k)),
            Unit::Week => current - Duration::days(7 * i64::from(k)),
            Unit::Month => {
                let months = current.year() * 12 + current.month0() as i32 - k;
                NaiveDate::from_ymd_opt(months.div_euclid(12), months.rem_euclid(12) as u32 + 1, 1).unwrap_or(current)
            }
        }
    };
    (unit, (0..count).rev().map(back).collect())
}

/// Every project's figures, every model's, and each bar's total, from `first` to `today`.
fn by_project<'a>(first: NaiveDate, today: NaiveDate, starts: &[NaiveDate], day_of: impl Fn(&str) -> Option<&'a Day>) -> (HashMap<String, Project>, HashMap<String, Agg>, Vec<f64>) {
    let mut projects: HashMap<String, Project> = HashMap::new();
    let mut by_model: HashMap<String, Agg> = HashMap::new();
    let mut totals = vec![0.0; starts.len()];
    let mut roots: HashMap<String, String> = HashMap::new();
    let mut cased: HashMap<String, String> = HashMap::new();
    let (mut day, mut b) = (first, 0usize);
    while day <= today {
        while b + 1 < starts.len() && day >= starts[b + 1] {
            b += 1;
        }
        if let Some(models_by_cwd) = day_of(&key_of_date(day)) {
            for (cwd, models) in models_by_cwd {
                let root = roots
                    .entry(cwd.clone())
                    .or_insert_with(|| {
                        let root = repo_root(cwd);
                        // Windows takes a folder's name in any case: one project, under the name seen first.
                        if cfg!(windows) { cased.entry(root.to_lowercase()).or_insert(root).clone() } else { root }
                    })
                    .clone();
                let p = projects.entry(root).or_insert_with(|| Project { cost: 0.0, by_model: HashMap::new(), series: vec![0.0; starts.len()] });
                for (model, a) in models {
                    p.cost += a.cost;
                    *p.by_model.entry(model.clone()).or_default() += a.cost;
                    by_model.entry(model.clone()).or_default().add(a);
                    p.series[b] += a.cost;
                    totals[b] += a.cost;
                }
            }
        }
        let Some(next) = day.succ_opt() else { break };
        day = next;
    }
    (projects, by_model, totals)
}

/// The `top` projects that cost most, and the rest as one.
fn project_rows(projects: HashMap<String, Project>, top: usize, spans: usize, round: impl Fn(f64) -> f64, share: impl Fn(f64) -> f64) -> Vec<Value> {
    let mut ranked: Vec<(String, Project)> = projects.into_iter().filter(|(_, p)| p.cost > 0.0).collect();
    ranked.sort_by(|a, b| b.1.cost.total_cmp(&a.1.cost));
    let mut rest: Option<Project> = None;
    if ranked.len() > top + 1 {
        let mut other = Project { cost: 0.0, by_model: HashMap::new(), series: vec![0.0; spans] };
        for (_, p) in &ranked[top..] {
            other.cost += p.cost;
            for (i, v) in p.series.iter().enumerate() {
                other.series[i] += v;
            }
        }
        rest = Some(other);
        ranked.truncate(top);
    }
    let named: Vec<String> = ranked.iter().map(|(k, _)| k.clone()).filter(|k| !k.is_empty()).collect();
    let names = distinct_labels(&named, 1);
    let mut list: Vec<Value> = ranked
        .iter()
        .map(|(root, p)| {
            let label = if root.is_empty() {
                i18n::t("engine.ledger.unknownFolder")
            } else {
                names.get(root).cloned().unwrap_or_else(|| project_label(root))
            };
            let model = p
                .by_model
                .iter()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(m, _)| m.clone())
                .unwrap_or_default();
            json!({
                "id": root, "label": label, "path": tildify(root), "cost": round(p.cost), "share": share(p.cost),
                "model": model, "series": p.series.iter().map(|v| round(*v)).collect::<Vec<_>>(),
            })
        })
        .collect();
    if let Some(rest) = rest {
        list.push(json!({
            "id": "*", "label": i18n::t("engine.ledger.other"), "path": "", "cost": round(rest.cost), "share": share(rest.cost),
            "model": "", "series": rest.series.iter().map(|v| round(*v)).collect::<Vec<_>>(),
        }));
    }
    list
}
