//! One comment drawn: its body, buttons, the pager and the dates.
use super::*;

pub(super) fn local(iso: &str) -> Option<chrono::DateTime<chrono::Local>> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|d| d.with_timezone(&chrono::Local))
}

pub(super) fn clock(d: chrono::DateTime<chrono::Local>, secs: bool) -> String {
    use chrono::Timelike;
    let tail = format!(":{:02}{}", d.minute(), if secs { format!(":{:02}", d.second()) } else { String::new() });
    if i18n::lang() != "en" {
        return format!("{:02}{tail}", d.hour());
    }
    format!("{}{tail}{}{}", if d.hour().is_multiple_of(12) { 12 } else { d.hour() % 12 }, if secs { " " } else { "" }, if d.hour() < 12 { "am" } else { "pm" })
}

/// Steam's time: under a day relative and floored, then "5 Dec @ 7:07am", with the year when it is an earlier one's.
pub(super) fn ago(iso: &str) -> String {
    use chrono::Datelike;
    let Some(d) = local(iso) else { return String::new() };
    let ms = (chrono::Local::now() - d).num_milliseconds();
    if ms < 60_000 {
        return t("comments.ago.now");
    }
    if ms < 3_600_000 {
        return tp("comments.ago.min", &[("count", &(ms / 60_000).to_string())]);
    }
    if ms < 86_400_000 {
        return tp("comments.ago.hour", &[("count", &(ms / 3_600_000).to_string())]);
    }
    let same = d.year() == chrono::Local::now().year();
    let comma = if i18n::lang() == "en" { "," } else { "" };
    format!("{} {}{} @ {}", d.day(), orbiterm_ui::fmt::month(d.date_naive()), if same { String::new() } else { format!("{comma} {}", d.year()) }, clock(d, false))
}

pub(super) fn full_date(iso: &str) -> String {
    use chrono::Datelike;
    let Some(d) = local(iso) else { return String::new() };
    let comma = if i18n::lang() == "en" { "," } else { "" };
    format!("{} {}{comma} {} @ {}", d.day(), orbiterm_ui::fmt::month(d.date_naive()), d.year(), clock(d, true))
}

pub(super) fn pages_of(total: i64, size: usize) -> i64 {
    ((total.max(0) as f64 / size as f64).ceil() as i64).max(1)
}

pub(super) fn pager(page: i64, total: i64, size: usize, scope: &'static str, go: impl Fn(i64, &mut Window, &mut App) + Clone + 'static) -> Option<Div> {
    let n = pages_of(total, size);
    if n < 2 {
        return None;
    }
    let mut set: Vec<i64> = vec![1, n, page - 1, page, page + 1];
    if page <= 3 {
        set.extend([2, 3]);
    }
    if page >= n - 2 {
        set.extend([n - 1, n - 2]);
    }
    set.retain(|x| *x >= 1 && *x <= n);
    set.sort_unstable();
    set.dedup();
    fn cell(label: String, target: i64, disabled: bool, aria: String, id: String, go: &(impl Fn(i64, &mut Window, &mut App) + Clone + 'static)) -> Stateful<Div> {
        let go = go.clone();
        let base = div().id(SharedString::from(id)).flex().items_center().justify_center().min_w(p(28.0)).h(p(28.0)).px(p(6.0)).rounded(p(4.0)).border_1().border_color(transparent_black()).text_color(c("accent-soft")).font_weight(FontWeight::SEMIBOLD).text_size(p(12.0)).font_features(common::tabular()).aria_label(aria).child(label);
        if hand::own() {
            let base = base.border_0().text_color(c("txt2")).font_weight(FontWeight::NORMAL).text_size(p(12.5));
            return if disabled { base.text_color(hand::tree()) } else { base.cursor_pointer().hover(|s| s.bg(hand::touch(0.0)).text_color(hand::on())).on_click(move |_, window, cx| go(target, window, cx)) };
        }
        if disabled { base.opacity(0.35) } else { base.cursor_pointer().hover(|s| s.border_color(hand::rim(0.45)).text_color(c("hi"))).on_click(move |_, window, cx| go(target, window, cx)) }
    }
    let mut row = div().flex().flex_wrap().items_center().gap(p(4.0));
    row = row.child(cell("<".into(), page - 1, page <= 1, t("comments.page.prev"), format!("{scope}-prev"), &go));
    let mut last = 0;
    for x in set {
        if last != 0 && x - last > 1 {
            row = row.child(div().px(p(2.0)).text_color(c("txt3")).text_size(p(12.0)).child("…"));
        }
        row = if x == page {
            row.child(div().flex().items_center().justify_center().min_w(p(28.0)).h(p(28.0)).px(p(6.0)).rounded(p(4.0)).border_1().border_color(hand::rim(0.55)).bg(hand::wash(0.16)).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).text_size(p(12.0)).when(hand::own(), |d| d.border_0().text_color(hand::on()).font_weight(FontWeight::BOLD).text_size(p(12.5)).as_chosen_word()).font_features(common::tabular()).child(i18n::grouped(x)))
        } else {
            row.child(cell(i18n::grouped(x), x, false, tp("comments.page.to", &[("n", &i18n::grouped(x))]), format!("{scope}-{x}"), &go))
        };
        last = x;
    }
    let row = row.child(cell(">".into(), page + 1, page >= n, t("comments.page.next"), format!("{scope}-next"), &go));
    Some(div().child(row.id(SharedString::from(format!("{scope}-pager"))).aria_label(t("comments.page.nav"))))
}

