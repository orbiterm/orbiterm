//! Badges on a profile (badges.js): the badge a person displays (`Showcase`, in the profile's hero) and the inventory under
//! it (`Inventory`), as CS:GO's collectibles: dark tiles with the badge's own colour along the bottom, a card on hover, a
//! menu on a click to display one of yours beside your name, and the Service Medal banner at level 60.
//! `mini` is a small badge beside a name with its card on hover.

mod card;
mod medal;
mod showcase;

pub(crate) use card::{amount};
pub use card::{mini};
pub use showcase::{Showcase};
use card::*;
use medal::*;
use showcase::*;
use crate::badge_art as art;
use crate::common::{self, b as jb, int, list, n as jn, opt, s as js};
use orbiterm_ui::gradient::{self, Far};
use orbiterm_ui::hand::{self, Column, Looks};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, t, tp};
use orbiterm_ui::ease::{ease, ease_out};
use orbiterm_ui::notice::light;
use orbiterm_ui::{c, em, menu, online};
use orbiterm_ui_moments::words;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};


const MUTED: u32 = 0x8b929b;
const BODY: u32 = 0xe6e8eb;

/// The colour of the quiet words, and of the plain ones: the badges have their own, as in the game, the two themes keep theirs.
fn quiet() -> Hsla {
    if hand::own() { c("txt3") } else { rgb(MUTED).into() }
}

fn plain() -> Hsla {
    if hand::own() { c("txt") } else { rgb(BODY).into() }
}

/// A CSS px as the em of the app's 12.5 pt text.
fn p(px: f32) -> Rems {
    em(px / 12.5)
}

// ---------- the shared store ----------

type Pick = Rc<dyn Fn(Option<String>, &mut Window, &mut App)>;

/// What every badge view of a window reads: yours (`GET v1/badges`) and the others' that were asked for.
pub struct Store {
    mine: Option<Value>,
    mine_asked: bool,
    others: HashMap<String, (Instant, Value)>,
    asked: HashMap<String, Instant>,
    /// The badge picked while the profile is being edited and not saved yet (`Some(None)`: none picked).
    preview: Option<Option<String>>,
    picker: Option<Pick>,
    /// A badge just put on display drops into its slot.
    landing: Option<(String, Instant)>,
    _live: Option<Subscription>,
}

/// How long the landing lasts; its hit (`LAND_HIT`) is the hit of its sound.
const LAND: f32 = 1.2;
const LAND_HIT: f32 = 0.36;
/// When the last of it is over: the light that crosses the slot.
const LANDED: f32 = 1.4;

struct Handle(Entity<Store>);
impl Global for Handle {}

pub fn store(cx: &mut App) -> Entity<Store> {
    if let Some(h) = cx.try_global::<Handle>() {
        return h.0.clone();
    }
    let e = cx.new(|cx| Store {
        mine: None,
        mine_asked: false,
        others: HashMap::new(),
        asked: HashMap::new(),
        preview: None,
        picker: None,
        landing: None,
        _live: common::on_live(cx, |s: &mut Store, kind, ev, cx| {
            if matches!(kind, "badge" | "badge_featured" | "hello") || kind == "account" && js(ev, "event") != "devices" {
                s.load_mine(cx);
            }
        }),
    });
    cx.set_global(Handle(e.clone()));
    art::refresh(cx);
    e
}

impl Store {
    fn shown(&self) -> Option<String> {
        match &self.preview {
            Some(p) => p.clone(),
            None => self.mine.as_ref().and_then(|m| opt(m, "featured")),
        }
    }

    pub fn mine(&self) -> Option<&Value> {
        self.mine.as_ref()
    }

    /// The badge beside your name: its id and tier.
    pub fn displayed(&self) -> Option<(String, i64)> {
        let m = self.mine.as_ref()?;
        let id = opt(m, "featured")?;
        let tier = list(m, "badges").iter().find(|b| js(b, "id") == id).map(|b| int(b, "tier"))?;
        (tier > 0).then_some((id, tier))
    }

    /// When `id` was put on display, while it lands.
    pub fn landing(&self, id: &str) -> Option<Instant> {
        self.landing.as_ref().filter(|(l, at)| l == id && at.elapsed().as_secs_f32() < LANDED + 0.1).map(|(_, at)| *at)
    }

    /// Asks for yours once.
    pub fn want_mine(&mut self, cx: &mut Context<Self>) {
        if !self.mine_asked {
            self.load_mine(cx);
        }
    }

