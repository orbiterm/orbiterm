//! The shared env hub's row under the live cards of the chats list (chats.js `renderEnv`, EnvHubFeed): how many shares there are,
//! and who waits for an answer. Names and counts only, never a value.

use crate::icons;
use crate::kit::count;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_env::EnvSync;
use orbiterm_env::hub::{Feed, feed};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::{c, ca, em, icon, mono, one_line, shape};
use std::time::{Duration, Instant};

const ARRIVES: Duration = Duration::from_millis(1400);

/// What the row says. It notifies only when that changes: the chats list observes it.
#[derive(Default)]
pub struct SideFeed {
    feed: Option<Feed>,
    /// When it came to a list that had none (not at the start).
    came: Option<Instant>,
}

impl SideFeed {
    pub(crate) fn look(&mut self, sync: &EnvSync, cx: &mut Context<Self>) {
        let now = feed(sync);
        if self.feed.as_ref() == Some(&now) {
            return;
        }
        let some = |f: &Feed| f.projects + f.invites > 0;
        if some(&now) && self.feed.as_ref().is_some_and(|f| !some(f)) {
            self.came = Some(Instant::now());
        }
        self.feed = Some(now);
        cx.notify();
    }

    pub(crate) fn feed(&self) -> Feed {
        self.feed.clone().unwrap_or_default()
    }
}

/// The row, or nothing without a share and an invite. A click opens the hub.
pub fn side_row(cx: &mut App) -> Option<AnyElement> {
    let side = crate::side_feed(cx);
    let (d, came) = (side.read(cx).feed(), side.read(cx).came);
    if d.projects + d.invites == 0 {
        return None;
    }
    let invites = (d.invites > 0).then(|| count("env.hub.count.invites", d.invites));
    let small = match &d.invite {
        Some((_, from)) if d.projects > 0 => tp("env.hub.side.waiting", &[("name", from)]),
        Some((title, from)) => [title.as_str(), from.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" \u{b7} "),
        None => d.names.join(", "),
    };
    let mut list = Vec::new();
    if d.projects > 0 {
        list.push(count("env.hub.count.projects", d.projects));
    }
    if let Some(i) = &invites {
        list.push(tp("env.hub.side.ariaWaiting", &[("invites", i)]));
    }
    // `.sl-env` is 1.1 of the list's text, and its own parts are parts of that.
    let e = |x: f32| em(x * 1.1);
    let wash = |a: f32, b: f32| linear_gradient(90.0, linear_color_stop(ca("accent", a), 0.0), linear_color_stop(ca("accent", b), 1.0));
    let halo = |a: f32, blur: f32| BoxShadow { color: ca("accent", a), offset: point(px(0.0), px(0.0)), blur_radius: px(blur), spread_radius: px(0.0), inset: false };
    // The count is a part of the title: in a narrow list it goes first.
    let run = |text: &str, weight, color| TextRun {
        len: text.len(),
        font: Font { weight, ..font(mono()) },
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let (title, n) = (t("env.hub.title"), if d.projects > 0 { format!(" \u{b7} {}", d.projects) } else { String::new() });
    let runs = vec![run(&title, FontWeight::BOLD, c(if hand::own() { "violet" } else { "accent-pale" })), run(&n, FontWeight::NORMAL, c("txt3"))];
    let title = StyledText::new(title + &n).with_runs(runs.into_iter().filter(|r| r.len > 0).collect());
    let row = div()
        .id("chats-env")
        .role(Role::Button)
        .aria_label(tp("env.hub.side.aria", &[("list", &list.join(", "))]))
        .group("chats-env")
        .relative()
        .flex()
        .items_center()
        .gap(e(0.7))
        .w_full()
        .min_h(e(3.4))
        .mt(e(0.9))
        .mb(e(0.2))
        .pl(e(0.5))
        .pr(e(0.55))
        .rounded(e(0.5))
        .border_1()
        .border_color(hand::rim(0.42))
        .bg(wash(0.18, 0.04))
        .text_size(e(1.0))
        .line_height(relative(1.3))
        .cursor(shape::pointer())
        .tab_index(0)
        .focus_visible(|s| s.border_color(c("accent-soft")))
        .on_click(|_, window, cx| crate::open_hub(window, cx))
        .when(hand::own(), |d| d.bg(transparent_black()).text_color(c("violet")).as_key().hover(|s| s.as_key_over()))
        .when(!hand::own(), |d| d.hover(|s| s.border_color(c("accent")).bg(wash(0.3, 0.08)).shadow(vec![halo(0.28, 18.0)])))
        .child(if hand::own() {
            // Its picture stands alone.
            div().flex().flex_none().justify_center().w(e(1.4)).child(orbiterm_ui::picture(icons::SHARED).flex_none().size(orbiterm_ui::scope::cpx(16.0)).text_color(c("violet")))
        } else {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(e(2.2))
                .rounded_full()
                .border_1()
                .border_color(hand::rim(0.75))
                .bg(hand::rim(0.18))
                .group_hover("chats-env", |s| s.bg(hand::touch(0.5)))
                .child(icon(icons::SHARED, 1.2 * 1.1, c("accent-pale")))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(e(0.15))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(e(0.5))
                        .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(e(1.05)).child(title))
                        .children(invites.map(|text| {
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(e(0.3))
                                .h(e(1.45))
                                .ml_auto()
                                .px(e(0.47))
                                .rounded_full()
                                .bg(c("accent"))
                                .text_size(e(0.85))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c("ink"))
                                .child(div().size(e(0.38)).rounded_full().bg(ca("ink", 0.7)))
                                .child(text)
                        })),
                )
                .when(!small.is_empty(), |r| r.child(one_line(small).text_size(e(0.9)).text_color(c("txt3")))),
        )
        .child(icon(icons::CHEVRON_RIGHT, 0.9 * 1.1, c("txt3")));
    let new = came.filter(|at| at.elapsed() < ARRIVES && !cx.reduce_motion());
    Some(match new {
        // It comes down into its place while its glow fades.
        Some(_) => row
            .with_animation("chats-env-in", Animation::new(ARRIVES), move |row, at| {
                let ease = |x: f32| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(4);
                let (come, fade) = (ease(at / 0.3), ease((at - 0.3) / 0.7));
                row.opacity(come).top(e(-0.3 * (1.0 - come))).shadow(vec![halo(0.65 * (1.0 - fade), 30.0)])
            })
            .into_any_element(),
        None => row.transition(orbiterm_ui::motion::ms_out(150).calm()).into_any_element(),
    })
}
