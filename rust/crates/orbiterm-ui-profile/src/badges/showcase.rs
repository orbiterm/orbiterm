//! The showcase: coins dropping into place.
use super::*;
use crate::glow;
use orbiterm_ui::ease::{bezier, ease_in_out, ease_out, frames, track};
use orbiterm_ui::gradient::radial;
use orbiterm_ui::mix;
use orbiterm_ui::notice::light;

pub struct Showcase {
    pub(super) owner: String,
    pub(super) is_self: bool,
    pub(super) store: Entity<Store>,
    pub(super) menu: OpenMenu,
    pub(super) _sub: Subscription,
}

/// The displayed badge's box (`side` px), `at` seconds into its landing (cloud.css `sc-land`, `sc-ring`): it drops in from
/// above, white-hot, is squashed as it hits the slot and settles, a ring running out from it. `q`: its light.
fn dropping(picture: Arc<RenderImage>, side: f32, q: Hsla, at: f32) -> Div {
    let step = |t| bezier(0.5, 0.0, 0.5, 1.0, t);
    let k = (at / LAND).clamp(0.0, 1.0);
    let [seen, down, wide, tall] = frames(
        &[(0.0, [0.0, -46.0, 1.9, 1.9]), (0.3, [1.0, 0.0, 0.92, 0.84]), (0.42, [1.0, 0.0, 1.07, 1.07]), (0.58, [1.0, 0.0, 0.98, 0.98]), (1.0, [1.0, 0.0, 1.0, 1.0])],
        step,
        k,
    );
    // How bright it is and how soft its light: they change at once half way between two places of the way.
    let (hot, soft, strong) = match k {
        k if k < 0.36 => (2.2, 26.0, step((k / 0.3).min(1.0))),
        k if k < 0.71 => (1.4, 22.0, 1.0),
        _ => (1.0, 14.0, 0.7),
    };
    let light = art::behind(&picture, side, &[art::Shade { down: 0.0, soft, color: q }]).map(|l| l.opacity(strong));
    let picture = if hot > 1.0 { art::brighter(&picture, hot).unwrap_or(picture) } else { picture };
    let ring = (at - LAND_HIT) / 0.75;
    let out = bezier(0.1, 0.6, 0.3, 1.0, ring.clamp(0.0, 1.0));
    let (grown, across) = (0.4 + 2.0 * out, side * 80.0 / 56.0);
    let middle = |size: f32| p((side - size) / 2.0);
    div()
        .relative()
        .flex_none()
        .size(p(side))
        .when((0.0..1.0).contains(&ring), |d| {
            let across = across * grown;
            d.child(div().absolute().left(middle(across)).top(middle(across)).size(p(across)).rounded_full().border(p(2.0 * grown).to_pixels(px(12.5))).border_color(white().opacity(0.9)).shadow(vec![light_of(q.opacity(0.9), grown), BoxShadow { inset: true, ..light_of(q.opacity(0.7), grown) }]).opacity(1.0 - out))
        })
        .child(div().absolute().left(middle(side * wide)).top(p((side - side * tall) / 2.0 + down)).w(p(side * wide)).h(p(side * tall)).opacity(seen).children(light).child(img(picture).size_full().object_fit(ObjectFit::Fill)))
}

/// The ring's light, `grown` times as soft as at its own size.
fn light_of(color: Hsla, grown: f32) -> BoxShadow {
    light(color, 18.0 * grown)
}

/// A light that crosses a box once, `k` 0..1 of its way (`sc-gleam`, `sm-gleam`): from beyond its left edge to `to` of its own
/// width, `strength` in its middle; the box's corners are `round`.
pub(super) fn gleam(k: f32, to: f32, strength: f32, seen: f32, round: f32) -> impl IntoElement {
    glow::band(-0.6 + 0.4 * to * k, 0.4, strength * seen, round)
}

/// "DISPLAYED", over the badge's name.
fn displayed() -> Div {
    if hand::own() {
        return crate::stats::label(t("badges.displayed"));
    }
    orbiterm_ui::shape::spaced(&t("badges.displayed"), 0.16).text_color(rgb(MUTED)).font_family(orbiterm_ui::mono()).font_weight(FontWeight::BOLD).text_size(p(10.0)).line_height(p(12.0))
}

impl Render for Showcase {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all = self.store.read(cx);
        let data = if self.is_self { all.mine() } else { all.others.get(&self.owner).map(|(_, v)| v) };
        let shown = if self.is_self { all.shown() } else { data.and_then(|d| opt(d, "featured")) };
        let of = |v: Option<&Value>, id: &str| v.and_then(|d| list(d, "badges").iter().find(|x| js(x, "id") == id)).cloned();
        let raw = shown.and_then(|id| of(data, &id).filter(|b| int(b, "tier") > 0).map(|b| (b, of(all.mine(), &id))));
        let signed_out = data.is_some_and(|d| d.get("signedIn").and_then(Value::as_bool) == Some(false));
        let slot = match raw {
            Some((raw, general)) => {
                let b = read(&raw, general.as_ref(), cx);
                self.filled(b, cx)
            }
            None if !self.is_self => div().into_any_element(),
            None => div()
                .flex()
                .items_center()
                .gap(p(16.0))
                .px(p(16.0))
                .py(p(14.0))
                .rounded(p(4.0))
                .border_1()
                .border_dashed()
                .border_color(if hand::own() { orbiterm_ui::hair() } else { white().opacity(0.18) })
                .bg(hand::well(0.3))
                .text_color(quiet())
                .child(div().size(p(56.0)).flex_none().flex().items_center().justify_center().text_size(p(28.0)).text_color(if hand::own() { hand::tree() } else { white().opacity(0.14) }).child("◆"))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(p(2.0))
                        .child(displayed())
                        .child(div().text_size(p(13.0)).line_height(p(18.0)).font_family(common::sans()).child(t(if signed_out { "badges.slot.signIn" } else { "badges.slot.empty" }))),
                )
                .into_any_element(),
        };
        div().child(slot).children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

