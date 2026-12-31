//! A badge's card: what it says, the hover and the mini coin.
use super::*;

/// A badge as the lists show it, the general facts of `mine` filled in.
#[derive(Clone)]
pub(super) struct Badge {
    pub(super) id: String,
    pub(super) tier: i64,
    pub(super) name: String,
    pub(super) how: String,
    pub(super) rare: Option<f64>,
    pub(super) tiered: bool,
    pub(super) top: bool,
    pub(super) earned_at: Option<String>,
    pub(super) progress: Option<Value>,
}

pub(super) fn read(b: &Value, general: Option<&Value>, cx: &mut App) -> Badge {
    let id = js(b, "id");
    let g = |k: &str| b.get(k).filter(|v| !v.is_null()).or_else(|| general.and_then(|g| g.get(k))).cloned();
    let tier = int(b, "tier");
    let tiers = g("tiers").and_then(|v| v.as_i64()).unwrap_or(1);
    let tiered = g("tiered").and_then(|v| v.as_bool()).unwrap_or_else(|| tiers > 1 || art::is_tiered(&id, None));
    Badge {
        name: art::name(&id, &js(b, "name"), cx),
        how: g("how").and_then(|v| v.as_str().map(|how| art::how(&id, how))).unwrap_or_default(),
        rare: g("rare").or_else(|| g("rarity")).and_then(|v| v.as_f64()),
        top: g("top").and_then(|v| v.as_bool()).unwrap_or(tier >= tiers),
        tiered,
        earned_at: opt(b, "earnedAt"),
        progress: b.get("progress").filter(|v| v.is_object()).cloned(),
        tier,
        id,
    }
}

pub(super) fn tier_line(b: &Badge, cx: &mut App) -> String {
    let line = art::tier_name(&b.id, b.tier, Some(b.tiered), cx);
    if line.is_empty() { t("badges.earned") } else { line }
}

pub(super) fn number(v: f64) -> String {
    if v.fract() == 0.0 {
        return i18n::grouped(v as i64);
    }
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if i18n::lang() == "tr" { s.replace('.', ",") } else { s.to_owned() }
}

pub(crate) fn amount(pr: &Value) -> String {
    let (value, next) = (jn(pr, "value"), jn(pr, "next"));
    let unit = js(pr, "unit");
    let hours = unit == "h";
    let (v, nx) = if hours { ((value / 3600.0).floor(), next / 3600.0) } else { (value, next) };
    if unit == "days" && next >= 86400.0 {
        return tp("badges.amount.days", &[("value", &((value / 86400.0).floor() as i64).to_string()), ("next", &((next / 86400.0).round() as i64).to_string())]);
    }
    let words = if unit.is_empty() { String::new() } else { format!(" {}", common::text_if(&format!("badges.unit.{unit}")).unwrap_or(unit)) };
    format!("{} / {}{words}", v.min(nx) as i64, nx as i64)
}

#[derive(Clone)]
pub(super) struct Card {
    pub(super) q: Hsla,
    /// The big badge (hover card of a small one) or the plain card of the inventory.
    pub(super) big: Option<(String, i64)>,
    pub(super) name: String,
    pub(super) tier: String,
    pub(super) how: String,
    pub(super) progress: Option<(String, f32, String)>,
    pub(super) top: bool,
    pub(super) rare: Option<(String, bool)>,
    pub(super) earned: Option<String>,
    pub(super) hint: Option<String>,
}

/// Where a badge stands, for its card to be put beside it.
#[derive(Clone)]
pub(super) struct Spot {
    over: Rc<Cell<Bounds<Pixels>>>,
    /// The room between the two, in css pixels.
    gap: f32,
    /// The card's middle at the badge's (beside a name), else its top at the badge's (in the inventory).
    middle: bool,
}

impl Spot {
    pub(super) fn new(gap: f32, middle: bool) -> Self {
        Spot { over: Rc::default(), gap, middle }
    }

    /// Belongs into the badge's element, whose edge is `edge` wide: keeps where it is drawn.
    pub(super) fn mark(&self, edge: Pixels) -> impl IntoElement {
        let over = self.over.clone();
        canvas(move |b, _, _| over.set(b), |_, _, _, _| {}).absolute().inset(-edge)
    }

    /// Right of the badge, or left of it where the window ends; whole in the window.
    fn place(&self, card: Size<Pixels>, window: &Window) -> Point<Pixels> {
        let (r, room, gap, least) = (self.over.get(), window.viewport_size(), p(self.gap).to_pixels(window.rem_size()), px(8.0));
        let x = if r.right() + gap + card.width < room.width { r.right() + gap } else { (r.left() - gap - card.width).max(least) };
        let y = if self.middle { r.center().y - card.height / 2.0 } else { r.top() };
        point(x.round(), y.min(room.height - card.height - least).max(least).round())
    }
}

/// The card, written again when more is known of the badge.
pub(super) struct Hover {
    pub(super) make: Box<dyn Fn(&mut App) -> Card>,
    pub(super) card: Card,
    pub(super) spot: Spot,
    pub(super) _sub: Subscription,
}

