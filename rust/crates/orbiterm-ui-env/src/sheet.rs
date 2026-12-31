//! The Share sheet (Swift EnvShareSheet): pick friends, pick files and names, share; then what went and to whom.

use crate::kit::{self, Kind, Lap, Move, Orbit, Size, Step, Tile, btn, ic, os, r, sans};
use crate::{hub, icons};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_env::kit::{self as ek, Role as Part};
use orbiterm_env::share_sheet::{FileRow, SheetState, ShareSheetModel, Stage};
use orbiterm_env::streamer;
use orbiterm_env::types::EnvPerson;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::{c, ca, hair, layer, line, mix, one_line, shape, sysmono as mono, tip};
use std::sync::Arc;

struct Sheet {
    model: Arc<ShareSheetModel>,
    search: Entity<InputState>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _subs: Vec<Subscription>,
}

pub fn open(folder: &str, window: &mut Window, cx: &mut App) {
    let model = ShareSheetModel::new(&crate::sync(cx), folder);
    let view = cx.new(|cx| Sheet::new(model, window, cx));
    // Not the plain one: a click beside it must not throw the choices away, nor hide a share on its way.
    layer::sheet_bare(view, window, cx);
}

/// What a sheet of this crate stands on: the window behind it, dimmed.
pub(crate) fn backdrop() -> Div {
    div().absolute().inset_0().flex().items_center().justify_center().occlude().bg(hand::scrim(black().opacity(0.55)))
}

/// Its frame, `w` by `h` rem where the window has the room.
/// A sheet of the env screens; `share`: with the share sheet's light.
pub(crate) fn window(w: f32, h: f32, share: bool) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .w(r(w))
        .max_w(relative(0.96))
        .h(r(h))
        .max_h(relative(0.96))
        .rounded(r(0.875))
        .overflow_hidden()
        .border_1()
        .border_color(line())
        .bg(kit::win_bottom())
        .shadow_lg()
        .as_float()
        .font_family(sans())
        .text_size(r(0.8125))
        .line_height(kit::lines(0.0, 1.45))
        .text_color(c("txt"))
        .when(!hand::own(), |d| d.child(kit::sheet_ground(w, 0.8125, share)))
}

impl Focusable for Sheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Nothing to choose from, and why.
fn empty(text: String, svg: Option<&'static str>) -> AnyElement {
    if !cfg!(windows) {
        return div().text_color(c("txt2")).child(text).into_any_element();
    }
    let icon = svg.map(|svg| div().flex_none().pt(r(0.125)).child(ic(svg, 0.75, c("txt3"))));
    div().flex().gap(r(0.5)).pt(r(0.625)).px(r(0.25)).text_size(r(0.75)).text_color(c("txt3")).children(icon).child(div().min_w_0().child(text)).into_any_element()
}

fn foot() -> Div {
    div().flex().flex_none().items_center().gap(r(1.0)).pt(r(0.875)).pb(r(1.0)).px(r(1.5)).rounded_b(r(0.8125)).border_t_1().border_color(hand::either(hair(), line())).when(!hand::own(), |d| d.bg(ca("deep", 0.22)))
}