impl Showcase {
    pub fn new(owner: &str, is_self: bool, cx: &mut Context<Self>) -> Self {
        let is_self = is_self || owner == "me";
        let store = store(cx);
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        let owner = owner.to_owned();
        if is_self {
            store.update(cx, |s, cx| s.load_mine(cx));
        }
        Showcase { owner, is_self, store, menu: None, _sub: sub }
    }

    /// The profile screen's answer for `badges`.
    pub fn ingest(&mut self, data: Value, cx: &mut Context<Self>) {
        let owner = if self.is_self { "me".to_owned() } else { self.owner.clone() };
        self.store.update(cx, |s, cx| s.ingest(&owner, data, cx));
    }

    pub(super) fn filled(&self, b: Badge, cx: &mut Context<Self>) -> AnyElement {
        let q = art::glow(&b.id, b.tier);
        let line = tier_line(&b, cx);
        let (is_self, at) = (self.is_self, self.store.read(cx).landing(&b.id));
        let words = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(p(2.7))
            .child(displayed())
            .child(orbiterm_ui::one_line(b.name.clone()).text_color(if hand::own() { c("hi") } else { white() }).font_family(common::sans()).font_weight(hand::either(FontWeight::SEMIBOLD, FontWeight::BOLD)).text_size(p(hand::either(15.0, 14.0))).line_height(p(20.0)))
            .child(div().text_color(art::bright(q)).font_family(common::sans()).text_size(p(13.0)).line_height(p(18.0)).child(line.clone()));
        let row = |art: AnyElement| div().flex().items_center().gap(p(16.0)).px(p(16.0)).py(p(14.0)).child(art).child(words);
        let (b2, aria) = (b.clone(), format!("{}: {}, {line}. {}", t("badges.displayed"), b.name, t(if is_self { "badges.slot.mine" } else { "badges.slot.theirs" })));
        // Its light, inside and round it: at rest, or white-hot (`flash` 1) as the badge hits it (`sc-slot-hit`).
        let lit = move |slot: Div, flash: f32| {
            let at = |rest: f32, hot: f32| rest + (hot - rest) * flash;
            let inside = BoxShadow { inset: true, ..light(q.opacity(at(0.22, 0.85)), at(30.0, 80.0)) };
            slot.border_color(mix(q.opacity(0.7), white(), flash)).shadow(vec![light(q.opacity(at(0.18, 0.85)), at(18.0, 46.0))]).child(div().absolute().inset_0().rounded(p(3.0)).shadow(vec![inside]))
        };
        let ground = radial((0.5, 0.4), Far::Corner, vec![(0.0, q.opacity(0.32)), (0.7, Hsla::from(rgb(0x0c0d10)).opacity(0.92))], 3.0);
        let slot = div().relative().overflow_hidden().rounded(p(4.0)).border_1().child(ground);
        let picture = at.and_then(|at| Some((at, art::art(&b.id, b.tier, 112, false, cx).0?)));
        let slot = match picture {
            _ if hand::own() => div().border_1().border_color(q.opacity(0.6)).child(row(art::shaded(&b.id, b.tier, 56.0 / 12.5, false, &[], cx).into_any_element())).into_any_element(),
            Some((at, picture)) if !cx.reduce_motion() => slot
                .child(row(div().size(p(56.0)).flex_none().into_any_element()))
                .with_animation(ElementId::Name(format!("land-{at:?}").into()), Animation::new(Duration::from_secs_f32(LANDED)), move |d, k| {
                    let now = k * LANDED;
                    let flash = track(&[(0.28, 0.0), (0.31, 1.0), (1.0, 0.0)], ease_out, now / LAND);
                    let cross = (now - 0.5) / 0.9;
                    lit(d, flash)
                        .child(div().absolute().left(p(16.0)).top(p(14.0)).child(dropping(picture.clone(), 56.0, q, now)))
                        .when(cross > 0.0, |d| d.child(gleam(ease_in_out(cross), 4.8, 0.55, track(&[(0.0, 0.0), (0.2, 1.0), (0.8, 1.0), (1.0, 0.0)], ease_in_out, cross), 4.0)))
                })
                .into_any_element(),
            _ => lit(slot, 0.0).child(row(art::shaded(&b.id, b.tier, 56.0 / 12.5, false, &[art::Shade { down: 0.0, soft: 14.0, color: q.opacity(0.7) }], cx).into_any_element())).into_any_element(),
        };
        div()
            .id("show-slot")
            .aria_label(aria)
            .child(slot)
            .tooltip(orbiterm_ui::tip(t(if is_self { "badges.slot.mine" } else { "badges.slot.theirs" })))
            .when(is_self, |d| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        let item = display_item(&b2, cx);
                        open_menu(|s: &mut Showcase| &mut s.menu, this, item, ev.position, window, cx);
                    }),
                )
            })
            .into_any_element()
    }
}
