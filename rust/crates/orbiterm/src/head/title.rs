//! The head of a terminal window, and its first row: the chat's name and title, and what it is doing.
use super::{Facts, dark_second, figures, names, signs, status_color, status_label, ticks, waits_for};
use crate::ui::scope::cpx;
use crate::ui::{self, c, ca, fmt, glow, hand, one_line, shape};
use crate::workspace::Workspace;
use crate::{accounts, native, ride, windrag, worktrees};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::now_ms;

/// The head of a terminal window, which tells of `f`; `front` is the terminal with the keys, whose files and account it has. With two
/// or more tabs each tab's chip tells its own figures (`tabs`; Windows leaves them here too), and with split panes each pane's bar does
/// and has its own buttons (`split`): the window's head then keeps what is the window's (the ChatWindow's HUDRow).
pub fn head(f: &Facts, front: &Facts, titled: bool, tabs: bool, split: bool, window: &Window, cx: &mut Context<Workspace>) -> Div {
    let color = status_color(f.status());
    let first = title(f, front, color, cx).when(titled, |d| d.pl(crate::window::title_left(window)).pr(crate::window::title_right())).when(titled, |d| moves_window(d, cx));
    div().flex_none().w_full().font_family(ui::sysmono()).child(first).child(figures::row(f, front, split || (tabs && !cfg!(windows)), split, color, cx))
}

/// Dragged, it moves the window, as its title bar.
fn moves_window(row: Div, cx: &mut Context<Workspace>) -> Div {
    // Windows moves a window by this area itself.
    let row = row.window_control_area(WindowControlArea::Drag);
    if !cfg!(target_os = "macos") {
        return row;
    }
    row.on_mouse_down(MouseButton::Left, cx.listener(|_, ev: &MouseDownEvent, window, cx| {
        if ev.click_count == 2 {
            return window.titlebar_double_click();
        }
        windrag::moved(&cx.entity(), native::place(window), window, cx);
        ride::drag(window, cx);
    }))
}

fn title(f: &Facts, front: &Facts, color: Hsla, cx: &mut Context<Workspace>) -> Div {
    let (name, title) = names(f);
    let narrow = f.width * ui::TEXT < 640.0;
    let letter = name.chars().next().map_or_else(|| "?".into(), |l| shape::upper(&l.to_string()));
    let (worktree, account, ship) = (worktrees::chip(f, narrow, cx), accounts::chip(front, narrow, cx), worktrees::button(f, cx));
    let name = (!(narrow && worktree.is_some())).then(|| fmt::clip(&name, 40));
    let row = div().relative().flex().items_center().gap(cpx(8.0)).h(cpx(32.0)).px(cpx(12.0)).text_size(cpx(12.0));
    // Where the branch and the title are both too long, each has about half of what the rest leaves (a letter is 7.2 wide). Windows
    // gives the branch what it needs, up to two fifths of the row.
    let width = f.width * ui::TEXT;
    let (own, letter_wide) = (hand::own(), if hand::blocks() { 10.1 } else { 7.2 });
    let rest = 372.0 + if own && !narrow { accounts::chip_room(&front.session, cx) } else { 0.0 };
    let half = (width - rest - letter_wide * name.as_ref().map_or(0, |n| n.chars().count()) as f32) / 2.0;
    let title_room = if cfg!(windows) { 0.0 } else { (7.25 * title.chars().count() as f32).min(half).max(0.0) };
    let worktree = worktree.map(|chip| if cfg!(windows) { pressed(chip).max_w(cpx(width * 0.4)) } else { pressed(chip).flex_shrink(1.0).min_w_0().when(own, |d| d.overflow_hidden()) });
    // MUR47: its mark in place of the hexagon, the name in stencil on the walnut.
    let (row, line) = match (shape::title_ground(), shape::current().stamp) {
        (Some(ground), Some(mark)) => {
            let hi = Hsla::from(rgb(0xf3e6d8));
            let stencil = || div().flex_none().when_some(shape::current().tag_font, |d, f| d.font_family(f));
            let row = row
                .child(ground)
                .child(stencil().text_size(cpx(15.0)).text_color(c("accent")).child(glow::glow(mark, 12.0, ca("accent", 0.7))))
                .children(name.map(|name| {
                    let name = shape::upper(&name);
                    stencil().child(shadowed(hi, 0.7, move || div().child(shape::spaced(&name, 1.4 / 12.0))))
                }))
                .children(worktree)
                .children(account.map(pressed))
                .child(div().flex_none().text_color(hi.opacity(0.6)).child("\u{b7}"));
            (row, shadowed(hi, 0.6, move || one_line(title.clone())))
        }
        _ if own => {
            let row = row
                .child(div().absolute().left_0().right_0().bottom_0().h(cpx(1.0)).bg(ui::hair()))
                .child(own_mark(letter, color))
                .children(name.map(|name| own_name(&name)))
                .children(worktree)
                .children(account.map(pressed))
                .child(div().flex_none().text_color(c("dim2")).child("\u{b7}"));
            (row, one_line(title).text_color(c("hi")))
        }
        _ => {
            let row = row
                .child(light(color))
                .child(hexagon(color))
                .children(name.map(|name| div().flex_none().text_color(c("accent")).font_weight(FontWeight::BOLD).child(glow::glow(name, 12.0, ca("accent", 0.6)))))
                .children(worktree)
                .children(account.map(pressed))
                .child(div().flex_none().text_color(c("dim2")).child("\u{b7}"));
            (row, one_line(title).text_color(c("hi")))
        }
    };
    row.child(line.flex_1().min_w(cpx(title_room)).mr(cpx(16.0))).children(ship.map(pressed)).child(pill(f, color))
}

