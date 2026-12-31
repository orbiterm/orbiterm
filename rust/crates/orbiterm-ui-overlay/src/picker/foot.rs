//! The picker's bottom bar: where the terminal opens, what is known of that folder, the account and the buttons.

use super::*;
use orbiterm_model::acct_chat::AcctMark;
use orbiterm_ui::faded;
use orbiterm_ui::menu::Picture;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    /// The one that Enter presses.
    Main,
    /// The worktree's, when it isn't the main one.
    Tree,
}

/// `.pk-foot button`: square, its frame lit under the pointer.
fn foot_button(id: &'static str, label: String, kind: Kind) -> Stateful<Div> {
    div()
        .id(id)
        .group(id)
        .role(Role::Button)
        .tab_index(0)
        .aria_label(label.clone())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .h(px(24.0))
        .px(px(9.0))
        .border_1()
        .whitespace_nowrap()
        .map(|d| match kind {
            Kind::Plain => d.border_color(hand::rim(0.35)).text_color(c("txt")),
            Kind::Main => d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD),
            Kind::Tree => d.border_color(ca("accent-soft", 0.6)).text_color(c("accent-soft")),
        })
        .when(hand::own(), |d| hand::foot_key(d, kind == Kind::Main))
        .child(label)
}

/// What a click on it does, and how it lights up under the pointer.
fn live(button: Stateful<Div>, kind: Kind, act: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    button
        .cursor(shape::pointer())
        .hover(move |s| {
            if hand::own() {
                return hand::foot_key_over(s, kind == Kind::Main);
            }
            let s = s.border_color(c("accent")).text_color(c("hi")).shadow(vec![shade(ca("accent", 0.45), 0.0, 10.0)]);
            if kind == Kind::Main { s.bg(c("accent-soft")) } else { s }
        })
        // `outline: 2px solid; outline-offset: 2px`, the gap in the bar's own dark.
        .focus_visible(|s| {
            if hand::own() {
                return s.border_color(hand::on());
            }
            let ring = |color, wide| BoxShadow { spread_radius: px(wide), ..shade(color, 0.0, 0.0) };
            s.shadow(vec![ring(c("accent-soft"), 4.0), ring(c("bg"), 2.0)])
        })
        .on_click(act)
}

impl Picker {
    /// "terminal opens in ~/x ⎇ main · ● Claude works here".
    fn told(&self, target: &str) -> Div {
        let label = match self.assign {
            Some(i) => tp("picker.foot.assign", &[("n", &(i + 1).to_string())]),
            None => t(if self.worktree { "picker.foot.worktree" } else { "picker.foot.terminal" }),
        };
        let part = |color: &'static str| div().flex_none().text_color(c(color));
        // With no room for more than its dots it goes to a second line, out of sight.
        let shown = tild(target);
        let name = div().max_w_full().min_w(px(if shown.len() > 3 { 18.0 } else { 0.0 })).overflow_hidden().whitespace_nowrap().text_ellipsis_start().text_right().child(shown);
        let path = div().flex().flex_wrap().h(px(16.0)).min_w_0().overflow_hidden().child(div().h_full()).child(name);
        let line = div().flex().flex_1().min_w_0().gap(px(5.4)).overflow_hidden().whitespace_nowrap().text_color(c(hand::either("accent-soft", "sky"))).when(hand::own(), |d| d.text_size(px(11.0))).child(part("dim").child(label)).child(path);
        let Some(g) = self.git.get(target).filter(|_| self.assign.is_none()) else { return line };
        if !g.repo {
            return line.child(part("dim").child(t("picker.nogit")));
        }
        let line = line.child(part(hand::either("txt3", "violet")).child(format!("⎇ {}", g.branch)));
        let who = match g.ais.len() {
            0 => return line,
            1 => g.ais[0].clone(),
            2 => tp("picker.who.two", &[("a", &g.ais[0]), ("b", &g.ais[1])]),
            n => tp("picker.who.many", &[("count", &n.to_string())]),
        };
        let words = tp(if g.ais.len() > 1 { "picker.working.many" } else { "picker.working.one" }, &[("who", &who)]);
        if hand::own() {
            return line.child(part("txt2").flex().items_center().gap(px(4.8)).child("·").child(div().text_color(c("green")).font_weight(FontWeight::BOLD).child("*")).child(words));
        }
        let dot = div().size(px(6.0)).rounded_full().bg(c("accent")).shadow(vec![shade(c("accent"), 0.0, 6.0)]);
        line.child(part("txt2").flex().items_center().gap(px(4.8)).child("·").child(dot).child(words))
    }

