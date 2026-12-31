//! An env somebody shares with you (`.mb.env`): a quiet glass card of its own, the sender's round picture with the project's
//! tile on its corner.

use super::*;
use orbiterm_ui::fmt::passed;
use orbiterm_ui::hand::Pieces;
use orbiterm_ui::shape::upper;
use orbiterm_ui::{mix, pictures};

const SHARE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="8.2" cy="12" r="3"/><path d="M11.2 12h8.3M16.6 12v2.6M19.5 12v3"/><path d="M4.2 7.3A9.2 9.2 0 0 1 18.6 5.4"/><path d="M18.9 2.6v3h-3"/><path d="M19.8 16.7A9.2 9.2 0 0 1 5.4 18.6"/><path d="M5.1 21.4v-3h3"/></svg>"#;

/// The card itself: no plate, no scan lines, a still edge.
pub(super) fn card(inside: impl IntoElement) -> Div {
    if hand::own() {
        return notice::card(Look::new(c("accent")), inside);
    }
    div()
        .relative()
        .rounded(u(16.0))
        .overflow_hidden()
        .bg(ca("glass-top", 0.86))
        .shadow(vec![notice::light(ca("accent", 0.22), 8.0), BoxShadow { offset: point(px(0.0), px(1.0)), ..ring(white().opacity(0.08), 0.0, true) }, ring(ca("accent", 0.42), 1.0, true)])
        .font_family(sans())
        .text_size(u(12.0))
        .line_height(relative(1.4))
        .text_color(c("txt"))
        .child(inside)
}

/// FNV-1a: which colours a person and a project get, the same as everywhere else the env sharing draws them.
fn hash(s: &str) -> u32 {
    s.bytes().fold(2_166_136_261, |h, b| (h ^ b as u32).wrapping_mul(16_777_619))
}

/// The ground of a face without a photo: light at the top left, darker round it.
fn ball(one: Hsla, two: Hsla) -> impl IntoElement {
    canvas(|_, _, _| {}, move |b, _, window, _| {
        let side = b.size.width.as_f32();
        let mid = b.origin + point(px(0.3 * side), px(0.2 * side));
        // The circle's edge, seen from the light's middle.
        let edge = move |angle: f32| {
            let (sin, cos) = angle.sin_cos();
            let (x, y) = (-0.2 * side, -0.3 * side);
            let along = x * cos + y * sin;
            -along + (along * along - x * x - y * y + side * side / 4.0).max(0.0).sqrt()
        };
        rounds(window, (1.2 * side, 0.9 * side), &[(0.0, mix(white(), one, 0.85)), (0.45, one), (1.0, two)], edge, |x, y| mid + point(px(x), px(y)));
    })
    .absolute()
    .inset_0()
    .size_full()
}