    /// Asks for yours again.
    pub fn load_mine(&mut self, cx: &mut Context<Self>) {
        self.mine_asked = true;
        let task = online::ask(cx, orbiterm_cloud::badges::mine);
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            let _ = this.update(cx, |s, cx| match answer {
                Ok(v) => {
                    s.mine = Some(v);
                    cx.notify();
                }
                Err(_) => s.mine_asked = s.mine.is_some(),
            });
        })
        .detach();
    }

    /// Somebody else's, kept for a minute.
    pub fn load_of(&mut self, owner: &str, cx: &mut Context<Self>) {
        if self.others.get(owner).is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(60)) || self.asked.get(owner).is_some_and(|at| at.elapsed() < Duration::from_secs(10)) {
            return;
        }
        self.asked.insert(owner.to_owned(), Instant::now());
        let id = owner.to_owned();
        let task = {
            let id = id.clone();
            online::ask(cx, move |c| orbiterm_cloud::badges::of(c, &id))
        };
        cx.spawn(async move |this, cx| {
            let v = match task.await {
                Ok(v) => v,
                Err(e) => json!({ "error": e.message() }),
            };
            let _ = this.update(cx, |s, cx| {
                s.others.insert(id, (Instant::now(), v));
                cx.notify();
            });
        })
        .detach();
    }

    /// Badges already fetched (the profile screen's answer).
    pub fn ingest(&mut self, owner: &str, data: Value, cx: &mut Context<Self>) {
        if owner == "me" {
            self.mine = Some(data);
        } else {
            self.others.insert(owner.to_owned(), (Instant::now(), data));
        }
        cx.notify();
    }

    /// The badge picked in the profile editor and not saved yet (`None`: none picked, the saved one shows); `picker` takes a
    /// pick made on the page (menu), else the page displays it at once.
    pub fn set_preview(&mut self, preview: Option<Option<String>>, picker: Option<Pick>, cx: &mut Context<Self>) {
        self.preview = preview;
        self.picker = picker;
        cx.notify();
    }

    /// Displays one of yours beside your name (`None`: none); done once the server has answered.
    pub fn feature(&mut self, id: Option<String>, quiet: bool, cx: &mut Context<Self>) -> Task<()> {
        let name = id.as_deref().and_then(|i| self.mine.as_ref().map(|m| (i, m))).and_then(|(i, m)| list(m, "badges").iter().find(|b| js(b, "id") == i).map(|b| art::name(&js(b, "id"), &js(b, "name"), cx)));
        let want = id.clone();
        let task = online::ask(cx, move |c| orbiterm_cloud::badges::feature(c, want.as_deref()));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| match r {
                Ok(v) => {
                    let featured = opt(&v, "featured");
                    if let Some(m) = s.mine.as_mut() {
                        m["featured"] = featured.clone().map_or(Value::Null, Value::String);
                    }
                    if let Some(id) = &featured {
                        s.landing = Some((id.clone(), Instant::now()));
                        // Quieter than the moments' own, as the reveal of a badge.
                        orbiterm_ui::sound::sample("badge-equip", 0.65, 0.0);
                    }
                    if !quiet {
                        orbiterm_ui::layer::toast(if featured.is_some() { tp("badges.toast.shown", &[("name", &name.unwrap_or_else(|| t("badges.toast.yourBadge")))]) } else { t("badges.toast.hidden") }, cx);
                    }
                    cx.notify();
                }
                Err(e) => {
                    if !quiet {
                        orbiterm_ui::layer::toast_error(if e.message() == "not_yours" { t("badges.toast.notEarned") } else { t("badges.toast.failed") }, cx);
                    }
                }
            });
        })
    }
}

// ---------- the menu ----------

type OpenMenu = Option<(Entity<menu::Menu>, Subscription)>;

/// What a click on one of yours offers: to display it, or to stop. The profile editor takes the pick while it is open.
fn display_item(b: &Badge, cx: &mut App) -> menu::Item {
    let store = store(cx);
    let all = store.read(cx);
    if b.tier == 0 {
        return menu::Item::off(tp("badges.menu.locked", &[("how", &b.how)]).into());
    }
    let off = all.shown().as_deref() == Some(&b.id);
    let pick = (!off).then(|| b.id.clone());
    let picker = all.picker.clone();
    menu::Item::new(t(if off { "badges.menu.off" } else { "badges.menu.on" }), move |window, cx| match &picker {
        Some(f) => f(pick.clone(), window, cx),
        None => store.update(cx, |s, cx| s.feature(pick.clone(), false, cx)).detach(),
    })
}