/// What stands for the chat in the two themes with a hand of their own: its hexagon, or its first letter on the state's colour.
fn own_mark(letter: String, color: Hsla) -> Div {
    if hand::blocks() {
        let square = div().flex().flex_none().items_center().justify_center().w(cpx(18.0)).h(cpx(16.0)).bg(color).text_color(c("ink"));
        return square.font_family(ui::mono()).text_size(cpx(11.0)).font_weight(FontWeight::BOLD).child(letter);
    }
    ui::glyphs::sign("hex", "\u{2b21}", 16.0).text_color(color)
}

fn own_name(name: &str) -> Div {
    let name = shape::upper(name);
    let words = div().flex_none().font_family(ui::mono()).font_weight(FontWeight::BOLD);
    if hand::blocks() { words.text_color(c("hi")).child(shape::spaced(&name, 0.24)) } else { words.text_color(c("accent")).child(name) }
}

/// Something in the title row that is pressed itself: the window isn't dragged by it.
fn pressed(button: AnyElement) -> Div {
    div().flex_none().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(button)
}

/// A text with a hard black shadow a point under it.
fn shadowed(ink: Hsla, dark: f32, text: impl Fn() -> Div) -> Div {
    div().relative().min_w_0().child(text().absolute().left_0().top(cpx(1.0)).w_full().text_color(black().opacity(dark))).child(text().text_color(ink))
}

/// The state's light behind the row, and its lines, one every 18 points.
fn light(color: Hsla) -> Div {
    let lines = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let mut x = b.left() - cpx(0.5);
            while x < b.right() {
                window.paint_quad(fill(Bounds { origin: point(x, b.top()), size: size(cpx(1.0), b.size.height) }, color.opacity(0.07)));
                x += cpx(18.0);
            }
        },
    );
    div().absolute().inset_0().overflow_hidden().bg(ui::down(color.opacity(0.14), color.opacity(0.0))).child(lines.size_full())
}

fn hexagon(color: Hsla) -> Div {
    let drawing = svg().data(signs::HEXAGON.as_bytes()).absolute().top(cpx(-16.25)).left(cpx(-16.25)).size(cpx(48.0)).text_color(color);
    div().relative().flex_none().size(cpx(15.5)).child(drawing)
}

/// What the chat is doing, and since when: it blinks while it waits.
fn pill(f: &Facts, color: Hsla) -> Stateful<Div> {
    let (status, now) = (f.status(), now_ms());
    let since = f.brief.as_ref().filter(|_| ticks(f)).map(|b| format!(" {}", fmt::clock(now - b.status_since)));
    let words = format!("{}{}", status_label(status), since.unwrap_or_default());
    let pill = div()
        .id("state")
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(cpx(17.0))
        .px(cpx(8.0))
        .rounded(cpx(3.0))
        .text_size(cpx(10.5))
        .font_weight(FontWeight::BOLD)
        .when_some(waits_for(f), |d, w| d.tooltip(ui::tip(w)));
    let spacing = 1.2 / 10.5;
    if hand::own() {
        let k = if status == "waiting" && dark_second(now) { 0.45 } else { 1.0 };
        let filled = hand::blocks() || status == "waiting";
        let pill = if filled { ui::faded(pill, color, c("ink"), c("code-bg"), k) } else { pill.px_0().text_color(hand::letters(color)) };
        return pill.child(shape::spaced(&words, spacing));
    }
    let framed = |pill: Stateful<Div>, color: Hsla| pill.child(super::frame(color).rounded(cpx(3.5)));
    let around = |light: f32| vec![BoxShadow { color: color.opacity(light), offset: point(px(0.0), px(0.0)), blur_radius: cpx(16.0), spread_radius: px(0.0), inset: false }];
    if status == "waiting" {
        let k = if dark_second(now) { 0.45 } else { 1.0 };
        let pill = ui::faded(pill, color, c("ink"), c("code-bg"), k).shadow(around(0.6 * k)).child(shape::spaced(&words, spacing));
        return framed(pill, color.opacity(k));
    }
    // The light of its faint ground and frame lies in the pill too.
    framed(pill.bg(color.opacity(0.21)).shadow(around(0.13)).text_color(color).child(glow::glow(words, 16.0, color.opacity(0.6)).spaced(spacing)), color)
}
