//! TOKENS on somebody's profile: this week and ever, then by AI and model.

use super::*;

fn tool_label(id: &str) -> String {
    match id {
        "claude" => "Claude".into(),
        "codex" => "Codex".into(),
        "antigravity" => "Antigravity".into(),
        "cursor" => "Cursor".into(),
        _ => id.chars().next().map(|f| f.to_uppercase().collect::<String>() + &id[f.len_utf8()..]).unwrap_or_default(),
    }
}

/// A name, its share as a bar and its number. A model stands a step to the right under its AI, quieter.
fn row(name: String, tokens: f64, total: f64, model: bool, rc: Hsla) -> Div {
    let share = (tokens / total * 100.0).round().clamp(1.0, 100.0) / 100.0;
    let fill = div().h_full().w(relative(share as f32)).rounded(u(3.0));
    let fill = if model { fill.bg(rc.opacity(0.55)) } else { fill.bg(rc).shadow(vec![BoxShadow::new(px(0.0), px(0.0), rc.opacity(0.5)).blur_radius(px(6.0))]) };
    let rail = div().flex_1().h(u(hand::either(6.0, 8.0)));
    let rail = match hand::bar(share as f32, if model { rc.opacity(0.6) } else { rc }, hand::RAIL) {
        Some(own) => rail.child(own),
        None => rail.rounded(u(3.0)).overflow_hidden().bg(rc.opacity(0.12)).child(fill),
    };
    let name = orbiterm_ui::one_line(name);
    let number = div().w(u(64.0)).flex_none().text_right().font_family(sysmono()).font_features(common::tabular()).child(common::tokens(tokens));
    div()
        .flex()
        .items_center()
        .gap(u(10.0))
        .line_height(u(18.0))
        .when(model, |d| d.pl(u(14.0)).text_size(u(12.0)))
        .child(div().w(u(150.0)).min_w_0().child(if model { name.font_family(sysmono()).text_color(c("txt2")) } else { name.text_color(c("hi")).font_weight(FontWeight::SEMIBOLD) }))
        .child(rail)
        .child(if model { number.text_color(c("txt2")) } else { number.text_color(c("hi")).font_weight(FontWeight::SEMIBOLD) })
}

/// How hard a model thought, one chip each.
fn efforts(all: &[&Value]) -> Div {
    div().flex().flex_wrap().gap(u(4.0)).ml(u(28.0)).mb(u(2.0)).text_size(u(11.0)).line_height(u(16.0)).children(all.iter().map(|e| {
        let number = div().font_family(sysmono()).font_features(common::tabular()).font_weight(FontWeight::SEMIBOLD).text_color(c("txt2")).child(common::tokens(n(e, "tokens")));
        div().flex().gap(u(hand::either(3.1, 5.0))).when(!hand::own(), |d| d.px(u(6.0)).py(px(1.0)).border_1().border_color(orbiterm_ui::hair()).rounded(u(3.0))).text_color(c("txt3")).child(s(e, "effort")).child(number)
    }))
}

/// One of the four numbers, in a box of its own.
fn cell() -> Div {
    if hand::own() {
        return div().flex().flex_col().min_w_0().px(u(12.0)).border_l_1().border_color(orbiterm_ui::hair());
    }
    div().flex().flex_col().min_w_0().gap(u(2.0)).px(u(10.0)).py(u(8.0)).border_1().border_color(orbiterm_ui::hand::rim(0.18)).rounded(u(6.0)).bg(orbiterm_ui::hand::well(0.28))
}

fn stat(name: String, tokens: f64) -> Div {
    if hand::own() {
        return cell().child(label(name)).child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(15.0)).line_height(u(20.0)).child(common::tokens(tokens)));
    }
    cell()
        .child(orbiterm_ui::shape::spaced(&name, 0.16).text_color(c("dim")).font_weight(FontWeight::BOLD).text_size(u(10.14)))
        .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(14.95)).child(common::tokens(tokens)))
}