/// Opens a menu of one line kept in `slot` of the view.
fn open_menu<V: 'static>(slot: fn(&mut V) -> &mut OpenMenu, view: &mut V, item: menu::Item, at: Point<Pixels>, window: &mut Window, cx: &mut Context<V>) {
    let m = menu::Menu::open(vec![item], at, window, cx);
    let sub = cx.subscribe(&m, move |this, _, _: &DismissEvent, cx| {
        *slot(this) = None;
        cx.notify();
    });
    *slot(view) = Some((m, sub));
    cx.notify();
}

// ---------- the inventory ----------

/// What the inventory asks of the window around it.
pub enum InventoryEvent {
    /// "sign in" on a guest's page.
    SignIn,
}

/// Something the page puts into the inventory's box.
type Part = Rc<dyn Fn(f32, &mut Window, &mut App) -> Option<AnyElement>>;

pub struct Inventory {
    owner: String,
    is_self: bool,
    store: Entity<Store>,
    menu: OpenMenu,
    medal: Entity<Medal>,
    width: Rc<Cell<f32>>,
    /// Stands at the end of the heading's line (who sees the badges).
    pub head: Option<Part>,
    /// Whether the content is dimmed: only you see it.
    pub dim: bool,
    /// The star on the one displayed, with its light.
    star: words::Shelf,
    _sub: Subscription,
}

impl EventEmitter<InventoryEvent> for Inventory {}

impl Inventory {
    pub fn new(owner: &str, is_self: bool, cx: &mut Context<Self>) -> Self {
        let is_self = is_self || owner == "me";
        let store = store(cx);
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        let owner = owner.to_owned();
        // Somebody else's come with their profile (`ingest`).
        if is_self {
            store.update(cx, |s, cx| s.want_mine(cx));
        }
        let medal = cx.new(|cx| Medal::new(store.clone(), cx));
        Inventory { owner, is_self, store, menu: None, medal, width: Rc::default(), head: None, dim: false, star: Default::default(), _sub: sub }
    }

    pub fn ingest(&mut self, data: Value, cx: &mut Context<Self>) {
        let owner = if self.is_self { "me".to_owned() } else { self.owner.clone() };
        self.store.update(cx, |s, cx| s.ingest(&owner, data, cx));
    }

