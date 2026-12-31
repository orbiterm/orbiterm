//! The map's panel: the map with its name, its switches and its legend.
use super::*;
use orbiterm_ui::hand;
use orbiterm_ui::shape::Hand;

/// One of the map's switches (`.pwr-sw`): its name, why it is on by itself, and a rail of 20 x 11 with a knob of 7 px.
fn switch(id: &'static str, on: bool, label: String, why: Option<String>, lit: &'static str, change: impl Fn(bool, &mut App) + 'static) -> Stateful<Div> {
    let knob = ui::motion::toward("knob", if on { 9.0 } else { 0.0 }, Duration::from_millis(180), move |x| {
        div()
            .absolute()
            .top(cpx(1.0))
            .left(cpx(1.0 + x))
            .size(cpx(7.0))
            .rounded_full()
            .bg(if on { c(lit) } else { c("dim") })
            .transition(ui::motion::ms(180).only(&[Fading::Background]))
            .when(on, |d| d.shadow(vec![BoxShadow::new(cpx(0.0), cpx(0.0), ca(lit, 0.7)).blur_radius(cpx(5.0))]))
            .into_any_element()
    });
    let rail = div()
        .relative()
        .flex_none()
        .w(cpx(20.0))
        .h(cpx(11.0))
        .rounded(cpx(6.0))
        .border_1()
        .border_color(if on { c(lit) } else { ca("accent", 0.4) })
        .bg(black().opacity(0.4))
        .child(knob);
    let rail = hand::switch_in(on, hand::on()).unwrap_or(rail);
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .gap(cpx(6.0))
        .h(cpx(19.0))
        .cursor_pointer()
        .text_color(c(if on && id != "power" { "txt" } else { "dim" }))
        .hover(|s| s.text_color(c("txt")))
        .aria_label(label.clone())
        .child(label)
        .children(why.map(|w| div().text_color(c("amber")).child(w)))
        .child(rail)
        .on_click(move |_, _, cx| change(!on, cx))
}

/// The switches lie at the map's top right, the streamer's under the other two.
fn switches(view: &Entity<orbiterm_map::view::MapView>, cx: &App) -> Div {
    let party = switch("party", party::on(), t("app.map.party.label"), None, "magenta", |on, cx| {
        party::set(on, cx);
        cx.refresh_windows();
    });
    let names = switch("streamer", modes::streamer_wanted(), t("app.map.streamer.label"), None, "green", |on, cx| {
        tips::used("streamer", cx);
        modes::set_streamer(on, cx);
        cx.refresh_windows();
    });
    // Power save: on by itself it says why; what it changes is shown under it, on the map.
    let save = view.read(cx).power_save();
    let why = save.automatic.then(|| {
        if save.low_power { tp("app.power.auto.saver", &[("saver", &orbiterm_cloud::platform::saver().to_lowercase())]) } else { tp("app.power.auto.battery", &[("n", &save.battery.unwrap_or(0).to_string())]) }
    });
    let (switched, shown) = (view.clone(), view.clone());
    let saver = switch("power", save.on, t("app.map.pwr"), why, "green", move |on, cx| switched.update(cx, |v, cx| v.set_power_save(on, cx)))
        .on_hover(move |over, _, cx| shown.update(cx, |v, cx| v.show_power_save(*over, cx)));
    div()
        .occlude()
        .absolute()
        .top_0()
        .right(cpx(8.0))
        .flex()
        .flex_col()
        .items_end()
        .text_size(em(0.86))
        .child(div().flex().gap(cpx(16.0)).child(party.tooltip(ui::tip(t("app.map.party.title")))).child(saver))
        .child(names.tooltip(ui::tip(t("app.map.streamer.title"))).child(tips::anchor("streamer")))
}

