//! The spend ledger panel: today, the older ranges, and their rows.
use super::*;

pub(super) fn big(usd: f64) -> Div {
    div().text_color(c("amber")).text_size(em(2.3)).line_height(relative(1.05)).font_weight(FontWeight::BOLD).child(ui::glow::glow(fmt::usd(usd), 18.0, ca("amber", 0.35)))
}

pub(super) fn small(text: String) -> Div {
    div().text_color(c("dim")).text_size(em(0.86)).child(text)
}

pub(super) fn kv_line() -> Div {
    div().flex().flex_wrap().gap_x(cpx(12.0)).mt(cpx(4.0)).text_size(em(0.9)).text_color(c("dim"))
}

pub(super) fn model_tip(calls: i64, out: i64) -> String {
    tp("app.spend.modelTip", &[("calls", &calls.to_string()), ("out", &fmt::tokens(out as f64))])
}

pub(super) fn spend_row(name: Div, middle: String, cost: String, priced: bool) -> Div {
    div()
        .flex()
        .gap(cpx(8.0))
        .text_size(em(0.9))
        .text_color(c("dim"))
        .child(name.flex_1())
        .child(div().flex_none().child(middle))
        .child(if priced {
            div().flex_none().text_color(c("accent-soft")).child(cost).into_any_element()
        } else {
            div().id(SharedString::from(cost.clone())).flex_none().tooltip(ui::tip(t("app.spend.noPriceTip"))).child(cost).into_any_element()
        })
}

/// Each model with its amount, its share and what its tooltip says; the rest are counted, and named in a tooltip.
pub(super) fn models_line(models: impl Iterator<Item = (String, String, Option<String>, String)>, more: Vec<String>) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap_x(cpx(10.0))
        .mt(cpx(4.0))
        .pt(cpx(3.0))
        .border_t_1()
        .border_dashed()
        .border_color(ui::hair())
        .text_size(em(0.9))
        .text_color(c("dim"))
        .child(div().text_color(c("accent-soft")).child(t("app.spend.models")))
        .children(models.map(|(name, amount, share, tip)| {
            div().id(SharedString::from(name.clone())).flex().gap(cpx(4.0)).tooltip(ui::tip(tip)).child(div().text_color(c("txt")).font_weight(FontWeight::BOLD).child(name)).child(amount).children(share)
        }))
        .when(!more.is_empty(), |d| d.child(div().id("more").tooltip(ui::tip(more.join(" \u{b7} "))).child(tp("app.spend.more", &[("n", &more.len().to_string())]))))
}

/// A result's few words (200, exit 1) stay in streamer mode; anything longer, an error with a path in it, is made up too.
pub(super) fn made_meta(m: &str) -> String {
    let short = m.chars().count() <= 16 && m.chars().all(|c| c.is_alphanumeric() || " .:%()#-_".contains(c));
    if short { m.to_owned() } else { shown("meta", m) }
}

impl Home {
    pub(super) fn spend(&mut self, s: &StateView, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let tabs = div().flex().flex_none().items_center().gap(cpx(1.0)).pr(cpx(4.0)).children(RANGES.into_iter().enumerate().map(|(i, r)| {
            let on = self.range == r;
            div()
                .id(("range", i))
                .px(cpx(5.0))
                .h(cpx(15.0))
                .text_size(em(0.9))
                .line_height(cpx(15.0))
                .cursor_pointer()
                .map(|d| if on { d.bg(ca("accent", 0.25)).text_color(c("hi")) } else { d.text_color(shape::meta_color().unwrap_or_else(|| c("dim"))).opacity(0.6).hover(|s| s.opacity(1.0)) })
                .relative()
                .children(crate::companion::mark(format!("spend:{r}")))
                .child(t(&format!("app.spend.tab.{r}")))
                .when(r != "today", |d| d.tooltip(ui::tip(t(&format!("app.spend.tab.{r}.title")))))
                .on_click(cx.listener(move |this, _, _, cx| this.pick_range(r, cx)))
        }));
        let body = if self.range == "today" { self.spend_today(s, cx) } else { self.spend_before(s, cx) };
        (tabs.into_any_element(), list("spend").child(body).into_any_element())
    }

