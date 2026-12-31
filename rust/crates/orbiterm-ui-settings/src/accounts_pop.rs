//! The Claude accounts popover: each account with what it has left, to put under the top bar's limits. And how an account shows,
//! in Settings too.

use crate::kit::{self, sans, u};
use crate::icons as mine;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_ui::backdrop::{BackdropExt, MENU};
use orbiterm_ui::hand::{self, Looks, Pieces};
use orbiterm_ui::line::CssFont;
use orbiterm_ui::{c, ca, fmt, hair, icon, mono, scope, shape};
use serde_json::Value;
use std::time::Duration;

/// While it is open it follows the limits, which the chats' status lines write.
const AGAIN: Duration = Duration::from_secs(10);

/// "r, g, b" as a colour.
pub fn hue_color(hue: &str) -> Hsla {
    let n: Vec<u8> = hue.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    if let [r, g, b] = n[..] { rgb(u32::from_be_bytes([0, r, g, b])).into() } else { c("accent") }
}

/// An account's mark: its letter on its colour.
pub fn badge(a: &Value, size: f32, font: f32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(size))
        .rounded_full()
        .bg(hue_color(a["hue"].as_str().unwrap_or_default()))
        .text_color(c("ink"))
        .font_family(sans())
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_size(u(font))
        .shadow(vec![BoxShadow { color: black().opacity(0.35), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(1.0), inset: false }])
        .when(hand::own(), |d| d.shadow(Vec::new()).as_face(hue_color(a["hue"].as_str().unwrap_or_default())))
        .child(a["initial"].as_str().unwrap_or("?").to_owned())
}

/// Whether the "default" tag sits on this account: the one new terminals open with.
pub fn is_usual(a: &Value, all: &[Value]) -> bool {
    let is = |a: &Value, key: &str| a[key].as_bool() == Some(true);
    if all.iter().any(|x| is(x, "forNew")) { is(a, "forNew") } else { is(a, "isDefault") }
}

/// What is left of a window, in percent; None when it was never seen or has filled again since.
fn left(window: &Value) -> Option<f64> {
    if window["resetsAt"].as_f64().is_some_and(|at| at > 0.0 && at < now_ms()) {
        return None;
    }
    window["pct"].as_f64().map(|used| (100.0 - used).clamp(0.0, 100.0))
}

/// The limits of an account: accounts of one organization have one, the newest their status lines said.
pub fn limits_of<'a>(a: &'a Value, all: &'a [Value]) -> &'a Value {
    let org = a["orgId"].as_str().filter(|o| !o.is_empty());
    let at = |a: &Value| a["limits"]["at"].as_f64().unwrap_or(0.0);
    let same = all.iter().filter(|x| org.is_some() && x["orgId"].as_str() == org).max_by(|a, b| at(a).total_cmp(&at(b)));
    &same.unwrap_or(a)["limits"]
}

fn level(left: f64) -> Hsla {
    c(if left >= 50.0 { "green" } else if left >= 20.0 { "amber" } else { "red" })
}

fn percent(left: Option<f64>) -> String {
    left.map_or("\u{2014}".into(), |l| fmt::percent(l.round() / 100.0, 0))
}

/// "14:30", and with the day when it is far ("fri 18:00").
fn reset_at(at: f64) -> String {
    if at - now_ms() < 20.0 * 3_600_000.0 { fmt::hour(at) } else { format!("{} {}", crate::find::lower(fmt::weekday(at)), fmt::hour(at)) }
}

/// "5h 80% · week 60%", for a row in Settings.
pub fn limits_line(limits: &Value) -> Div {
    let (mut text, mut marks) = (String::new(), Vec::new());
    for (key, name) in [("fiveHour", "accounts.lim.5h"), ("week", "accounts.lim.week")] {
        let l = left(&limits[key]);
        text += &format!("{}{} ", if text.is_empty() { "" } else { " \u{b7} " }, t(name));
        let from = text.len();
        text += &percent(l);
        marks.push((from..text.len(), HighlightStyle::from(c(if l.is_some_and(|l| l < 20.0) { "red" } else { "green" }))));
    }
    div().flex_none().text_color(c("txt3")).font_family(mono()).text_size(u(12.0)).child(StyledText::new(text).with_highlights(marks))
}

pub struct AccountsPopover {
    focus: FocusHandle,
    data: Value,
    _follow: Task<()>,
    /// Esc closes it wherever the keys are: a click opens it without taking them.
    _esc: Subscription,
}

