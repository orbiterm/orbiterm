//! A person's face, faces side by side, role chips and tags.
use super::*;

/// The two ANSI colours of a face, by what its id hashes to.
pub(super) const PAIRS: [(usize, usize); 12] = [(12, 3), (13, 5), (11, 3), (10, 2), (7, 6), (13, 9), (15, 7), (7, 12), (11, 6), (13, 14), (14, 12), (10, 3)];

pub(super) fn letters(p: &EnvPerson, size: f32, color: Hsla) -> Div {
    if ek::is_bot(&p.id) {
        return div().child(ic(icons::ROBOT, size * 0.55, color));
    }
    div().text_size(r(size * 0.38)).line_height(relative(1.0)).font_family(sans()).font_weight(FontWeight::BOLD).text_color(color).child(shape::spaced(&shape::upper(&ek::initials(&p.name, if size <= 1.5 { 1 } else { 2 })), -0.02))
}

/// The colour a person has where faces are squares of one line.
fn own_color(p: &EnvPerson) -> Hsla {
    ansi(if ek::is_bot(&p.id) { 14 } else { PAIRS[(ek::hash(&p.id) % 12) as usize].0 })
}

/// That square, still without its line: the picture, or the letter in the person's colour.
fn square(p: &EnvPerson, size: f32, whole: f32, cx: &mut App) -> Div {
    let picture = p.avatar.as_deref().and_then(|url| orbiterm_ui::pictures::picture(url, (whole * 48.0) as u32, cx));
    let place = div().relative().flex().flex_none().items_center().justify_center().size(r(size));
    match picture {
        Some(pic) => place.child(img(pic).absolute().inset_0().size_full().object_fit(ObjectFit::Cover)),
        None => place.child(letters(p, size, own_color(p))),
    }
}

/// A person's face: their picture when it is there, else initials on two of the theme's colours (Orbit Bot is a robot).
pub fn face(p: &EnvPerson, size: f32, cx: &mut App) -> Div {
    face_of(p, size, size, cx)
}

/// `face` with the picture of one `whole` rem wide: its size while it lands changes at every frame.
pub(super) fn face_of(p: &EnvPerson, size: f32, whole: f32, cx: &mut App) -> Div {
    if hand::own() {
        return square(p, size, whole, cx).border_1().border_color(own_color(p));
    }
    let (a, b) = if ek::is_bot(&p.id) { (14, 6) } else { PAIRS[(ek::hash(&p.id) % 12) as usize] };
    let picture = p.avatar.as_deref().and_then(|url| orbiterm_ui::pictures::picture(url, (whole * 48.0) as u32, cx));
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(size))
        .rounded_full()
        .bg(blend(ansi(a), ansi(b)))
        .map(|d| match picture {
            Some(pic) => d.child(img(pic).absolute().inset_0().size_full().rounded_full().object_fit(ObjectFit::Cover)),
            None => {
                let light = [(0.0, mix(ansi(a), white(), 0.15)), (0.45, ansi(a)), (1.0, ansi(b))];
                let reach = if cfg!(windows) { (1.2, 0.9) } else { (1.05, 1.05) };
                d.child(round_light(size, reach, &light).rounded_full()).child(letters(p, size, c("ink")).relative())
            }
        })
        .child(div().absolute().inset_0().rounded_full().border_1().border_color(black().opacity(0.16)).shadow(edges(white().opacity(0.32), 0.0)))
}

/// Your own face in a list: a ring of the accent around it, with a gap.
pub fn face_mine(p: &EnvPerson, size: f32, cx: &mut App) -> Div {
    if hand::own() {
        let mine = square(p, size, size, cx).border_1().border_color(c("accent"));
        return if hand::blocks() { mine.bg(ca("accent", 0.16)) } else { mine.rim(Rim::Double) };
    }
    let out = px(-5.0);
    face(p, size, cx).child(div().absolute().top(out).bottom(out).left(out).right(out).rounded_full().border(px(1.5)).border_color(c("accent")))
}

/// Somebody who has not answered yet: hollow, with a dashed ring.
pub fn face_waiting(p: &EnvPerson, size: f32, cx: &mut App) -> Div {
    face_waiting_of(p, size, size, cx)
}