    fn tile(&self, b: Badge, star: Option<AnyElement>, interactive: bool, cx: &mut Context<Self>) -> AnyElement {
        let shown = star.is_some();
        let q = art::glow(&b.id, b.tier);
        let line = tier_line(&b, cx);
        let rare = b.rare.is_some_and(|r| r <= 5.0);
        let aria = tp(if shown { "badges.item.ariaShown" } else { "badges.item.aria" }, &[("name", &b.name), ("tier", &line)]);
        let landed = self.store.read(cx).landing(&b.id).filter(|_| self.is_self && !cx.reduce_motion());
        let (b1, b2, b3, is_self) = (b.clone(), b.clone(), b.clone(), self.is_self);
        let spot = Spot::new(10.0, false);
        let tile = div()
            .id(SharedString::from(format!("tile-{}", b.id)))
            .group("tile")
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .gap(p(2.0))
            .min_w_0()
            .px(p(6.0))
            .pt(p(8.0))
            .pb(p(11.0))
            .overflow_hidden()
            .rounded(p(2.0))
            .border_1()
            .map(|d| {
                if hand::own() {
                    let (line, ground) = if shown { (hand::on(), hand::pick(0.0)) } else { (transparent_black(), transparent_black()) };
                    return d.border_color(line).bg(ground).hover(move |s| if shown { s } else { s.border_color(orbiterm_ui::hair()).bg(hand::touch(0.0)) });
                }
                d.border_color(if shown { q.opacity(0.9) } else { rgb(0x2c3036).into() })
                    .bg(linear_gradient(180.0, linear_color_stop(rgb(0x2a2e35), 0.0), linear_color_stop(rgb(0x1b1e23), 1.0)))
                    .hover(move |s| s.border_color(q.opacity(0.85)).bg(linear_gradient(180.0, linear_color_stop(rgb(0x343943), 0.0), linear_color_stop(rgb(0x1f2228), 1.0))))
                    .child(gradient::spot(q.opacity(0.22), (0.5, 0.36), Far::Corner, 0.62))
                    .when(shown, |d| d.child(div().absolute().inset_0().border_1().border_color(q.opacity(0.5))))
            })
            .child(div().flex_none().h(p(70.0)).flex().items_center().justify_center().child(art::shaded(&b.id, b.tier, 68.0 / 12.5, false, &[art::Shade { down: 4.0, soft: 6.0, color: black().opacity(0.55) }], cx).group_hover("tile", |s| s.size(p(68.0 * hand::either(1.07, 1.0))))))
            .child(div().w_full().text_color(if hand::own() { c("hi") } else { plain() }).font_family(common::sans()).font_weight(hand::either(FontWeight::SEMIBOLD, FontWeight::BOLD)).text_size(p(13.0)).text_center().line_height(p(16.0)).child(b.name.clone()))
            .child(div().w_full().text_color(art::bright(q)).font_family(common::sans()).font_weight(FontWeight::SEMIBOLD).text_size(p(12.0)).text_center().line_height(p(16.0)).child(line))
            .children(star.map(|star| div().absolute().top(p(5.0)).right(p(7.0)).child(star)))
            .when(rare && hand::own(), |d| d.child(div().absolute().top(p(6.0)).left(p(6.0)).text_color(c("amber")).text_size(p(10.0)).line_height(p(14.0)).font_weight(FontWeight::BOLD).child(t("badges.rareTag"))))
            .when(rare && !hand::own(), |d| d.child(div().absolute().top(p(6.0)).left(p(6.0)).px(p(4.0)).bg(q.opacity(0.3)).text_color(white()).text_size(p(8.06)).line_height(p(18.0)).font_weight(FontWeight::EXTRA_BOLD).child(orbiterm_ui::shape::spaced(&t("badges.rareTag"), 0.12))))
            .when(!hand::own(), |d| d.child(div().absolute().left_0().right_0().bottom_0().h(px(3.0)).bg(q).shadow(vec![light(q.opacity(0.8), 10.0)])))
            .child(spot.mark(px(1.0)))
            .tooltip_show_delay(Duration::ZERO)
            .tooltip(hover(spot, move |cx| {
                let shown = is_self && store(cx).read(cx).shown().as_deref() == Some(&b3.id);
                card_for(&b3, is_self, interactive.then(|| t(if shown { "badges.tip.stop" } else { "badges.tip.display" })), false, cx)
            }))
            .when(interactive, |d| {
                d.role(Role::Button)
                    .aria_label(aria)
                    .tab_index(0)
                    .focus_visible(|s| s.border_color(c("accent")))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                        let item = display_item(&b1, cx);
                        open_menu(|i: &mut Inventory| &mut i.menu, this, item, ev.position() + point(px(0.0), px(4.0)), window, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            let item = display_item(&b2, cx);
                            open_menu(|i: &mut Inventory| &mut i.menu, this, item, ev.position, window, cx);
                        }),
                    )
            });
        match landed {
            // The one just put on display lights up as it lands in its slot.
            Some(at) => tile
                .with_animation(ElementId::Name(format!("just-{at:?}").into()), Animation::new(Duration::from_secs_f32(LANDED)), move |d, k| {
                    // cloud.css `sc-just`: a ring goes out from it and its inside glows once.
                    let k = k * LANDED - LAND_HIT;
                    let left = if k < 0.0 { 0.0 } else { 1.0 - ease_out(k.min(1.0)) };
                    let ring = BoxShadow { color: q.opacity(0.9 * left), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(14.0 * (1.0 - left)), inset: false };
                    let inside = BoxShadow { inset: true, ..light(q.opacity(0.6 * left), 40.0 * left) };
                    d.shadow(vec![ring]).child(div().absolute().inset_0().shadow(vec![inside]))
                })
                .into_any_element(),
            None => tile.into_any_element(),
        }
    }

    fn guest(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(p(10.0))
            .px(p(12.0))
            .py(p(10.0))
            .mb(p(14.0))
            .rounded(p(8.0))
            .border_1()
            .border_dashed()
            .border_color(hand::rim(hand::either(0.45, 0.1)))
            .text_color(c("txt2"))
            .font_family(common::sans())
            .child(div().min_w_0().child(common::rich(&t("badges.guest"), FontWeight::BOLD)))
            .child(orbiterm_ui::controls::button("bdg-signin", t("badges.signIn"), orbiterm_ui::controls::Look::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(InventoryEvent::SignIn))))
    }
}