impl EventEmitter<DismissEvent> for AccountsPopover {}

impl AccountsPopover {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let follow = cx.spawn(async move |this, cx| {
            loop {
                let data = cx.background_executor().spawn(async { ClaudeAccounts::web_json() }).await;
                let open = this.update(cx, |p: &mut Self, cx| {
                    if p.data != data {
                        p.data = data;
                        cx.notify();
                    }
                });
                if open.is_err() {
                    return;
                }
                cx.background_executor().timer(AGAIN).await;
            }
        });
        let (pop, here) = (cx.weak_entity(), window.window_handle());
        let esc = cx.intercept_keystrokes(move |ev, window, cx| {
            if ev.keystroke.key == "escape" && window.window_handle() == here {
                cx.stop_propagation();
                let _ = pop.update(cx, |_, cx| cx.emit(DismissEvent));
            }
        });
        AccountsPopover { focus: cx.focus_handle(), data: Value::Null, _follow: follow, _esc: esc }
    }
}

impl Focusable for AccountsPopover {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// One window of a limit: its name, how much is left, when it fills again.
fn window_row(name: &'static str, window: &Value) -> Option<Div> {
    if window.is_null() {
        return None;
    }
    let l = left(window);
    let color = l.map_or(c("txt3"), level);
    let when = window["resetsAt"].as_f64().filter(|_| l.is_some()).map(reset_at);
    Some(div().child(
        div()
            .id(name)
            .aria_label(t(&format!("{name}.aria")))
            .flex()
            .items_center()
            .gap(u(8.0))
            .ml(u(30.0))
            .py(u(2.0))
            .css_font(mono(), 12.0)
            .child(div().flex_none().w(u(56.0)).text_color(c("dim")).child(t(name)))
            .child(div().flex_1().h(u(hand::either(5.0, 8.0))).rounded(u(3.0)).overflow_hidden().when(!hand::own(), |d| d.bg(ca("dim2", 0.9))).child(hand::bar(l.unwrap_or(0.0) as f32 / 100.0, color, hand::RAIL).unwrap_or_else(|| div().h_full().rounded_l(u(3.0)).w(relative(l.unwrap_or(0.0) as f32 / 100.0)).bg(color).into_any_element())))
            .child(div().flex_none().w(u(41.6)).flex().justify_end().text_color(color).font_weight(FontWeight::BOLD).child(percent(l)))
            .child(div().flex_none().w(u(102.4)).whitespace_nowrap().text_color(c("txt3")).css_font(mono(), 11.0).children(when.map(|w| tp(if l == Some(0.0) { "accounts.fillsAgain" } else { "accounts.resets" }, &[("when", &w)])))),
    ))
}

/// An account: its mark, its name and who it is.
fn account(a: &Value, usual: bool) -> Div {
    let text = |key: &str| a[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    let sub = [text("email"), text("plan").map(|p| tp("accounts.plan", &[("plan", &p)])), text("orgName")].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
    div()
        .flex()
        .flex_col()
        .pt(u(9.0))
        .pb(u(8.0))
        .map(|d| if hand::own() { d.relative().children(hand::parting()) } else { d.border_t_1().border_color(hair()) })
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(8.0))
                .child(badge(a, 22.0, 12.0))
                .child(div().text_color(c("hi")).font_weight(FontWeight(650.0)).child(text("label").unwrap_or_else(|| "Claude".into())))
                .when(usual, |d| d.child(kit::tag_low(t("accounts.default")))),
        )
        .children((!sub.is_empty()).then(|| small(sub)))
}

fn small(text: String) -> Div {
    div().mt(px(1.0)).mb(u(6.0)).ml(u(30.0)).text_color(c("txt3")).text_size(u(12.0)).child(text)
}

/// The accounts with their limits, and when those were last seen.
fn pools(accounts: &[Value]) -> (Vec<Div>, f64) {
    // Accounts of one organization have one limit: they stand together, with it under the last of them.
    let mut pools: Vec<Vec<&Value>> = Vec::new();
    for a in accounts {
        let org = a["orgId"].as_str().filter(|o| !o.is_empty());
        match pools.iter_mut().find(|p| org.is_some() && p[0]["orgId"].as_str() == org) {
            Some(pool) => pool.push(a),
            None => pools.push(vec![a]),
        }
    }
    let mut blocks: Vec<Div> = Vec::new();
    let mut seen = 0.0f64;
    for pool in &pools {
        let limits = limits_of(pool[0], accounts);
        seen = seen.max(limits["at"].as_f64().unwrap_or(0.0));
        let windows: Vec<Div> = [window_row("accounts.w.5h", &limits["fiveHour"]), window_row("accounts.w.week", &limits["week"])].into_iter().flatten().collect();
        blocks.extend(pool.iter().map(|a| account(a, accounts.len() > 1 && is_usual(a, accounts))));
        if let Some(last) = blocks.pop() {
            blocks.push(
                last.children(windows.is_empty().then(|| small(t("accounts.noLimits"))))
                    .children(windows)
                    .children((pool.len() > 1).then(|| small(t("accounts.sharedLimit")))),
            );
        }
    }
    (blocks, seen)
}