/// A tooltip that shows the card `make` writes, beside the badge at `spot`.
pub(super) fn hover(spot: Spot, make: impl Fn(&mut App) -> Card + Clone + 'static) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |_, cx| {
        let (spot, make, store) = (spot.clone(), make.clone(), store(cx));
        let card = make(cx);
        cx.new(|cx| {
            let sub = cx.observe(&store, |h: &mut Hover, _, cx| {
                h.card = (h.make)(cx);
                cx.notify();
            });
            Hover { make: Box::new(make), card, spot, _sub: sub }
        })
        .into()
    }
}

impl Render for Hover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (card, spot) = (self.card.draw(cx), self.spot.clone());
        let card = card.with_animation("card", Animation::new(Duration::from_millis(120)).with_easing(ease), |d, k| d.opacity(k));
        // A tooltip stands at the mouse: this one takes no room there and puts the card where it belongs.
        canvas(
            move |_, window, cx| {
                let mut card = card.into_any_element();
                let size = card.layout_as_root(AvailableSpace::min_size(), window, cx);
                card.prepaint_at(spot.place(size, window), window, cx);
                card
            },
            |_, mut card, window, cx| card.paint(window, cx),
        )
        .size_0()
    }
}

pub(super) fn rare_line(b: &Badge) -> Option<(String, bool)> {
    let r = b.rare?;
    let hot = r <= 5.0;
    let text = tp(if b.tiered { "badges.rarity.tier" } else { "badges.rarity.badge" }, &[("pct", &number(r))]);
    Some((if hot { format!("{}{text}", t("badges.rarePrefix")) } else { text }, hot))
}

pub(super) fn card_for(b: &Badge, mine: bool, own_hint: Option<String>, big: bool, cx: &mut App) -> Card {
    let progress = b
        .progress
        .as_ref()
        .filter(|pr| mine && !b.top && b.tier == 0 && (b.tiered || jn(pr, "next") != 1.0))
        .map(|pr| {
            let next = if b.tiered { art::tier_name(&b.id, 1, Some(true), cx) } else { String::new() };
            let label = if next.is_empty() { t("badges.progress") } else { tp("badges.toTier", &[("tier", &next)]) };
            let share = if jn(pr, "next") > 0.0 { (jn(pr, "value") / jn(pr, "next")).clamp(0.0, 1.0) as f32 } else { 0.0 };
            (label, share, amount(pr))
        });
    Card {
        q: if b.tier > 0 { art::glow(&b.id, b.tier) } else { art::grey() },
        big: big.then(|| (b.id.clone(), b.tier)),
        name: b.name.clone(),
        tier: tier_line(b, cx),
        how: b.how.clone(),
        progress,
        top: mine && b.tiered && b.top && !b.id.starts_with("service-"),
        rare: rare_line(b),
        earned: b.earned_at.as_deref().map(|d| tp("badges.earnedOn", &[("date", &common::long_date(d, true))])),
        hint: own_hint,
    }
}

/// A displayed badge beside a name (`size` em wide), its card on hover. `owner`: whose it is (an account id), none for yours.
pub fn mini(id: &str, tier: i64, size: f32, owner: Option<&str>, cx: &mut App) -> Stateful<Div> {
    let (bid, owner) = (id.to_owned(), owner.map(str::to_owned));
    let line = art::tier_name(id, tier, None, cx);
    let label = format!("{}{}", art::name(id, "", cx), if line.is_empty() { String::new() } else { format!(" · {line}") });
    let ask = owner.clone();
    let card = move |cx: &mut App| {
        let all = store(cx);
        let all = all.read(cx);
        let of = |v: Option<&Value>| v.and_then(|d| list(d, "badges").iter().find(|x| js(x, "id") == bid)).cloned();
        let general = of(all.mine());
        let found = match &owner {
            Some(o) => of(all.others.get(o).map(|(_, v)| v)),
            None => general.clone(),
        };
        let mut badge = read(found.as_ref().or(general.as_ref()).unwrap_or(&json!({ "id": bid })), general.as_ref(), cx);
        badge.tier = tier;
        if found.is_none() {
            badge.earned_at = None;
        }
        badge.top &= owner.is_none() && found.is_some();
        card_for(&badge, owner.is_none(), None, true, cx)
    };
    let spot = Spot::new(12.0, true);
    let tip = hover(spot.clone(), card);
    div().id(SharedString::from(format!("mini-{id}-{tier}"))).relative().child(spot.mark(px(0.0))).tooltip_show_delay(Duration::ZERO).flex().flex_none().items_center().aria_label(label).child(art::shaded(id, tier, size, false, &[art::Shade { down: 0.0, soft: 3.0, color: black().opacity(0.6) }], cx)).tooltip(move |window, cx| {
        if let Some(o) = &ask {
            store(cx).update(cx, |s, cx| s.load_of(o, cx));
        }
        tip(window, cx)
    })
}