impl Sheet {
    fn new(model: Arc<ShareSheetModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("env.share.sheet.search")));
        let env = crate::rev_source(cx);
        let me = cx.weak_entity();
        let subs = vec![
            cx.observe(&env, |_, _, cx| cx.notify()),
            cx.subscribe_in(&search, window, |this, state, event: &InputEvent, _, cx| match event {
                InputEvent::Change => this.model.set_query(&state.read(cx).value()),
                InputEvent::PressEnter { .. } => this.model.go(),
                _ => {}
            }),
            // Before the app's own find: Cmd+F looks for a friend here.
            cx.intercept_keystrokes(move |ev, window, cx| {
                let k = &ev.keystroke;
                if k.key != "f" || !k.modifiers.secondary(cx) || k.modifiers.number_of_modifiers() != 1 {
                    return;
                }
                let Some(this) = me.upgrade() else { return };
                let this = this.read(cx);
                if this.focus.contains_focused(window, cx) && this.model.state().stage != Stage::Shared {
                    this.search.focus_handle(cx).focus(window, cx);
                    cx.stop_propagation();
                }
            }),
        ];
        Sheet { model, search, focus: cx.focus_handle(), scroll: ScrollHandle::new(), _subs: subs }
    }

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if k.modifiers.platform || k.modifiers.control || k.modifiers.alt || k.modifiers.function {
            return;
        }
        let stage = self.model.state().stage;
        match k.key.as_str() {
            // It stays while it shares.
            "escape" if stage != Stage::Sharing => window.defer(cx, layer::close_sheet),
            // On a button, Return is that button's.
            "enter" if self.focus.is_focused(window) => {
                if stage == Stage::Shared {
                    window.defer(cx, layer::close_sheet);
                } else {
                    self.model.go();
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    // ---------- choosing ----------

    fn picking(&self, st: &SheetState, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let sharing = st.stage == Stage::Sharing;
        let seats: Vec<(EnvPerson, bool)> = st.me.iter().chain(&st.picked).map(|p| (p.clone(), false)).collect();
        let letter = ek::tile_letter(&st.title);
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(r(1.25))
            .pt(r(1.25))
            .pl(r(1.25))
            .pr(r(1.5))
            .pb(r(0.5))
            .child(Orbit { letter: &letter, variant: st.variant, seats: &seats, width: 8.5, lit: sharing, ember: if sharing { Lap::Fast } else { Lap::Off }, ..Default::default() }.draw())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(kit::title(t(if sharing { "env.share.sheet.sharing" } else { "env.share.sheet.title" }), 1.375, 1.125).line_height(relative(1.25)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(r(0.5))
                            .pt(r(0.375))
                            .child(kit::tile(&letter, st.variant, 1.25, Tile::Normal))
                            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(kit::name_ink()).child(st.title.clone()))
                            .child(kit::folder(st.folder.clone()).font_weight(FontWeight::MEDIUM).text_color(c("txt3"))),
                    ),
            );
        let body = div()
            .id("share-body")
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .scroll_bar(orbiterm_ui::scroll::NONE)
            .pt(r(0.5))
            .px(r(1.5))
            .pb(r(1.25))
            .child(self.friends(st, self.search.focus_handle(cx).is_focused(window), cx))
            .child(self.files(st));
        let body = kit::turning_on("share-dim", sharing, Move::Out(0.2), |k, _| body.when(k > 0.0, |d| d.opacity(1.0 - hand::either(0.5, 0.4) * k)).into_any_element());
        let mut out = vec![head.into_any_element(), body.into_any_element()];
        if st.stage == Stage::Failed
            && let Some(e) = &st.error
        {
            let offline = !crate::sync(cx).online() || e.key == "env.share.err.offline";
            let (title, text) = if offline { (t("env.share.sheet.offline.title"), "env.share.sheet.offline.text") } else { (e.render(), "env.share.sheet.failed.text") };
            let band = div()
                    .id("share-trouble")
                    .role(Role::Alert)
                    .aria_label(format!("{title} {}", t(text)))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(r(0.75))
                    .mx(r(1.5))
                    .mb(r(0.25))
                    .py(r(0.625))
                    .pl(r(0.625))
                    .pr(r(0.75))
                    .rounded(r(0.75))
                    .border_1()
                    .map(|d| if hand::own() { d.relative().border_color(transparent_black()).child(kit::dashes(1.0, None, c("red"), [3.0, 3.0])) } else { d.border_color(ca("red", 0.34)).bg(ca("red", 0.1)) })
                    .child(kit::bubble(if offline { icons::OFFLINE } else { icons::WARN }, "red", c(hand::either("red-soft", "red"))))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(hand::either(c("hi"), c("red"))).child(title))
                            .child(div().text_size(r(0.75)).text_color(c("txt2")).child(t(text))),
                    );
            out.push(if cfg!(windows) { kit::risen("share-trouble-in", Move::Glide(0.2), 0.0, band).into_any_element() } else { band.into_any_element() });
        }
        out.push(self.answers(st, sharing).into_any_element());
        if sharing && !hand::own() {
            out.push(beam());
        }
        out
    }

    fn friends(&self, st: &SheetState, here: bool, cx: &mut Context<Self>) -> Div {
        let find = (st.friend_count > 0 || cfg!(windows)).then(|| {
            let hint = if cfg!(target_os = "macos") { "\u{2318}F" } else { "Ctrl+F" };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(r(0.75))
                .child(div().text_size(r(0.75)).text_color(c("txt3")).child(kit::count("env.share.picker.count", st.friend_count)))
                .child(kit::search(Input::new(&self.search), st.query.is_empty().then(|| hint.to_owned()), here).w(r(13.0)))
                .into_any_element()
        });
        let quiet = |text: String| empty(text, Some(icons::INFO));
        let list = if st.friend_count == 0 {
            quiet(t("env.share.sheet.noFriends"))
        } else if st.friends.is_empty() {
            empty(tp("env.share.picker.none", &[("query", &st.query)]), None)
        } else {
            let tiles: Vec<AnyElement> = st
                .friends
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let (m, id) = (self.model.clone(), p.id.clone());
                    kit::friend(("share-friend", i), p, st.chosen.contains(&p.id), cx, move |_, _| m.toggle_friend(&id)).into_any_element()
                })
                .collect();
            div().grid().grid_cols(if cfg!(windows) { 3 } else { 4 }).gap(r(0.5)).children(tiles).into_any_element()
        };
        div().child(kit::part(t("env.share.sheet.friends"), &tp("env.share.sheet.chosen", &[("count", &st.chosen.len().to_string())]), find).pt(r(1.125))).child(list)
    }

    fn files(&self, st: &SheetState) -> Div {
        let mut goes = kit::count("env.share.sheet.going", st.going);
        if st.mine > 0 {
            goes += &format!(" \u{b7} {}", kit::count("env.share.sheet.file.onlyMe", st.mine));
        }
        let right = (!st.files.is_empty()).then(|| one_line(goes).text_size(r(0.75)).text_color(c("txt3")).into_any_element());
        let ticked = st.files.iter().filter(|f| f.ticked).count();
        let list = if st.loading {
            div().py(r(0.5)).child(kit::spinner(0.875, c("txt2"))).into_any_element()
        } else if st.files.is_empty() {
            empty(t("env.share.sheet.noFiles"), Some(icons::INFO))
        } else {
            kit::card(st.files.iter().enumerate().map(|(i, f)| self.file(i, i + 1 == st.files.len(), f, st.locked)).collect()).into_any_element()
        };
        div().child(kit::part(t("env.share.sheet.files"), &format!("{ticked} / {}", st.files.len()), right).pt(r(1.5))).child(list)
    }

    fn file(&self, i: usize, last: bool, f: &FileRow, locked: bool) -> AnyElement {
        let shown = streamer::alias_path(&f.path);
        let (row, fold) = (self.model.clone(), self.model.clone());
        let (path, path2) = (f.path.clone(), f.path.clone());
        let names = kit::count("env.variables", f.vars.len());
        let quiet = |svg: &'static str, color: Hsla, text: String| div().flex().flex_none().items_center().gap(r(0.3125)).text_size(r(0.75)).text_color(color).child(ic(svg, os(0.6875, 0.75), color)).child(text);
        let line = kit::ends(div(), i == 0, last && !f.open)
            .id(("share-file", i))
            .role(Role::CheckBox)
            .aria_label(shown.clone())
            .aria_toggled(kit::toggled(f.ticked))
            .flex()
            .items_center()
            .gap(r(0.75))
            .min_h(r(2.875))
            .py(r(0.375))
            .pl(r(1.0))
            .pr(r(0.75))
            .when(!locked, |d| {
                d.cursor(shape::pointer())
                    .tab_index(0)
                    .focus_visible(|s| s.bg(hand::touch(0.2)))
                    .hover(|s| s.bg(hand::either(ca("txt", 0.035), hand::touch(0.0))))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(move |_, _, _| row.toggle_file(&path))
            })
            .child(kit::tick(f.ticked, false))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(kit::path(&shown, hand::either(c("txt3"), c("sky")), if f.ticked { kit::name_ink() } else { hand::either(c("txt2"), c("txt3")) }))
                    .when(f.prod, |d| d.child(quiet(icons::WARN, c("amber"), t("env.share.sheet.file.prodHint")).pt(r(0.25)))),
            )
            .when(f.mine() > 0, |d| d.child(quiet(icons::LOCK, c("txt3"), kit::count("env.share.sheet.file.onlyMe", f.mine()))))
            .child(
                div()
                    .id(("share-names", i))
                    .role(Role::Button)
                    .aria_label(names.clone())
                    .aria_expanded(f.open)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(r(0.3125))
                    .h(r(1.625))
                    .pl(r(0.625))
                    .pr(r(0.5))
                    .rounded_full()
                    .text_size(r(0.75))
                    .font_weight(hand::either(FontWeight::SEMIBOLD, FontWeight::NORMAL))
                    .text_color(hand::either(c("accent-soft"), c("txt2")))
                    .when(!locked, |d| {
                        d.cursor(shape::pointer())
                            .tab_index(0)
                            .focus_visible(|s| s.bg(hand::touch(0.25)))
                            .hover(|s| if hand::own() { s.text_color(hand::on()) } else { s.bg(hand::touch(0.12)).text_color(c("hi")) })
                            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                            .on_click(move |_, _, cx| {
                                // Not a tick of the row under it.
                                cx.stop_propagation();
                                fold.toggle_open(&path2);
                            })
                    })
                    .child(names)
                    .child(kit::turning_on("share-chevron", f.open, Move::Glide(0.24), |k, _| {
                        let sign = if hand::own() { orbiterm_ui::picture(icons::CHEVRON_DOWN).size(r(0.5)) } else { ic(icons::CHEVRON_DOWN, if cfg!(windows) { 0.6875 } else { 0.875 }, c("accent-soft")) };
                        sign.with_transformation(Transformation::rotate(percentage(k / 2.0))).into_any_element()
                    })),
            );
        let names = if f.open || cfg!(target_os = "macos") { f.vars.iter().enumerate().map(|(j, v)| self.name(i, j, f, v, locked)).collect() } else { Vec::new() };
        let open = kit::unfold(("share-open", i), f.open, Move::Glide(0.24), kit::Opens::Stands, |_| {
            div()
                .flex()
                .flex_col()
                .gap(r(0.5))
                .pt(r(0.125))
                .pl(r(2.875))
                .pr(r(1.0))
                .pb(r(0.875))
                .child(div().text_size(r(0.75)).text_color(c("txt3")).child(t("env.share.sheet.namesHint")))
                .child(div().flex().flex_wrap().gap(r(0.375)).when(hand::own(), |d| d.gap_x(r(1.0)).gap_y(r(0.125))).children(names))
                .into_any_element()
        });
        div().child(line).child(open).into_any_element()
    }

    /// A name: lit, it goes to the share; dashed with a lock, it stays here. One the share can't carry always stays.
    fn name(&self, i: usize, j: usize, f: &FileRow, v: &orbiterm_env::share_sheet::VarRow, locked: bool) -> AnyElement {
        let goes = v.goes();
        let shown = streamer::alias_name(&v.name);
        let state = if goes { t("env.kit.name.shared") } else { t(&ek::os_key("env.kit.name.onlyMe")) };
        let (m, path, name) = (self.model.clone(), f.path.clone(), v.name.clone());
        let ok = v.ok;
        let refused = move || tip(tp("env.share.err.badVar", &[("key", &streamer::alias_name(&v.name))]));
        if hand::own() {
            let word = div()
                .id(ElementId::Name(format!("share-name-{i}-{j}").into()))
                .role(Role::CheckBox)
                .aria_label(format!("{shown}, {state}"))
                .aria_toggled(kit::toggled(goes))
                .flex()
                .flex_none()
                .items_center()
                .gap(r(0.375))
                .h(r(1.5))
                .text_size(r(0.75))
                .text_color(c(if goes { "violet" } else { "txt3" }))
                .children(hand::check(goes))
                .child(shown);
            return match () {
                () if !ok => word.opacity(0.6).tooltip(refused()),
                () if locked => word,
                () => word
                    .cursor(shape::pointer())
                    .tab_index(0)
                    .focus_visible(|s| s.text_color(hand::on()))
                    .hover(|s| s.text_color(hand::on()))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(move |_, _, _| m.toggle_var(&path, &name)),
            }
            .into_any_element();
        }
        kit::turning_on(ElementId::Name(format!("share-name-lit-{i}-{j}").into()), goes, Move::InOut(0.12), move |lit, _| {
        let color = mix(c("txt3"), c("accent-pale"), lit);
        div()
            .id(ElementId::Name(format!("share-name-{i}-{j}").into()))
            .role(Role::CheckBox)
            .aria_label(format!("{shown}, {state}"))
            .aria_toggled(kit::toggled(goes))
            .flex()
            .flex_none()
            .items_center()
            .relative()
            .h(r(1.625))
            .px(r(0.5625))
            .rounded(r(0.4375))
            .border_1()
            .border_color(ca("accent", 0.38 * lit))
            .bg(mix(ca("deep", 0.3), ca("accent", 0.12), lit))
            .when(lit < 1.0, |d| d.child(kit::dashes(1.0, Some(0.4375), c("faint").opacity(1.0 - lit), [3.0, 2.5])))
            .font_family(mono())
            .text_size(r(0.75))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color)
            // The lock and the room beside it.
            .when(lit < 1.0, |d| d.child(div().flex_none().overflow_hidden().w(r(1.0625 * (1.0 - lit))).child(ic(icons::LOCK, os(0.625, 0.75), color).opacity(1.0 - lit))))
            .child(shown.clone())
            .map(|d| {
                if !ok {
                    d.opacity(0.6).tooltip(tip(tp("env.share.err.badVar", &[("key", &shown)])))
                } else if locked {
                    d
                } else {
                    d.when(cfg!(windows), |d| d.tooltip(tip(state))).cursor(shape::pointer())
                        .tab_index(0)
                        .focus_visible(kit::focused)
                        .hover(move |s| s.bg(ca("accent", if goes { 0.2 } else { 0.08 })))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(move |_, _, _| m.toggle_var(&path, &name))
                }
            })
            .into_any_element()
        })
        .into_any_element()
    }

    fn answers(&self, st: &SheetState, sharing: bool) -> Div {
        let n = st.chosen.len();
        let go = match n {
            0 => t("env.share.sheet.go_none"),
            1 => tp("env.share.sheet.go_one", &[("name", st.picked.first().map_or("", |p| p.name.as_str()))]),
            _ => tp("env.share.sheet.go_other", &[("count", &n.to_string())]),
        };
        let left = if sharing {
            let files = kit::count("env.share.files", st.receipt.files);
            let words = orbiterm_env::api::Msg::with("env.share.sheet.progress", &[("count", st.sent.len().to_string()), ("files", files)]).render();
            div()
                .flex()
                .flex_col()
                .gap(r(0.5))
                .child(kit::bar("share-progress", st.progress, t("env.share.sheet.sharing")))
                .child(one_line(words).text_size(r(0.75)).text_color(c("txt3")))
        } else {
            kit::note(icons::LOCK, t("env.share.sheet.info"))
        };
        let (step, words) = match st.stage {
            Stage::Sharing => (Step::Busy, t("env.share.sheet.sharing")),
            Stage::Failed => (Step::Failed, t("env.share.sheet.retry")),
            _ => (Step::Idle, String::new()),
        };
        let m = self.model.clone();
        foot()
            .child(left.flex_1().min_w_0())
            .child(btn("share-cancel", t("env.kit.cancel"), Kind::Second, Size::Md).off(sharing).click(|_, window, cx| layer::close_sheet(window, cx)))
            .child(btn("share-go", go, Kind::Primary, Size::Lg).key("\u{21a9}").off(!st.can_go && !sharing).step(step, words).click(move |_, _, _| m.go()))
    }

    // ---------- shared ----------

    fn done(&self, st: &SheetState, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let seats: Vec<(EnvPerson, bool)> = st.me.iter().map(|p| (p.clone(), false)).chain(st.sent.iter().map(|p| (p.clone(), false))).collect();
        let names: Vec<String> = st.sent.iter().map(|p| p.name.clone()).collect();
        let text = orbiterm_env::api::Msg::with("env.share.sheet.done.text", &[("count", names.len().to_string()), ("names", kit::names(&names))]).render();
        let slip = |svg: &'static str, text: String| {
            div()
                .flex()
                .items_center()
                .gap(r(0.3125))
                .text_size(r(0.75))
                .when(!hand::own(), |d| d.h(r(1.75)).px(r(0.75)).rounded_full().border_1().border_color(kit::hair2()).font_weight(FontWeight::SEMIBOLD))
                .text_color(c("txt2"))
                .child(ic(svg, os(0.6875, 0.8125), c("txt2")))
                .child(text)
        };
        let people: Vec<AnyElement> = st
            .sent
            .iter()
            .map(|p| {
                div()
                    .flex()
                    .items_center()
                    .gap(r(0.75))
                    .min_h(r(3.0))
                    .pl(r(1.0))
                    .pr(r(0.875))
                    .child(kit::face(p, 1.75, cx))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_baseline()
                            .gap(r(0.375))
                            .child(one_line(p.name.clone()).text_size(r(0.875)).font_weight(FontWeight::SEMIBOLD).text_color(kit::name_ink()))
                            .children(ek::tag(p.tag).map(|tag| div().font_family(mono()).text_size(r(0.6875)).text_color(c("txt3")).child(tag))),
                    )
                    .child(kit::role_chip(Part::Invited))
                    .into_any_element()
            })
            .collect();
        let body = div()
            .id("share-done")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .px(r(2.0))
            .pt(r(1.5))
            .pb(r(1.5))
            .child(Orbit { letter: &ek::tile_letter(&st.title), variant: st.variant, seats: &seats, width: 19.0, lit: true, stamp: true, landing: true, ..Default::default() }.draw().mb(r(0.75)))
            .child(late("share-in-1", 0.1, div().flex().justify_center().line_height(relative(1.2)).child(match hand::own() {
                true => kit::title(t("env.share.sheet.shared"), 1.875, 1.25),
                false => crate::track::tight(t("env.share.sheet.shared"), -0.025).text_size(r(1.875)).font_weight(FontWeight::EXTRA_BOLD).text_color(c("hi")),
            })))
            .child(late("share-in-2", 0.18, kit::spread(div(), 0.875, 17.0, 0.5, 1.5).max_w(r(30.0)).pt(r(0.625)).text_center().text_color(c("txt2")).child(text)))
            .child(late(
                "share-in-3",
                0.18,
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(r(0.5))
                    .when(hand::own(), |d| d.gap_x(r(1.5)))
                    .pt(r(1.25))
                    .child(slip(icons::DOC, kit::count("env.share.files", st.receipt.files)))
                    .child(slip(icons::KEY, kit::count("env.variables", st.receipt.vars)))
                    .when(st.receipt.mine > 0, |d| d.child(slip(icons::LOCK, kit::count("env.share.sheet.file.onlyMe", st.receipt.mine)))),
            ))
            .child(late("share-in-4", 0.26, div().id("share-people").w_full().max_w(r(28.0)).mt(r(1.5)).max_h(r(9.5)).overflow_y_scroll().scroll_bar(orbiterm_ui::scroll::NONE).child(kit::card(people))));
        let m = self.model.clone();
        let foot = foot()
            .child(kit::note(icons::CHECK, t("env.share.sheet.done.note")).flex_1().min_w_0())
            .child(btn("share-people-go", t("env.share.sheet.done.people"), Kind::Second, Size::Md).click(move |_, window, cx| {
                let share = m.show_people();
                layer::close_sheet(window, cx);
                match share {
                    Some(id) => hub::open_at(&id, window, cx),
                    None => hub::open(window, cx),
                }
            }))
            .child(btn("share-ok", t("env.share.sheet.done.ok"), Kind::Primary, Size::Lg).key("\u{21a9}").click(|_, window, cx| layer::close_sheet(window, cx)));
        vec![body.into_any_element(), foot.into_any_element()]
    }
}