/// `.env-av` and the project's `.env-pt` on its corner.
fn faces(from: &Person, id: &str, title: &str, photo: Option<std::sync::Arc<RenderImage>>) -> Div {
    const FACES: [[usize; 2]; 12] = [[12, 3], [13, 5], [11, 3], [10, 2], [7, 6], [13, 9], [15, 7], [7, 12], [11, 6], [13, 14], [14, 12], [10, 3]];
    let words: Vec<&str> = from.name.split_whitespace().collect();
    let first = |s: &str| s.chars().next().map(String::from).unwrap_or_default();
    let initials = match words.as_slice() {
        [a, b, ..] => first(a) + &first(b),
        [a] => first(a),
        [] => "?".into(),
    };
    let [one, two] = FACES[hash(&from.id) as usize % FACES.len()].map(|n| c(&format!("a{n}")));
    let ink = c("ink");
    // Light, the project's colour, dark: its tile is too small for more than its two ends.
    let tile = match hash(id) % 5 {
        0 => [c("accent-pale"), mix(ink, c("accent"), 0.7)],
        n => {
            let [light, own] = [["a11", "a3"], ["a7", "a6"], ["a13", "a5"], ["a10", "a2"]][n as usize - 1].map(c);
            [mix(white(), light, 0.8), mix(ink, own, 0.55)]
        }
    };
    let letter = title.trim().chars().next().map_or("?".into(), |ch| upper(&ch.to_string()));
    let bright = |a: f32| BoxShadow { offset: point(px(0.0), px(1.0)), ..ring(white().opacity(a), 0.0, true) };
    if hand::own() {
        let kind = c(["accent", "amber", "cyan", "violet", "green"][hash(id) as usize % 5]);
        let square = |side: f32| div().flex().flex_none().items_center().justify_center().size(u(side)).font_weight(FontWeight::BOLD).line_height(relative(1.0));
        let face = match photo {
            Some(photo) => square(44.0).border_1().border_color(orbiterm_ui::line()).child(img(photo).size_full().object_fit(ObjectFit::Cover)),
            None => square(44.0).text_size(u(16.0)).as_face(one).child(upper(&initials)),
        };
        let tile = square(22.0).absolute().right(u(-9.0)).bottom(u(-7.0)).text_size(u(12.0)).as_face(kind).bg(hand::over_page(ink)).child(letter);
        return div().relative().flex_none().child(face).child(tile);
    }
    let face = div().relative().size_full().flex().items_center().justify_center().rounded_full().overflow_hidden().text_color(ink).text_size(u(16.7)).line_height(relative(1.0)).font_weight(FontWeight::EXTRA_BOLD);
    let face = match photo {
        Some(photo) => face.child(img(photo).size_full().rounded_full().object_fit(ObjectFit::Cover)),
        None => face.child(ball(one, two)).child(div().relative().child(upper(&initials))),
    };
    let tile = div()
        .absolute()
        .right(u(-6.4))
        .bottom(u(-4.8))
        .size(u(22.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(6.6))
        .bg(linear_gradient(155.0, linear_color_stop(tile[0], 0.0), linear_color_stop(tile[1], 1.0)))
        .shadow(vec![bright(0.42), ring(c("glass-top"), 2.0, false)])
        .text_color(ink)
        .text_size(u(10.1))
        .line_height(relative(1.0))
        .font_weight(FontWeight::EXTRA_BOLD)
        .child(letter);
    let rim = div().absolute().inset_0().rounded_full().shadow(vec![ring(black().opacity(0.16), 1.0, true), bright(0.32)]);
    div().relative().flex_none().size(u(44.0)).child(face).child(rim).child(tile)
}

fn pill(id: &'static str, key: &str) -> Stateful<Div> {
    let label = t(key);
    div().id(id).flex().items_center().h(u(28.0)).px(u(12.0)).rounded_full().cursor(pointer()).text_size(u(12.0)).line_height(relative(1.0)).font_weight(FontWeight::SEMIBOLD).aria_label(label.clone()).child(label)
}

impl Corner {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn env(&self, id: String, from: Person, title: String, files: i64, vars: i64, at: i64, moments: &Entity<Moments>, cx: &mut Context<Self>) -> Div {
        let avatar = moments.read(cx).world.friend(&from.id).and_then(|f| f.who.avatar.clone()).or(from.avatar.clone());
        let counts = plain(&t("messages.envInvite.counts"), &[("files", &tp("env.share.files", &[("count", &files.to_string())])), ("vars", &tp("env.variables", &[("count", &vars.to_string())]))]);
        let photo = avatar.and_then(|a| pictures::picture(&a, 96, cx));
        let pictures = faces(&from, &id, &title, photo);
        let (open, no) = (id.clone(), id);
        let (take, refuse) = (open.clone(), no.clone());
        let soft = c("accent-soft");
        let top = div()
            .flex()
            .items_center()
            .gap(u(8.0))
            .text_color(soft)
            .text_size(u(11.0))
            .line_height(relative(1.0))
            .child(icon(SHARE, 14.0 / orbiterm_ui::TEXT, soft))
            .child(orbiterm_ui::shape::spaced(&upper(&t("messages.envInvite.tag")), 0.1).font_weight(FontWeight::BOLD))
            .child(div().ml_auto().font_weight(FontWeight::MEDIUM).text_color(c("txt3")).child(passed(at as f64)))
            .child(self.close(c("accent"), cx).my(u(-4.0)).mr(u(-4.0)).font_weight(FontWeight::BOLD));
        let said = div()
            .flex_1()
            .min_w_0()
            .child(div().text_size(u(hand::either(14.0, 12.0))).child(styled(&t("messages.envInvite.text"), &[("name", &from.handle()), ("title", &title)])))
            .child(div().mt(u(4.0)).text_color(c("txt3")).child(counts));
        let edge = |bright: Hsla| BoxShadow { offset: point(px(0.0), px(1.0)), ..ring(bright, 0.0, true) };
        let decline = pill("env-no", "messages.envInvite.decline")
            .bg(ca("glass-top", 0.55))
            .shadow(vec![ring(ca("accent", 0.28), 1.0, true), edge(hex(0xffecd6).opacity(0.11))])
            .text_color(c("txt"))
            .transition(orbiterm_ui::motion::ms(120).only(&[Fading::Background]))
            .hover(|s| s.bg(ca("glass-top", 0.85)).text_color(c("hi")))
            .on_click(self.act(move |m, cx| m.answer_env(no.clone(), false, cx)));
        let ground = |k: f32| linear_gradient(180.0, linear_color_stop(orbiterm_ui::lit(c("accent-soft"), k), 0.0), linear_color_stop(orbiterm_ui::lit(c("accent"), k), 1.0));
        let go = pill("env-open", "messages.envInvite.open")
            .bg(ground(1.0))
            .shadow(vec![BoxShadow { offset: point(px(0.0), px(4.0)), ..notice::light(ca("accent", 0.32), 12.0) }, edge(white().opacity(0.38))])
            .text_color(c("ink"))
            .transition(orbiterm_ui::motion::ms(120).gradients())
            .hover(|s| s.bg(ground(1.08)))
            .on_click(self.act(move |m, cx| m.answer_env(open.clone(), true, cx)));
        if hand::own() {
            let tag = Tag::new(div().flex().items_center().gap(u(6.0)).child(icon(SHARE, 16.0 / orbiterm_ui::TEXT, if hand::characters() { c("accent") } else { c("ink") })).child(tag_words(&upper(&t("messages.envInvite.tag")))), c("accent"));
            let strip = head(tag, end(Some(at), vec![self.close(c("accent"), cx)]));
            let no = notice::action("env-no", t("messages.envInvite.decline"), false, c("accent")).on_click(self.act(move |m, cx| m.answer_env(refuse.clone(), false, cx)));
            let yes = notice::action("env-open", t("messages.envInvite.open"), true, c("accent")).on_click(self.act(move |m, cx| m.answer_env(take.clone(), true, cx)));
            let body = div().flex().items_center().gap(u(20.0)).pt(u(10.0)).px(u(14.0)).child(pictures).child(said);
            return div().child(strip).child(body).child(div().flex().justify_end().gap(u(4.0)).pt(u(12.0)).px(u(14.0)).pb(u(13.0)).child(no).child(yes));
        }
        div()
            .pt(u(14.0))
            .pr(u(14.0))
            .pb(u(14.0))
            .pl(u(16.0))
            .child(top)
            .child(div().flex().items_center().gap(u(14.0)).mt(u(12.0)).child(pictures).child(said))
            .child(div().flex().justify_end().gap(u(8.0)).mt(u(14.0)).child(decline).child(go))
    }
}
