//! What is left of every AI's limits: a column for each, its 5 hours over its week; Claude's open the accounts.

use super::*;
use orbiterm_ui::hand;
use orbiterm_ui::shape::Hand;

/// How big an account's round initial is, in em (`.ac`).
const CHIP: f32 = 0.78 * 0.86 * 1.34;

/// The windows: their key, their short name and their long one.
const ROWS: [(&str, &str, &str); 2] = [("fiveHour", "app.limit.5h.short", "app.limit.5h.long"), ("week", "app.limit.week.short", "app.limit.week.long")];

/// A line of `line-height: 1.12` in text `k` em big. WebKit drops the part of a pixel, whatever the text size.
pub(super) fn line(k: f32, width: Pixels) -> Pixels {
    let high = ui::scope::em_size(width) * (k * 1.12);
    if cfg!(target_os = "macos") { high.floor() } else { high }
}

fn named(a: &Value) -> bool {
    a["accounts"].as_array().is_some_and(|l| !l.is_empty())
}

/// How tall the three lines are, 2 px apart.
pub(super) fn height(all: &[Value], width: Pixels) -> Pixels {
    let name = line(0.78, width);
    let name = if all.iter().any(named) { name.max(ui::scope::em_size(width) * CHIP) } else { name };
    name + line(0.94, width) * 2.0 + cpx(4.0)
}

/// What is left of a limit, in %. A passed reset voids the number: nothing until the AI reports again.
fn left(w: &Value) -> Option<f64> {
    let pct = w["pct"].as_f64()?;
    let passed = w["resetsAt"].as_f64().is_some_and(|at| at > 0.0 && at <= now_ms());
    (!passed).then(|| 100.0 - pct.clamp(0.0, 100.0))
}

fn reset_of(w: &Value) -> Option<f64> {
    w["resetsAt"].as_f64().filter(|at| *at > 0.0)
}

/// When a limit is full again: today by the hour, else by the weekday. A monthly one says its date.
fn reset(at: f64, monthly: bool, full: bool) -> String {
    if monthly {
        fmt::date(at).to_lowercase()
    } else if at - now_ms() < 20.0 * 3_600_000.0 {
        fmt::hour(at)
    } else if full {
        format!("{} {}", fmt::weekday(at).to_lowercase(), fmt::hour(at))
    } else {
        fmt::weekday(at).to_lowercase()
    }
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_owned()
}