impl Card {
    pub(super) fn draw(&self, cx: &mut App) -> Div {
        let fall = |down: f32, soft: f32, color: Hsla| BoxShadow { offset: point(px(0.0), px(down)), ..light(color, soft) };
        let big = self.big.is_some();
        div()
            .relative()
            .flex()
            .flex_col()
            .border_1()
            .border_color(self.q.opacity(0.55))
            .bg(rgba(0x111317f7))
            .text_color(if hand::own() { c("txt2") } else { rgb(0xc9ced4).into() })
            .when(hand::own(), |d| d.as_float())
            .map(|d| if big { self.beside_name(d, cx).shadow(vec![fall(12.0, 34.0, black().opacity(0.65)), light(self.q.opacity(0.18), 24.0)]) } else { self.of_inventory(d).shadow(vec![fall(10.0, 30.0, black().opacity(0.6))]) })
            // Its upper edge: 3 px in the badge's colour.
            .when(!hand::own(), |d| d.child(div().absolute().top(px(-1.0)).left(px(-1.0)).right(px(-1.0)).h(px(3.0)).overflow_hidden().child(div().h(p(20.0)).when(big, |d| d.rounded(p(6.0))).bg(self.q))))
    }

    /// How many have it (gold when that is few), and since when its owner has.
    fn facts(&self, size: f32) -> impl Iterator<Item = Div> {
        let line = move |color: Hsla, text: &str| div().text_color(color).text_size(p(size)).child(text.to_owned());
        let gold = if hand::own() { c("amber") } else { rgb(0xffd23f).into() };
        let rare = self.rare.as_ref().map(|(text, hot)| line(if *hot { gold } else { quiet() }, text).when(*hot, |d| d.font_weight(FontWeight::BOLD)));
        rare.into_iter().chain(self.earned.as_ref().map(|e| line(quiet(), e)))
    }

    fn top_tier(&self, size: f32) -> Option<Div> {
        self.top.then(|| div().text_color(plain()).font_weight(FontWeight::SEMIBOLD).text_size(p(size)).child(t("badges.topTier")))
    }

    /// The card of a badge beside a name (`.bdg-hover`): the badge big.
    fn beside_name(&self, card: Div, cx: &mut App) -> Div {
        let art = self.big.as_ref().map(|(id, tier)| art::shaded(id, *tier, 96.0 / 12.5, false, &[art::Shade { down: 0.0, soft: 14.0, color: self.q.opacity(0.45) }], cx));
        let words = div()
            .flex()
            .flex_col()
            .gap(p(4.0))
            .min_w_0()
            .child(div().text_color(if hand::own() { c("hi") } else { orbiterm_ui::lit(self.q, 1.3) }).font_weight(FontWeight::BOLD).text_size(p(18.0)).line_height(p(20.7)).child(self.name.clone()))
            .child(div().text_color(quiet()).text_size(p(12.0)).child(self.tier.clone()))
            .children(self.top_tier(12.0));
        card.gap(p(6.0))
            .w(p(300.0))
            .px(p(14.0))
            .pt(p(14.0))
            .pb(p(13.0))
            .rounded(p(6.0))
            .font_family(common::sans())
            .text_size(p(13.0))
            .line_height(relative(1.45))
            .child(div().flex().items_center().gap(p(12.0)).children(art).child(words))
            .when(!self.how.is_empty(), |d| d.child(div().mt(p(2.0)).text_color(plain()).child(self.how.clone())))
            .children(self.facts(12.0))
    }

    /// The inventory's card (`.sc-tip`), as CS:GO's.
    fn of_inventory(&self, card: Div) -> Div {
        card.gap(p(5.0))
            .w(p(280.0))
            .px(p(12.0))
            .pt(p(12.0))
            .pb(p(12.0))
            .font_family(orbiterm_ui::mono())
            .text_size(p(12.0))
            .line_height(relative(1.35))
            .child(div().text_color(if hand::own() { c("hi") } else { orbiterm_ui::lit(self.q, 1.3) }).font_weight(FontWeight::BOLD).text_size(p(15.6)).child(self.name.clone()))
            .child(orbiterm_ui::shape::spaced(&self.tier, 0.04).text_color(quiet()).text_size(p(11.04)))
            .when(!self.how.is_empty(), |d| d.child(div().my(p(3.0)).text_color(plain()).line_height(relative(1.45)).child(self.how.clone())))
            .children(self.progress.as_ref().map(|(label, share, text)| {
                div()
                    .flex()
                    .items_center()
                    .gap(p(8.0))
                    .text_size(p(10.8))
                    .child(div().text_color(quiet()).child(label.clone()))
                    .child(match hand::bar(*share, self.q, hand::RAIL) {
                        Some(own) => div().flex_1().h(p(6.0)).child(own),
                        None => div().flex_1().h(px(4.0)).rounded(px(2.0)).bg(rgb(0x33373d)).child(div().h_full().w(relative(*share)).rounded(px(2.0)).bg(self.q)),
                    })
                    .child(div().text_color(plain()).text_size(p(9.72)).child(text.clone()))
            }))
            .children(self.top_tier(10.8))
            .children(self.facts(10.8))
            .children(self.hint.as_ref().map(|h| div().mt(p(3.0)).text_color(if hand::own() { quiet() } else { rgb(0x6b7179).into() }).text_size(p(10.56)).child(h.clone())))
    }
}