/// What a comment's buttons do, by the view that owns them.
#[derive(Clone)]
pub(super) struct Doing {
    pub(super) owner: WeakEntity<Comments>,
}

pub(super) fn body(raw: &str, filter: bool, cid: i64, revealed: &HashSet<(i64, usize)>, doing: &Doing) -> AnyElement {
    let parts = parse(raw, filter, &mut 0);
    let mut col = div().flex().flex_col().min_w_0().text_color(c("txt")).text_size(p(13.0)).line_height(p(19.0));
    for (n, part) in parts.into_iter().enumerate() {
        let b = match part {
            Part::Rule => {
                col = col.child(if hand::own() { div().my(p(8.0)).child(hand::dashes()) } else { div().my(p(8.0)).h(px(1.0)).bg(hand::rim(0.3)) });
                continue;
            }
            Part::Text(b) => b,
        };
        let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        // What a click does: uncovers a spoiler, or goes to an address.
        let mut acts: Vec<(Range<usize>, Result<usize, String>)> = Vec::new();
        for (r, s, link) in b.runs {
            let covered = s.spoiler.filter(|sp| !revealed.contains(&(cid, *sp)));
            let line = |color: Hsla| UnderlineStyle { thickness: px(1.0), color: Some(color), wavy: false };
            let mut h = HighlightStyle { font_weight: s.bold.then_some(FontWeight::BOLD), font_style: s.italic.then_some(FontStyle::Italic), ..Default::default() };
            if let Some(sp) = covered {
                let cover = if hand::own() { hand::tree() } else { c("txt3") };
                h.color = Some(cover);
                h.background_color = Some(cover);
                acts.push((r.clone(), Ok(sp)));
            } else {
                h.color = if link.is_some() { Some(c(hand::either("accent-soft", "sky"))) } else { s.bold.then(|| c("hi")) };
                h.underline = if link.is_some() { Some(line(if hand::own() { hand::tree() } else { ca("accent", 0.5) })) } else { s.underline.then(|| line(c("txt"))) };
                h.background_color = s.spoiler.map(|_| if hand::own() { hand::pick(0.0) } else { ca("accent", 0.14) });
                if s.strike {
                    h.strikethrough = Some(StrikethroughStyle { thickness: px(1.0), color: None });
                    h.fade_out = Some(0.2);
                }
                acts.extend(link.map(|l| (r.clone(), Err(l))));
            }
            highlights.push((r, h));
        }
        let ranges = acts.iter().map(|(r, _)| r.clone()).collect();
        let covered: Vec<Range<usize>> = acts.iter().filter(|(_, a)| a.is_ok()).map(|(r, _)| r.clone()).collect();
        let doing = doing.clone();
        let text = InteractiveText::new(SharedString::from(format!("cmb-{cid}-{n}")), StyledText::new(b.text).with_highlights(highlights))
            .tooltip(move |at, window, cx| covered.iter().any(|r| r.contains(&at)).then(|| orbiterm_ui::tip(t("comments.spoiler"))(window, cx)))
            .on_click(ranges, move |ix, window, cx| {
                let _ = doing.owner.update(cx, |me, cx| match &acts[ix].1 {
                    Ok(spoiler) => {
                        me.revealed.insert((cid, *spoiler));
                        cx.notify();
                    }
                    Err(url) => leave(url.clone(), window, cx),
                });
            });
        if hand::own() && (1..=3).contains(&b.level) {
            // A heading keeps the mark it is written with, as in a plain text file.
            let size = if b.level == 1 { 15.0 } else { 13.0 };
            let color = if hand::blocks() && b.level == 2 { hand::on() } else { hand::heading(c("hi")) };
            let mark = hand::characters().then(|| div().flex_none().child(format!("{}\u{a0}", "#".repeat(b.level as usize))));
            col = col.child(div().flex().my(p(4.0)).text_size(p(size)).line_height(p(20.0)).text_color(color).font_weight(FontWeight::BOLD).children(mark).child(div().min_w_0().child(text)));
            continue;
        }
        let size = match b.level {
            1 => Some((20.0, 26.0)),
            2 => Some((17.0, 23.0)),
            3 => Some((14.0, 20.0)),
            _ => None,
        };
        col = col.child(div().when_some(size, |d, (s, l)| d.my(p(4.0)).text_size(p(s)).line_height(p(l)).text_color(c("hi")).font_weight(FontWeight::BOLD)).child(text));
    }
    col.into_any_element()
}