    pub(super) fn spend_today(&self, s: &StateView, cx: &App) -> Div {
        let cleared = self.cleared("p-spend", cx);
        let base = cleared.clone().unwrap_or_default();
        let spark = since_spark(s.cost_spark.clone(), cleared.as_ref().map(|c| c.at));
        let cost = (s.totals.cost - base.cost).max(0.0);
        // The burn is the last 15 minutes', without what came before the clearing.
        let burn = if cleared.is_some() { spark.iter().rev().take(15).sum::<f64>() * 4.0 } else { s.totals.cost_per_hour };
        let mut models: Vec<ModelView> = s.by_model.clone();
        if cleared.is_some() {
            for m in &mut models {
                let (calls, out, cost) = base.models.get(&m.model).copied().unwrap_or_default();
                (m.calls, m.tok.out, m.cost) = ((m.calls - calls).max(0), (m.tok.out - out).max(0), (m.cost - cost).max(0.0));
            }
            models.retain(|m| m.calls > 0);
            models.sort_by(|a, b| b.cost.total_cmp(&a.cost));
        }
        let tok = |now: i64, was: i64| fmt::tokens((now - was).max(0) as f64);
        let when = cleared.as_ref().map_or_else(|| t("app.spend.today"), |c| since(c.at));
        let sub = tp("app.spend.sub.today", &[("when", &when), ("out", &tok(s.totals.tok.out, base.out)), ("cr", &tok(s.totals.tok.cr, base.cr)), ("cw", &tok(s.totals.tok.cw, base.cw))]);

        // A row for each AI, always in the same order.
        let mut ais: Vec<(String, i64, i64, f64, bool)> = Vec::new();
        for m in &models {
            let tool = if !m.tool.is_empty() { m.tool.clone() } else if m.priced { "Claude Code".into() } else { "other".into() };
            match ais.iter_mut().find(|a| a.0 == tool) {
                Some(a) => *a = (tool, a.1 + m.calls, a.2 + m.tok.out, a.3 + m.cost, a.4 || m.priced),
                None => ais.push((tool, m.calls, m.tok.out, m.cost, m.priced)),
            }
        }
        ais.sort_by_key(|a| (AI_ORDER.iter().position(|o| *o == a.0).unwrap_or(AI_ORDER.len()), a.0.clone()));
        let rows = ais.into_iter().map(|(tool, calls, out, cost, priced)| {
            let name = if tool == "Claude Code" { "claude".into() } else { tool.to_lowercase() };
            spend_row(
                {
                    // "claude · 13,000 calls" gives way as one line.
                    let line = format!("{name} · {}", tp("app.spend.calls", &[("count", &calls.to_string())]));
                    let bold = HighlightStyle { color: Some(c("txt")), font_weight: Some(FontWeight::BOLD), ..Default::default() };
                    one_line("").child(StyledText::new(line).with_highlights([(0..name.len(), bold)]))
                },
                tp("app.spend.out", &[("n", &fmt::tokens(out as f64))]),
                if priced { fmt::usd(cost) } else { t("app.spend.noPrice") },
                priced,
            )
        });
        let total: f64 = models.iter().map(|m| m.cost).sum::<f64>().max(1e-9);
        let amount = |m: &ModelView| if m.cost > 0.0 { fmt::usd(m.cost) } else { tp("app.spend.out", &[("n", &fmt::tokens(m.tok.out as f64))]) };
        let line = (!models.is_empty()).then(|| {
            models_line(
                models.iter().take(4).map(|m| (m.model.clone(), amount(m), (m.cost > 0.0).then(|| fmt::percent(m.cost / total, 0)), model_tip(m.calls, m.tok.out))),
                models.iter().skip(4).map(|m| format!("{} {}", m.model, amount(m))).collect(),
            )
        });
        let kv = |key: &str, value: String, color: &str| {
            div().flex().gap(cpx(4.0)).child(t(key)).child(div().text_color(c(color)).font_weight(FontWeight::BOLD).child(value))
        };
        div()
            .child(big(cost))
            .child(small(sub))
            .child(div().h(cpx(34.0)).mt(cpx(6.0)).child(chart::area(spark, c("amber"))))
            .child(div().mt(cpx(4.0)).children(rows))
            .children(line)
            .child(
                kv_line()
                    .child(kv("app.spend.k.saved", fmt::usd((s.totals.saved - base.saved).max(0.0)), "green"))
                    .child(kv("app.spend.k.burn", tp("app.perHour", &[("usd", &fmt::usd(burn))]), "txt"))
                    .child(kv("app.spend.k.sub", fmt::percent(s.totals.agent_share, 0), "txt"))
                    .child(kv("app.spend.k.avgTurn", fmt::duration(s.totals.avg_turn), "txt")),
            )
    }