/// A line at the foot: one more account, or the accounts in Settings.
fn action(id: &'static str, svg: &'static str, text: String, sub: Option<String>, add: bool, cx: &mut Context<AccountsPopover>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(u(8.0))
        .min_h(u(28.0))
        .px(u(6.0))
        .py(u(4.0))
        .rounded(u(6.0))
        .cursor(shape::pointer())
        .text_color(c(hand::either("accent-soft", "sky")))
        .hover(|s| if hand::own() { s.as_picked() } else { s.bg(hand::touch(0.12)).text_color(c("hi")) })
        .tab_index(0)
        .focus_visible(|s| s.bg(hand::touch(0.12)).text_color(c("hi")))
        .role(Role::Button)
        .aria_label(text.clone())
        .on_click(cx.listener(move |_, _, window, cx| {
            cx.emit(DismissEvent);
            window.defer(cx, move |window, cx| if add { crate::add_claude_account(window, cx) } else { crate::open_settings(Some("claude"), window, cx) });
        }))
        .child(icon(svg, hand::either(14.0, 16.0) / orbiterm_ui::TEXT, c(hand::either("accent-soft", "sky"))))
        .child(div().flex().flex_col().when(hand::own(), |d| d.flex_1().min_w_0()).child(text).children(sub.map(|s| div().text_color(c("txt3")).text_size(u(11.0)).child(s))))
}

impl Render for AccountsPopover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accounts = self.data["accounts"].as_array().cloned().unwrap_or_default();
        let several = accounts.len() > 1;
        let (blocks, seen) = pools(&accounts);
        let add = if several {
            action("pop-add", mine::PLUS, t("accounts.add.more"), None, true, cx)
        } else {
            action("pop-add", mine::PLUS, t("accounts.add.another"), Some(t("accounts.add.another.sub")), true, cx)
        };
        let pop = div()
            .id("accounts-popover")
            .track_focus(&self.focus)
            .role(Role::Dialog)
            .aria_label(t("accounts.limits.aria"))
            .occlude()
            .w(u(336.0))
            .px(u(16.0))
            .pt(u(12.0))
            .pb(u(8.0))
            .rounded(u(12.0))
            .border_1()
            .border_color(hand::rim(0.45))
            .bg(c("surface").opacity(0.96))
            .shadow(vec![
                BoxShadow { color: black().opacity(0.6), offset: point(px(0.0), px(14.0)), blur_radius: px(36.0), spread_radius: px(0.0), inset: false },
                BoxShadow { color: ca("accent", 0.18), offset: point(px(0.0), px(0.0)), blur_radius: px(18.0), spread_radius: px(0.0), inset: false },
            ])
            .when(hand::own(), |d| d.shadow(Vec::new()).as_float())
            .text_color(c("txt"))
            .font_family(sans())
            .text_size(u(13.0))
            .line_height(relative(1.4))
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .mb(u(4.0))
                    .child(shape::spaced(&shape::upper(&t("accounts.limits.title")), 0.14).css_font(mono(), 11.0).font_weight(FontWeight::BOLD).text_color(hand::heading(c("accent"))))
                    .when(seen > 0.0, |d| d.child(div().mb(u(1.0)).text_color(c("txt3")).css_font(sans(), 11.0).child(tp("accounts.asOf", &[("time", &fmt::hour(seen))])))),
            )
            .children(blocks)
            .child(div().mt(u(2.0)).pt(u(4.0)).map(|d| if hand::own() { d.relative().children(hand::parting()) } else { d.border_t_1().border_color(hair()) }).flex().flex_col().child(add).child(action("pop-manage", mine::DIAL, t("accounts.manage"), None, false, cx)))
            .backdrop(MENU.0, MENU.1, u(12.0));
        // The bar it hangs from is drawn with the dashboard's em; this is measured in the page's own.
        scope::base(pop)
    }
}