/// What a column's tooltip says: the AI, each window with its reset, the accounts.
fn tip(a: &Value) -> String {
    let group = text(a, "group");
    let mut tip = vec![if group.is_empty() { text(a, "tool") } else { format!("{} · {group}", text(a, "tool")) }];
    for (key, _, long) in ROWS {
        let long = a["labels"][key].as_str().map_or_else(|| t(long), str::to_owned);
        tip.push(if a["windows"].as_array().is_some_and(|w| !w.iter().any(|k| k == key)) {
            tp("app.limit.none", &[("long", &long)])
        } else if a[key].is_null() {
            tp("app.limit.nodata", &[("long", &long)])
        } else if let Some(left) = left(&a[key]) {
            tp("app.limit.left", &[("long", &long), ("pct", &format!("{left:.0}")), ("when", &reset_of(&a[key]).map(|at| reset(at, a["monthly"] == true, true)).unwrap_or_default())])
        } else {
            tp("app.limit.waiting", &[("long", &long), ("tool", &text(a, "tool"))])
        });
    }
    if let Some(at) = a["at"].as_f64().filter(|at| *at > 0.0) {
        tip.push(tp("app.limit.asOf", &[("time", &fmt::hour(at))]));
    }
    for x in a["accounts"].as_array().into_iter().flatten() {
        let plan = x["plan"].as_str().filter(|p| !p.is_empty()).map(|p| tp("accounts.plan", &[("plan", p)]));
        tip.push([text(x, "label"), text(x, "email"), plan.unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "));
    }
    tip.join("\n")
}

fn head(text: String, color: &str, high: Pixels) -> Div {
    ui::shape::spaced(&text, 0.04).flex().items_center().h(high).text_color(c(color)).text_size(em(0.78))
}

/// The name over a column. Claude with several accounts or a named one: their initials in the accounts' colours, and the labels.
fn name(a: &Value, high: Pixels) -> Div {
    let list = a["accounts"].as_array().filter(|l| !l.is_empty() && a["tool"] == "Claude Code");
    let Some(list) = list else {
        let text = format!("{}{}", text(a, "name"), if a["monthly"] == true { t("app.limit.monthly") } else { String::new() });
        return head(text, "txt2", high);
    };
    const SIZE: f32 = 0.78;
    let label = list.iter().map(|x| text(x, "label").to_lowercase()).collect::<Vec<_>>().join(" · ");
    let chip = |x: &Value| {
        let rgb: Vec<f32> = x["hue"].as_str().unwrap_or("255, 176, 87").split(',').filter_map(|v| v.trim().parse().ok()).collect();
        let part = |i: usize, usual: f32| rgb.get(i).copied().unwrap_or(usual) / 255.0;
        let color = Rgba { r: part(0, 255.0), g: part(1, 176.0), b: part(2, 87.0), a: 1.0 };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(em(CHIP))
            .rounded_full()
            .map(|d| if hand::own() { d.border_1().border_color(color).text_color(color) } else { d.bg(color).text_color(c("ink")) })
            .font_family(ui::shape::sans())
            .text_size(em(SIZE * 0.86))
            .font_weight(FontWeight::EXTRA_BOLD)
            .line_height(relative(1.0))
            .when(!hand::own(), |d| d.shadow(vec![BoxShadow::new(cpx(0.0), cpx(0.0), black().opacity(0.35)).spread_radius(cpx(1.0))]))
            .child(text(x, "initial"))
    };
    div()
        .flex()
        .items_center()
        .gap(em(SIZE * 0.35))
        .h(high)
        .text_size(em(SIZE))
        .child(ui::shape::spaced("claude", 0.04).text_color(c("dim")))
        .children(list.iter().map(chip))
        .child(ui::shape::spaced_line(&label, 0.04).max_w(em(SIZE * 7.5)).text_color(c("txt2")))
}

/// One limit: how much is left as a bar and in %, and when it is full again once less than half is left.
fn cell(w: &Value, monthly: bool, high: Pixels) -> Div {
    const SIZE: f32 = 0.94;
    let left = left(w);
    let color = c(match left {
        None => "dim",
        Some(l) if l >= 50.0 => "green",
        Some(l) if l >= 20.0 => "amber",
        _ => "red",
    });
    let bar = div().flex_none().w(cpx(24.0)).h(cpx(match ui::shape::hand() {
        Hand::Usual => 4.0,
        Hand::Characters => 8.0,
        Hand::Blocks => 6.0,
    }));
    let own = left.and_then(|l| hand::bar(l as f32 / 100.0, color, hand::Rail(3.0, 4.0)));
    let number = match left {
        // `.limits .hot b`: a 10 px red glow.
        Some(l) if l < 20.0 => div().flex().justify_end().child(ui::glow::glow(fmt::percent(l / 100.0, 0), 10.0, ca("red", 0.5))).into_any_element(),
        _ => left.map_or_else(|| "—".into(), |l| fmt::percent(l / 100.0, 0)).into_any_element(),
    };
    let when = reset_of(w).filter(|_| left.is_some_and(|l| l < 50.0)).map(|at| format!("↻{}", reset(at, monthly, false)));
    div()
        .flex()
        .items_center()
        .gap(cpx(5.0))
        .h(high)
        .text_size(em(SIZE))
        .text_color(color)
        .whitespace_nowrap()
        .child(bar.map(|d| if own.is_some() { d.children(own) } else { d.when_some(left, |d, l| d.bg(ca("dim2", 0.9)).child(div().h_full().w(relative(l as f32 / 100.0)).bg(color))) }))
        .child(div().flex_none().w(em(2.3 * SIZE)).text_right().font_weight(FontWeight::BOLD).child(number))
        // The gap before it stays without it: a column of the grid.
        .child(div().text_size(em(0.84 * SIZE)).opacity(0.85).children(when))
}

impl TopBar {
    pub(super) fn limits(&self, width: Pixels, cx: &mut Context<Self>) -> Option<Div> {
        let state = self.hub.read(cx).state.clone()?;
        let all = &state.limits_by_ai;
        if all.is_empty() {
            return None;
        }
        let row = line(0.94, width);
        let top = height(all, width) - row * 2.0 - cpx(4.0);
        let column = |(i, a): (usize, &Value)| {
            // The accessible name says whose column it is (the initials alone read as letters).
            let whose = named(a).then(|| tp("accounts.limits.ariaNamed", &[("names", &a["accounts"].as_array().into_iter().flatten().map(|x| text(x, "label")).collect::<Vec<_>>().join(", "))]));
            let cells = ROWS.map(|(key, ..)| cell(&a[key], a["monthly"] == true, row));
            div().id(("limit", i)).flex().flex_col().flex_none().gap(cpx(2.0)).tooltip(ui::tip(tip(a))).when_some(whose, |d, name| d.aria_label(name)).child(name(a, top)).children(cells)
        };
        let (claude, others): (Vec<_>, Vec<_>) = all.iter().enumerate().partition(|(_, a)| a["tool"] == "Claude Code");
        let several = claude.len() > 1;
        let claude: Vec<_> = claude.into_iter().map(column).collect();
        let labels = ROWS.map(|(_, short, _)| head(t(short), "dim", row));
        Some(
            div()
                .flex()
                .flex_none()
                .gap(cpx(10.0))
                .child(div().flex().flex_col().gap(cpx(2.0)).child(head(String::new(), "dim", top)).children(labels))
                // `.gap-after`: several Claude accounts stand a little apart from the other AIs.
                .when(!claude.is_empty(), |d| d.child(self.claude(claude, cx).when(several, |d| d.mr(cpx(8.0)))))
                .children(others.into_iter().map(column)),
        )
    }

    /// Claude's columns: a click opens the accounts under them, and a ring stands round them meanwhile (`.lim-ring`).
    fn claude(&self, columns: Vec<Stateful<Div>>, cx: &mut Context<Self>) -> Stateful<Div> {
        let place = self.columns.clone();
        div()
            .id("limits")
            .relative()
            .flex()
            .gap(cpx(10.0))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                if this.accounts.take().is_none() {
                    let view = orbiterm_ui_settings::accounts_popover(window, cx);
                    let closed = cx.subscribe(&view, |this, _, _: &DismissEvent, cx| {
                        this.accounts = None;
                        cx.notify();
                    });
                    this.accounts = Some((view, closed));
                }
                cx.notify();
            }))
            .child(self.columns.mark())
            .when(self.accounts.is_some(), |d| {
                d.child(div().absolute().top(cpx(-3.0)).bottom(cpx(-3.0)).left(cpx(-5.0)).right(cpx(-5.0)).rounded(cpx(6.0)).border_1().border_color(orbiterm_ui::hand::rim(0.6)).bg(orbiterm_ui::hand::wash(0.08)))
            })
            .children(columns)
            .when_some(self.accounts.as_ref(), |d, (view, _)| {
                let out = cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    // A press on the columns closes it by itself.
                    if !place.bounds().contains(&ev.position) {
                        this.accounts = None;
                        cx.notify();
                    }
                });
                let hung = anchored().snap_to_window_with_margin(cpx(8.0)).child(div().occlude().on_mouse_down_out(out).child(view.clone()));
                d.child(div().absolute().left_0().bottom(cpx(-8.0)).size_0().child(deferred(hung).with_priority(2)))
            })
    }
}