/// None when there is nothing to show; `loading` draws the skeleton. `narrow`: the numbers stand over the list.
pub fn tokens_box(tok: Option<&Value>, loading: bool, rc: Hsla, narrow: bool, who: Option<AnyElement>, dim: bool, cx: &App) -> Option<Div> {
    let tok = tok.filter(|t| !b(t, "hidden") && t.get("error").is_none() && t.get("week").is_some());
    if tok.is_none() && !loading {
        return None;
    }
    let sub = tok.map(|_| div().min_w_0().text_color(c("txt3")).child(t("profile.tokens.sub")));
    let column = Column::of_page(c("accent"));
    let title = orbiterm_ui::shape::spaced(&t("profile.tokens.title"), 0.16).text_color(c("accent")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(11.0)).line_height(u(14.0));
    let part = |d: Div, share: f32| if narrow { d } else { d.flex_grow(share).flex_basis(px(0.0)).min_w_0() };
    let frame = |stats: [Div; 4], list: Option<Div>| {
        let stats = part(div().grid().grid_cols(2).map(|d| if hand::own() { d.gap_y(u(12.0)) } else { d.gap(u(8.0)) }).children(stats), 0.9);
        let body = div().flex().items_start().map(|d| if narrow { d.flex_col().items_stretch().gap(u(14.0)) } else { d.gap(u(24.0)) });
        let body = body.child(stats).child(part(list.unwrap_or_else(div), 1.1)).opacity(if dim { 0.42 } else { 1.0 }).transition(ms(200).calm());
        if hand::own() {
            let head = column.head_with(&t("profile.tokens.title"), sub.map(IntoElement::into_any_element), who).mb(u(10.0));
            return column.boxed().px(u(20.0)).pb(u(16.0)).font_family(sans()).text_size(u(13.0)).line_height(u(18.0)).child(head).child(body);
        }
        let head = div().flex().items_center().gap(u(8.0)).child(div().flex().items_baseline().flex_1().min_w_0().gap(u(8.0)).child(title).children(sub)).children(who);
        boxed(rc).px(u(20.0)).pt(u(14.0)).pb(u(16.0)).gap(u(14.0)).font_family(sans()).text_size(u(13.0)).line_height(u(18.0)).child(head).child(body)
    };
    let Some(tok) = tok else {
        let list = div().flex().flex_col().gap(u(12.0)).child(skeleton(relative(1.0), 18.0, cx)).child(skeleton(relative(0.78), 14.0, cx));
        return Some(frame(std::array::from_fn(|_| cell().child(skeleton(u(72.0), 10.0, cx).mb(u(6.0))).child(skeleton(u(88.0), 20.0, cx))), Some(list)));
    };
    let week = &tok["week"];
    let ever = tok.get("all").map(|a| n(a, "tokens")).unwrap_or(0.0);
    let tools: Vec<&Value> = list(tok, "tools").iter().filter(|x| n(x, "tokens") > 0.0).collect();
    if n(week, "tokens") == 0.0 && ever == 0.0 && tools.is_empty() {
        return None;
    }
    let total = n(week, "tokens").max(1.0);
    let mut rows = div().flex().flex_col().gap(u(4.0));
    for (i, tool) in tools.iter().enumerate() {
        rows = rows.child(row(tool_label(&s(tool, "tool")), n(tool, "tokens"), total, false, rc).when(i > 0, |d| d.mt(u(8.0))));
        for m in list(tool, "models").iter().filter(|m| n(m, "tokens") > 0.0) {
            rows = rows.child(row(s(m, "model"), n(m, "tokens"), total, true, rc));
            let hard: Vec<&Value> = list(m, "efforts").iter().filter(|e| n(e, "tokens") > 0.0 && !s(e, "effort").is_empty() && s(e, "effort") != "none").collect();
            if hard.len() > 1 {
                rows = rows.child(efforts(&hard));
            }
        }
    }
    let four = [("profile.thisWeek", n(week, "tokens")), ("profile.allTime", ever), ("profile.tokens.cacheReads", n(week, "cache_read")), ("profile.tokens.reasoning", n(week, "reasoning"))];
    Some(frame(four.map(|(name, tokens)| stat(t(name), tokens)), Some(rows).filter(|_| !tools.is_empty())))
}