    /// The days, weeks or months before, by project.
    pub(super) fn spend_before(&mut self, s: &StateView, cx: &mut Context<Self>) -> Div {
        // Cleared, for a stream or what nobody else should see: the days before it don't show either.
        if let Some(c) = self.cleared("p-spend", cx) {
            return div().child(big((s.totals.cost - c.cost).max(0.0))).child(small(tp("app.spend.hidden", &[("since", &since(c.at))])));
        }
        self.ask_history(cx);
        let span = t(&format!("app.spend.span.{}", self.range));
        let Some(h) = self.history.as_ref().filter(|h| h["totals"].is_array()) else {
            return div().child(big(0.0)).child(small(tp("app.spend.loading", &[("span", &span)])));
        };
        let numbers = |v: &Value| -> Vec<f64> { v.as_array().into_iter().flatten().filter_map(Value::as_f64).collect() };
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let (totals, total) = (numbers(&h["totals"]), h["total"].as_f64().unwrap_or(0.0));
        let starts: Vec<String> = h["starts"].as_array().into_iter().flatten().map(text).collect();
        let unit = text(&h["unit"]);
        let reading = h["reading"] == true;
        // A month without its year, except January and where there is room for it.
        let label = |key: &str, full: bool| {
            let date = chrono::NaiveDate::parse_from_str(&if key.len() == 7 { format!("{key}-01") } else { key.to_owned() }, "%Y-%m-%d");
            let Ok(d) = date else { return key.to_owned() };
            match unit.as_str() {
                "month" if full || chrono::Datelike::month(&d) == 1 => format!("{} {}", fmt::month(d), d.format("%Y")),
                "month" => fmt::month(d).to_string(),
                "week" => tp("app.spend.weekOf", &[("date", &fmt::day(d))]),
                _ => fmt::day(d),
            }
        };
        // The average over the bars since the history starts, not over the empty ones before it.
        let since_day = h["since"].as_str();
        let first = since_day.and_then(|d| starts.iter().rposition(|s| s.as_str() <= d)).unwrap_or(0);
        let each = total / (starts.len() - first).max(1) as f64;
        let unit_name = t(match unit.as_str() {
            "week" => "app.unit.week",
            "month" => "app.unit.month",
            _ => "app.unit.day",
        });
        let empty = Vec::new();
        let projects = h["projects"].as_array().unwrap_or(&empty);
        let color = |i: usize, p: &Value| if p["id"] == "*" { c("dim2") } else { c(["hue0", "hue1", "hue2", "hue3", "hue4", "hue5", "hue6", "hue7", "hue8", "hue9"][i % 10]) };
        let parts = projects.iter().enumerate().map(|(i, p)| (color(i, p), numbers(&p["series"]))).collect();
        let rows = projects.iter().enumerate().map(|(i, p)| {
            let (path, own) = (text(&p["path"]), p["id"] != "*");
            let (name, path) = if streamer::on() && own { (streamer::project(&path), streamer::folder(&path)) } else { (text(&p["label"]), path) };
            let model = text(&p["model"]);
            spend_row(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap(cpx(5.0))
                    .child(div().flex_none().size(cpx(7.0)).bg(color(i, p)))
                    .child(one_line(name).text_color(c("txt")).font_weight(FontWeight::BOLD))
                    .when(!model.is_empty(), |d| d.child(one_line(format!("· {model}")))),
                fmt::percent(p["share"].as_f64().unwrap_or(0.0), 0),
                fmt::usd(p["cost"].as_f64().unwrap_or(0.0)),
                true,
            )
            .id(("project", i))
            .when(!path.is_empty(), |d| d.tooltip(ui::tip(path)))
        });
        let models = h["models"].as_array().unwrap_or(&empty);
        let line = (!models.is_empty()).then(|| {
            models_line(
                models.iter().take(3).map(|m| {
                    let cost = m["cost"].as_f64().unwrap_or(0.0);
                    (text(&m["model"]), if cost > 0.0 { fmt::usd(cost) } else { t("app.spend.noPrice") }, (cost > 0.0).then(|| fmt::percent(m["share"].as_f64().unwrap_or(0.0), 0)), model_tip(m["calls"].as_i64().unwrap_or(0), m["out"].as_i64().unwrap_or(0)))
                }),
                models.iter().skip(3).map(|m| format!("{} {}", text(&m["model"]), fmt::usd(m["cost"].as_f64().unwrap_or(0.0)))).collect(),
            )
        });
        // Over the bars, each tells its date and its total.
        let tips: Vec<_> = starts
            .iter()
            .zip(&totals)
            .enumerate()
            .map(|(i, (key, v))| div().id(("bar", i)).flex_1().h_full().tooltip(ui::tip(format!("{} \u{b7} {}", label(key, true), fmt::usd(*v)))))
            .collect();
        let top = totals.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(i, v)| (i, *v));
        let bold = |s: String| div().text_color(c("txt")).font_weight(FontWeight::BOLD).child(s);
        div()
            .child(big(total))
            .child(small(tp("app.spend.sub.hist", &[("span", &span), ("avg", &fmt::usd(each)), ("unit", &unit_name)])))
            .child(div().relative().h(cpx(34.0)).mt(cpx(2.0)).child(chart::stacked(parts, &totals)).child(div().absolute().inset_0().flex().children(tips)))
            .child(
                div()
                    .mt(cpx(4.0))
                    .when(projects.is_empty(), |d| d.child(div().text_color(c("dim")).child(t(if reading { "app.spend.reading" } else { "app.spend.none" }))))
                    .children(rows),
            )
            .children(line)
            .child(
                kv_line()
                    .when_some(top.filter(|_| total > 0.0), |d, (i, v)| {
                        d.child(div().flex().gap(cpx(4.0)).child(t("app.spend.k.busiest")).child(bold(label(&starts[i], false))).child(fmt::usd(v)))
                    })
                    .when_some(since_day.and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()), |d, day| {
                        d.child(div().flex().gap(cpx(4.0)).child(t("app.spend.k.since")).child(bold(fmt::day(day))))
                    })
                    .when(reading, |d| d.child(t("app.spend.reading2"))),
            )
    }
}