    /// Which Claude account a new terminal gets, with two or more of them.
    fn account_chip(&self, cx: &mut Context<Self>) -> Option<Div> {
        let account = self.account.as_ref().filter(|_| ClaudeAccounts::multiple()).and_then(|id| ClaudeAccounts::account(Some(id)))?;
        let mark = AcctMark::new(&account);
        let (r, g, b) = mark.rgb();
        let hue = Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 };
        let disc = div().flex().flex_none().items_center().justify_center().size(px(18.0)).rounded_full().bg(hue).text_color(c("ink")).font_family(shape::sans()).text_size(px(10.5)).line_height(px(12.0)).font_weight(FontWeight::EXTRA_BOLD).child(mark.initial.clone());
        let disc = if hand::own() { div().flex().flex_none().items_center().justify_center().size(px(16.0)).border_1().border_color(hue).text_color(hue).text_size(px(10.0)).line_height(px(12.0)).font_weight(FontWeight::BOLD).child(mark.initial) } else { disc };
        let chip = div()
            .id("pk-acct")
            .role(Role::Button)
            .tab_index(0)
            .aria_label(tp("picker.account.label", &[("name", &mark.label)]))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .h(px(26.0))
            .px(px(9.0))
            .rounded(px(13.0))
            .border_1()
            .border_color(hand::rim(0.35))
            .text_color(c("txt"))
            .when(hand::own(), |d| d.border_color(transparent_black()).text_color(hue).as_key())
            .child(disc)
            .child(mark.label.clone())
            .child(icon(crate::icons::CHEVRON, 0.0, hand::either(c("txt"), hue.into()).opacity(0.85)).size(px(8.0)).ml(px(1.0)));
        let chip = live(chip, Kind::Plain, cx.listener(|this, _, window, cx| this.account_menu(window, cx)));
        Some(div().relative().flex().flex_none().items_center().gap(px(6.0)).text_color(c("dim")).child(self.chip_at.mark()).child("claude").child(chip))
    }

    fn account_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let items = ClaudeAccounts::all()
            .iter()
            .map(|a| {
                let (this, id) = (this.clone(), a.id.clone());
                let mark = AcctMark::new(a);
                let color = mark.rgb();
                let item = Item::choice(mark.label, "", self.account.as_deref() == Some(a.id.as_str()), move |_, cx| {
                    let _ = this.update(cx, |p, cx| {
                        p.account = Some(id.clone());
                        p.account_picked = true;
                        cx.notify();
                    });
                });
                item.picture(Picture::Disc { initial: mark.initial.into(), color })
            })
            .collect();
        self.open_menu(items, self.chip_at.above(px(6.0)), Menu::account_look, window, cx);
    }

    pub(super) fn foot(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let target = self.target();
        let assign = self.assign;
        let repo = self.git.get(&target).is_some_and(|g| g.repo);
        let wt_main = self.worktree && self.wt_ok && assign.is_none();
        let key = if cfg!(windows) { "Alt+↩" } else { "⌥↩" };

        let cancel = foot_button("pk-cancel", t(if assign.is_some() { "common.back" } else { "common.cancel" }), Kind::Plain);
        let use_kind = if wt_main { Kind::Plain } else { Kind::Main };
        let choose = foot_button("pk-use", assign.map_or_else(|| t("picker.use"), |i| tp("picker.assign.save", &[("n", &(i + 1).to_string())])), use_kind);
        let tree = (self.wt_ok && assign.is_none()).then(|| {
            let kind = if wt_main { Kind::Main } else { Kind::Tree };
            let mark = icon(crate::icons::BRANCH_SMALL, 0.0, if wt_main { hand::either(c("ink"), if hand::blocks() { c("ink") } else { c("accent") }) } else { c(hand::either("accent-soft", "txt2")) }).size(px(hand::either(13.0, 16.0)));
            let button = foot_button("pk-wt", t("picker.worktree.btn"), kind).flex_row_reverse().tooltip(orbiterm_ui::tip(if repo { tp("picker.worktree.title", &[("key", key)]) } else { t("picker.worktree.only") }));
            if repo {
                return live(button.child(mark.group_hover("pk-wt", move |s| s.text_color(if hand::own() && !wt_main { hand::on() } else { c("hi") }))), kind, cx.listener(|this, _, window, cx| this.open_worktree(None, window, cx)));
            }
            let button = button.cursor_default();
            if hand::own() {
                return hand::foot_key(button, false).text_color(c("txt2")).opacity(0.55).child(mark.text_color(c("txt2")));
            }
            if wt_main {
                let button = faded(button, c("accent"), c("ink"), c("bg"), 0.38).border_color(transparent_black());
                button.child(mark.text_color(orbiterm_ui::mix(c("bg"), c("ink"), 0.38)))
            } else {
                button.opacity(0.38).child(mark)
            }
        });
        let bar = if hand::own() {
            hand::window_foot()
        } else {
            div().flex().flex_none().items_center().gap(px(8.0)).h(px(44.0)).px(px(14.0)).border_t_1().border_color(hand::rim(0.3)).rounded_b(px(12.0)).bg(hand::well(0.3))
        };
        bar
            .child(self.told(&target))
            .children(self.account_chip(cx))
            .child(live(cancel, Kind::Plain, cx.listener(|this, _, window, cx| this.cancel(false, window, cx))))
            .children(tree)
            .child(live(choose, use_kind, cx.listener(|this, _, window, cx| this.choose(window, cx))))
    }
}