/// A line of Windows' last page: it rises after `wait` seconds.
fn late(id: &'static str, wait: f32, line: impl Styled + IntoElement + 'static) -> AnyElement {
    if cfg!(windows) { kit::risen(id, Move::Glide(0.32), wait, line).into_any_element() } else { line.into_any_element() }
}

/// The light that runs along the top edge while it shares.
fn beam() -> AnyElement {
    div().absolute().top_0().left(r(0.8125)).right(r(0.8125)).h(px(2.0)).child(kit::beam()).into_any_element()
}

impl Render for Sheet {
    fn render(&mut self, window_: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.model.state();
        let parts = if st.stage == Stage::Shared { self.done(&st, cx) } else { self.picking(&st, window_, cx) };
        // The Mac's last page fades in, Windows' comes line by line.
        let shared = st.stage == Stage::Shared;
        let parts = kit::anew("share-page", shared, Move::Out(0.24), |k, _| div().flex().flex_col().size_full().when(k < 1.0 && cfg!(target_os = "macos"), |d| d.opacity(k)).children(parts).into_any_element());
        backdrop().child(kit::drop_in(
            window(50.0, 46.5, true)
                .id("env-share")
                .text_selectable(cfg!(windows))
                .role(Role::Dialog)
                .aria_label(t("env.share.sheet.title"))
                .key_context("EnvShare")
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::key))
                .child(parts),
        ))
    }
}