/// It lies over the map's bottom left, left of the minimap and its buttons.
fn legend() -> Div {
    let state = |(color, own, key): (u32, &str, &str)| {
        let color = if hand::own() { c(own) } else { gpui::rgb(color).into() };
        div().flex_none().flex().items_center().gap(cpx(4.0)).child(div().size(cpx(7.0)).bg(color)).child(t(key))
    };
    div()
        .absolute()
        .left(cpx(8.0))
        .right(cpx(176.0))
        .bottom(cpx(6.0))
        .flex()
        .gap(cpx(12.0))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(em(0.86))
        .text_color(c("dim"))
        .children([(0xf88008, "accent", "app.legend.working"), (0x00e5ff, "cyan", "app.legend.turn"), (0xff2e63, "warn", "app.legend.needs"), (0x9d6bff, "violet", "app.legend.sub")].map(state))
        .child(one_line(t("app.legend.hint")).text_color(c("dim2")))
}

/// The map's name at its top left, and how many run.
fn head(count: Option<String>, narrow: bool, wide: Pixels) -> Div {
    let row = div().absolute().top_0().left_0().right_0().flex().items_center();
    if !hand::own() {
        let name = shape::map_tag(t("app.panel.map"), narrow).h(cpx(19.0));
        return row.h(cpx(19.0)).gap(cpx(8.0)).child(name).children(count.map(|n| div().min_w_0().text_color(c("dim")).child(n)));
    }
    let tone = super::panels::tone("p-map", None);
    let name = hand::Header::new(t("app.panel.map")).tone(tone).lit().title();
    if shape::hand() == Hand::Characters {
        // What runs is cut before the switches at the right.
        return row.h(cpx(19.0)).gap(cpx(8.0)).pl(cpx(10.0)).pr(cpx(190.0)).child(div().flex_none().child(name)).children(count.map(|n| one_line(n).text_color(c("txt2"))));
    }
    // Marcus7z: what runs on it in a plate of its own between two thick brackets, in the middle; under the name where that is too narrow.
    let accent = c("accent");
    let side = || div().absolute().top_0().bottom_0().w(cpx(4.0)).bg(accent);
    let low = wide < cpx(660.0);
    let plate = count.map(|n| {
        let plate = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(cpx(7.0))
            .h(cpx(20.0))
            .px(cpx(14.0))
            .border_1()
            .border_color(accent.opacity(0.45))
            .bg(if low { ui::mix(c("bg"), accent, 0.13) } else { accent.opacity(0.13) })
            .text_color(accent)
            .font_weight(FontWeight::BOLD)
            .whitespace_nowrap()
            .child(side().left_0())
            .child(side().right_0())
            .child(hand::round_light(cpx(6.0), accent))
            .child(n);
        div().absolute().top(cpx(if low { 42.0 } else { 5.0 })).left(cpx(if low { 10.0 } else { 0.0 })).w_full().flex().when(!low, |d| d.justify_center()).child(plate)
    });
    let name = div().flex().items_center().gap(cpx(9.0)).h(cpx(28.0)).pt(cpx(4.0)).pl(cpx(10.0)).child(hand::round_light(cpx(7.0), tone)).child(name);
    row.child(name).children(plate)
}

impl Home {
    /// `#mapwrap` is no `.panel`: no corner marks, and no theme gives its first row a header's ground or colours.
    pub(super) fn map(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = orbiterm_map::map::embedded(window, cx);
        crate::map::watch(cx);
        let count = self.hub.read(cx).state.as_ref().map(|s| {
            let k = &s.totals;
            tp("app.map.meta", &[("live", &k.live.to_string()), ("agents", &k.running_agents.to_string()), ("sessions", &k.sessions_today.to_string())])
        });
        let switches = switches(&view, cx);
        let head = head(count, ui::scope::narrow(window.viewport_size().width), view.read(cx).width());
        div()
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .border_1()
            .border_color(ui::line())
            .bg(if hand::own() { ui::glass() } else { ca("bg", 0.6) })
            .size_full()
            .child(div().relative().flex_1().min_h_0().child(view).child(legend()))
            .child(head)
            .child(switches)
            .children((!party::on()).then(|| crate::cleanup::memory_line(cx)).flatten())
    }
}