/// A link was clicked: ask before it leaves the app.
pub(super) fn leave(url: String, window: &mut Window, cx: &mut App) {
    use orbiterm_ui::ask::{Kind, ask};
    let buttons = vec![(t("comments.leave.cancel"), Kind::Plain), (t("comments.leave.go"), Kind::Main)];
    ask(t("comments.leave.title"), format!("{}\n\n{url}", t("comments.leave.body")), buttons, window, cx, move |answer, _, cx| {
        if answer == Some(1) {
            cx.open_url(&url);
        }
    });
}

/// One of a comment's two small buttons at the right.
pub(super) fn act(id: String, svg: &'static str, label: &str, tip: &str, danger: bool) -> Stateful<Div> {
    let own = hand::own();
    let hot = if own { hand::on() } else { c(if danger { "red" } else { "hi" }) };
    let rest = c(hand::either("dim", "txt3"));
    div()
        .id(SharedString::from(id.clone()))
        .group(SharedString::from(id.clone()))
        .flex()
        .items_center()
        .gap(p(4.0))
        .h(p(24.0))
        .px(p(8.0))
        .rounded(p(4.0))
        .cursor_pointer()
        .text_color(rest)
        .text_size(p(12.0))
        .when(own, |d| d.px(p(6.0)))
        .hover(move |s| if own { s.text_color(hot) } else { s.bg(hand::touch(0.16)).text_color(hot) })
        .aria_label(t(tip))
        .tooltip(orbiterm_ui::tip(t(tip)))
        .child(icon(svg, hand::either(1.12, 12.0 / 12.5), rest).group_hover(SharedString::from(id), move |s| s.text_color(hot)))
        .child(t(label))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn item(cm: &Comment, scope: &'static str, first: bool, filter: bool, revealed: &HashSet<(i64, usize)>, doing: &Doing, color: Hsla, cx: &mut App) -> AnyElement {
    let by = &cm.by;
    let group = SharedString::from(format!("cmg-{scope}-{}", cm.id));
    let key = |what: &str| format!("{what}-{scope}-{}", cm.id);
    let open = || {
        let (doing, who) = (doing.clone(), by.id.clone());
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = doing.owner.update(cx, |me, cx| me.open_profile(who.clone(), window, cx));
        }
    };
    let (d1, d2, c1, c2) = (doing.clone(), doing.clone(), cm.clone(), cm.clone());
    let acts = div()
        .flex()
        .gap(p(4.0))
        .ml_auto()
        .opacity(0.0)
        .group_hover(group.clone(), |s| s.opacity(1.0))
        .transition(orbiterm_ui::motion::ms(120).calm())
        .when(cm.can_delete, |d| {
            d.child(act(key("del"), TRASH, "comments.delete", "comments.deleteTip", true).on_click(move |_, window, cx| {
                let _ = d1.owner.update(cx, |me, cx| me.delete(c1.clone(), window, cx));
            }))
        })
        .when(cm.can_report, |d| {
            d.child(act(key("flag"), FLAG, "comments.flag", "comments.flagTip", false).on_click(move |ev, window, cx| {
                let _ = d2.owner.update(cx, |me, cx| me.flag_menu(c2.clone(), scope, ev.position(), window, cx));
            }))
        });
    // Its letters stand on the line of the buttons at its end, seen or not.
    let head = div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x(p(8.0))
        .min_h(p(18.0))
        .text_size(p(13.0))
        .line_height(p(18.0))
        .child(
            div()
                .id(SharedString::from(key("who")))
                .relative()
                .top(p(4.5))
                .flex()
                .items_baseline()
                .gap(p(4.0))
                .max_w_full()
                .cursor_pointer()
                .text_color(c("hi"))
                .aria_label(tp("comments.open", &[("name", &by.name)]))
                .hover(|s| if hand::own() { s.text_color(hand::on()) } else { s.underline() })
                .child(div().min_w_0().truncate().font_weight(FontWeight::BOLD).child(by.name.clone()))
                .child(div().flex_none().text_color(c("txt3")).font_family(mono()).text_size(p(hand::either(11.0, 12.0))).child(common::tag(by.tag.unwrap_or(0))))
                .on_click(open()),
        )
        .when(by.admin, |d| d.child(orbiterm_ui::person::admin_mark(orbiterm_ui::person::Mark::Row).top(crate::common::u(2.0))))
        .child(div().id(SharedString::from(key("time"))).relative().top(p(4.5)).text_color(c("txt3")).text_size(p(12.0)).tooltip(orbiterm_ui::tip(full_date(&cm.at))).child(ago(&cm.at)))
        .when(cm.pending, |d| {
            d.child(
                div()
                    .id(SharedString::from(key("pend")))
                    .relative()
                    .top(p(4.5))
                    .px(p(6.0))
                    .border_1()
                    .border_color(hand::rim(0.4))
                    .rounded(p(3.0))
                    .text_color(c("accent-soft"))
                    .font_family(mono())
                    .text_size(p(10.0))
                    .line_height(p(16.0))
                    .font_weight(FontWeight::BOLD)
                    .when(hand::own(), |d| d.px_0().border_0().text_color(c("amber")).text_size(p(11.0)).line_height(p(18.0)))
                    .tooltip(orbiterm_ui::tip(t("comments.pendingTip")))
                    .child(orbiterm_ui::shape::spaced(&common::upper(&t("comments.pending")), 0.08)),
            )
        })
        .child(acts);
    div()
        .id(SharedString::from(key("cmi")))
        .group(group)
        .flex()
        .gap(p(12.0))
        .py(p(12.0))
        .map(|d| match (first, hand::parting()) {
            (true, _) => d.pt_0(),
            (_, Some(dashes)) => d.relative().child(dashes),
            _ => d.border_t_1().border_color(hand::rim(0.12)),
        })
        .when(cm.pending && !hand::own(), |d| d.opacity(0.85))
        .aria_label(tp("comments.by", &[("name", &by.name)]))
        .child(div().id(SharedString::from(key("av"))).flex_none().cursor_pointer().child(common::face(by.avatar.as_deref(), &by.name, 36.0, 2.0, color, cx)).on_click(open()))
        .child(div().flex_1().min_w_0().flex().flex_col().child(head).child(div().mt(p(2.0)).child(body(&cm.body, filter, cm.id, revealed, doing))))
        .into_any_element()
}