pub(super) fn face_waiting_of(p: &EnvPerson, size: f32, whole: f32, cx: &mut App) -> Div {
    if hand::own() {
        return square(p, size, whole, cx).border_1().border_color(transparent_black()).child(dashes(1.0, None, own_color(p), [3.0, 3.0]));
    }
    let (a, _) = if ek::is_bot(&p.id) { (14, 6) } else { PAIRS[(ek::hash(&p.id) % 12) as usize] };
    let picture = p.avatar.as_deref().and_then(|url| orbiterm_ui::pictures::picture(url, (whole * 48.0) as u32, cx));
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(size))
        .p(px(2.0))
        .rounded_full()
        .border(px(1.5))
        .border_color(transparent_black())
        .child(dashes(1.5, None, mix(ansi(a), c("txt3"), 0.3).opacity(0.9), [3.5, 3.0]))
        .map(|d| match picture {
            Some(pic) => d.child(img(pic).size_full().rounded_full().object_fit(ObjectFit::Cover).opacity(0.7)),
            None => d.child(letters(p, size, c("txt2"))),
        })
}

/// Faces side by side, overlapping, each cut out of `ground`, with "+n" for the rest.
pub fn faces(people: &[EnvPerson], size: f32, max: usize, ground: Hsla, cx: &mut App) -> Div {
    let rest = people.len().saturating_sub(max);
    if hand::own() {
        let more = (rest > 0).then(|| div().text_size(r(0.625)).text_color(c("txt3")).child(tp("env.kit.faces.plus", &[("count", &rest.to_string())])));
        return div().flex().flex_none().items_center().gap(r(0.1875)).children(people.iter().take(max).map(|p| face(p, size, cx))).children(more);
    }
    let last = people.len().min(max) + usize::from(rest > 0);
    let cut = |i: usize| div().flex_none().when(i > 0, |d| d.ml(r(-0.375))).when(i + 1 < last, |d| d.mr(px(-4.0))).p(px(2.0)).rounded_full().bg(ground);
    div()
        .flex()
        .flex_none()
        .items_center()
        .children(people.iter().take(max).enumerate().map(|(i, p)| cut(i).child(face(p, size, cx))))
        .when(rest > 0, |d| {
            let more = div().flex().items_center().justify_center().size(r(size)).rounded_full().bg(ca("glass-top", 0.9)).text_size(r(0.625)).font_weight(FontWeight::BOLD).text_color(c("txt"));
            d.child(cut(max).child(more.child(tp("env.kit.faces.plus", &[("count", &rest.to_string())]))))
        })
}

pub fn role_chip(role: Role) -> Div {
    if hand::own() {
        let (color, tag, svg) = match role {
            Role::Owner => ("accent", true, icons::CROWN),
            Role::Admin => ("amber", true, icons::SHIELD),
            Role::Member => ("txt2", false, icons::PERSON),
            Role::Invited => ("sky", true, icons::CLOCK),
        };
        return worded(Some(svg), t(role.key()), c(color), tag);
    }
    let (fg, fill, edge, svg) = match role {
        Role::Owner => (c("accent-pale"), ca("accent", 0.16), ca("accent", 0.42), icons::CROWN),
        Role::Admin => (c("amber"), ca("amber", 0.1), ca("amber", 0.32), icons::SHIELD),
        Role::Member => (c("txt2"), transparent_black(), hair2(), icons::PERSON),
        Role::Invited => (c("txt2"), transparent_black(), c("faint"), icons::CLOCK),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.3125))
        .h(r(1.375))
        .px(r(0.5625))
        .rounded_full()
        .border_1()
        .map(|d| if role == Role::Invited { d.relative().border_color(transparent_black()).child(dashes(1.0, None, edge, [3.0, 2.5])) } else { d.border_color(edge) })
        .bg(fill)
        .text_size(r(0.6875))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .child(ic(svg, os(0.625, 0.6875), fg))
        .child(t(role.key()))
}

/// A count or a state in a small capsule: `Ok` in the accent, `Warn` in amber, `Off` without a colour.
pub fn tag(text: String, svg: Option<&'static str>, kind: PillKind) -> Div {
    if hand::own() {
        let (color, tag) = match kind {
            PillKind::Ok => ("accent", true),
            PillKind::Warn => ("amber", true),
            _ => ("txt3", false),
        };
        return worded(svg, text, c(color), tag);
    }
    let (fg, fill, edge) = match kind {
        PillKind::Ok => (c("accent-pale"), ca("accent", 0.16), ca("accent", 0.42)),
        PillKind::Warn => (c("amber"), ca("amber", 0.1), ca("amber", 0.32)),
        _ => (c("txt2"), transparent_black(), hair2()),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.3125))
        .h(r(1.375))
        .px(r(0.5625))
        .rounded_full()
        .border_1()
        .border_color(edge)
        .bg(fill)
        .text_size(r(0.6875))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .children(svg.map(|s| ic(s, os(0.625, 0.6875), fg)))
        .child(text)
}