impl Render for Inventory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (wide, is_self) = (self.width.get(), self.is_self);
        let one = p(1.0).to_pixels(window.rem_size()).as_f32();
        let gold = if hand::own() { c("amber") } else { rgb(0xffd23f).into() };
        let look = || words::Look { family: common::sans(), size: 13.0 * one, weight: FontWeight::NORMAL, apart: 0.0, tall: 18.0 / 13.0, shades: if hand::own() { Vec::new() } else { vec![words::Shade { down: 0.0, blur: 6.0 * one, color: gold.opacity(0.8) }] }, blur: 0.0, fine: 1.0 };
        let star = self.star.words(("star", 0), &[("★".to_owned(), gold)], look, one, window).view(words::Pose::default());
        let mut star = Some(star.into_any_element());
        let all = self.store.read(cx);
        let mine = all.mine();
        let data = if is_self { mine } else { all.others.get(&self.owner).map(|(_, v)| v) };
        let note = |text: String| div().px(p(8.0)).py(p(18.0)).text_color(c("dim")).font_family(common::sans()).child(text);
        // The page puts it in a box; in the two themes its title stands in that box's frame, so it brings the box itself.
        let column = Column::of_page(hand::on());
        let boxed = |inside: Div, head: Option<Div>| match head {
            _ if !hand::own() => inside,
            Some(head) => column.boxed().px(p(20.0)).pb(p(16.0)).child(head).child(inside),
            None => crate::stats::boxed(hand::on()).px(p(20.0)).pt(p(14.0)).pb(p(16.0)).child(inside),
        };
        let root = div().relative().flex().flex_col().min_w_0().child(common::measure(&self.width));
        let Some(data) = data else { return boxed(root.child(note(t("badges.loading"))), None) };
        if data.get("error").is_some() {
            return boxed(root.child(note(t("badges.unavailable"))), None);
        }
        let signed_in = data.get("signedIn").and_then(Value::as_bool) != Some(false);
        let shown = if is_self { all.shown() } else { opt(data, "featured") };
        let raw: Vec<(Value, Option<Value>)> = list(data, "badges")
            .iter()
            .filter(|b| int(b, "tier") > 0)
            .map(|b| (b.clone(), mine.and_then(|m| list(m, "badges").iter().find(|x| js(x, "id") == js(b, "id"))).cloned()))
            .collect();
        let up_next = if is_self { crate::stats::up_next(mine.cloned().as_ref(), wide, cx) } else { None };
        let mut badges: Vec<Badge> = raw.iter().map(|(b, general)| read(b, general.as_ref(), cx)).collect();
        badges.sort_by(|a, b| a.rare.unwrap_or(100.0).total_cmp(&b.rare.unwrap_or(100.0)));
        let n = badges.len();
        let hint = (n > 0 && signed_in).then(|| t(if is_self { "badges.hintMine" } else { "badges.hintTheirs" }));
        let head = self.head.clone().and_then(|h| h(wide, window, cx));
        let title = tp("badges.title", &[("n", &n.to_string())]);
        // With the pill of who sees them all stand on one middle, else on one line.
        let usual = |hint: Option<String>, head: Option<AnyElement>| div()
            .flex()
            .map(|d| if head.is_some() { d.items_center().gap(p(8.0)) } else { d.items_end().gap(p(12.0)) })
            .mb(p(14.0))
            .child(orbiterm_ui::shape::spaced(&title, 0.16).text_color(c("accent")).font_family(orbiterm_ui::mono()).font_weight(FontWeight::BOLD).text_size(p(11.0)).line_height(p(14.0)))
            .child(div().flex_1().min_w_0().min_h(p(18.0)).text_color(c("txt3")).font_family(common::sans()).text_size(p(13.0)).line_height(p(18.0)).children(hint))
            .children(head);
        let (over, bar) = if hand::own() { (Some(column.head_with(&title, hint.map(IntoElement::into_any_element), head).mb(p(10.0))), None) } else { (None, Some(usual(hint, head))) };
        let guest = (is_self && !signed_in).then(|| self.guest(cx));
        // As many columns as fit, each at least 124 wide.
        let columns = ((wide + 8.0) / 132.0).floor().max(1.0) as u16;
        let tiles: Vec<AnyElement> = badges.into_iter().map(|b| (shown.as_deref() == Some(&b.id), b)).map(|(shown, b)| self.tile(b, star.take_if(|_| shown), is_self && signed_in, cx)).collect();
        let body = if !tiles.is_empty() {
            Some(div().grid().grid_cols(columns).gap(p(hand::either(8.0, 4.0))).children(tiles))
        } else if signed_in {
            Some(note(t(if is_self { "badges.noneYet" } else { "badges.none" })))
        } else {
            None
        };
        let inside = root
            .children(guest)
            .when(is_self, |d| d.child(self.medal.clone()))
            .children(bar)
            .child(div().opacity(if self.dim { 0.42 } else { 1.0 }).transition(orbiterm_ui::motion::ms(200).calm()).children(up_next).when(wide > 0.0, |d| d.children(body)))
            .children(self.menu.as_ref().map(|(m, _)| m.clone()));
        boxed(inside, over)
    }
}
