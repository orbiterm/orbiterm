//! The account menu on the top bar.
use super::*;

/// What was picked and is the app's: Settings, the sync and your status.
pub enum MenuEvent {
    Settings,
    /// Settings sync on or off.
    Sync(bool),
    /// Settings > Account, where the e-mail form is open.
    Email,
    /// online, idle, dnd or invisible.
    Status(String),
}

pub struct MenuOptions {
    /// Your status; None leaves the row out.
    pub status: Option<String>,
    /// Settings sync on or off; None leaves the row out.
    pub sync: Option<bool>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Pick {
    Me,
    Copy,
    Status,
    Profile,
    Settings,
    Sync,
    SignOut,
    Github,
    Email,
}

pub struct AccountMenu {
    pub(super) a: AccountInfo,
    pub(super) opts: MenuOptions,
    pub(super) at: Point<Pixels>,
    pub(super) focus: FocusHandle,
    /// Where the keyboard was.
    pub(super) before: Option<FocusHandle>,
    pub(super) picked: Option<Pick>,
    /// The statuses are open beside their row; the one under the pointer or the keys.
    pub(super) sub: Option<Option<usize>>,
    pub(super) sub_at: Rc<Cell<Bounds<Pixels>>>,
}

impl EventEmitter<DismissEvent> for AccountMenu {}

impl EventEmitter<MenuEvent> for AccountMenu {}

/// The open menu, for the chip it hangs under.
#[derive(Default)]
pub(super) struct OpenMenu {
    pub(super) menu: Option<WeakEntity<AccountMenu>>,
    /// When a click beside it closed it.
    pub(super) shut: Option<Instant>,
}

impl Global for OpenMenu {}

pub(crate) fn menu_open(cx: &App) -> bool {
    cx.try_global::<OpenMenu>().is_some_and(|o| o.menu.as_ref().is_some_and(|m| m.upgrade().is_some()))
}

/// The press that is on its way closed the menu.
pub(crate) fn menu_just_shut(cx: &App) -> bool {
    cx.try_global::<OpenMenu>().and_then(|o| o.shut).is_some_and(|at| at.elapsed() < Duration::from_millis(60))
}

/// Draws a view again when the menu opens or closes.
pub(crate) fn on_menu<T: 'static>(cx: &mut Context<T>) -> Subscription {
    cx.observe_global::<OpenMenu>(|_, cx| cx.notify())
}

/// Opens the menu at `at`. The caller keeps it, draws it, and drops it on `DismissEvent`.
pub fn account_menu(a: AccountInfo, opts: MenuOptions, at: Point<Pixels>, window: &mut Window, cx: &mut App) -> Entity<AccountMenu> {
    // From the keys its first row has them.
    let picked = window.last_input_was_keyboard().then_some(Pick::Me);
    let before = window.focused(cx);
    let menu = cx.new(|cx| AccountMenu { a, opts, at, focus: cx.focus_handle(), before, picked, sub: None, sub_at: Rc::default() });
    window.focus(&menu.read(cx).focus.clone(), cx);
    cx.default_global::<OpenMenu>().menu = Some(menu.downgrade());
    cx.observe_release(&menu, |_, cx| _ = cx.global_mut::<OpenMenu>()).detach();
    menu
}

/// A small floating panel, `width` CSS pixels wide.
/// The menu's box: `.acct-menu` (nearly opaque, a soft glow) or the status list `.mn-pick` (glass, a deeper shadow).
pub(super) fn frame(width: f32, glass: bool) -> Div {
    let (alpha, down, glow) = if glass { (0.8, 16.0, 0.25) } else { (0.96, 14.0, 0.18) };
    let (border, shadow) = if glass { (0.45, 0.6) } else { (0.55, 0.6) };
    div()
        .relative()
        .occlude()
        .flex()
        .flex_col()
        .w(u(width))
        .p(u(6.0))
        .rounded(u(8.0))
        .border_1()
        .border_color(orbiterm_ui::hand::rim(border))
        .bg(ca("surface", alpha))
        .shadow(vec![
            BoxShadow { color: black().opacity(shadow), offset: point(px(0.0), px(down)), blur_radius: px(40.0), spread_radius: px(0.0), inset: false },
            BoxShadow { color: ca("accent", glow), offset: point(px(0.0), px(0.0)), blur_radius: px(20.0), spread_radius: px(0.0), inset: false },
        ])
        .when(hand::own(), |d| d.shadow(Vec::new()).p(u(4.0)).as_float())
}

/// The line between two parts of it, `across` its foot where it belongs to what stands over it.
fn rule() -> Div {
    let line = div().h(px(1.0)).mx(u(2.0)).my(u(4.0));
    if hand::own() { line.child(hand::dashes()) } else { line.bg(ca("accent", 0.2)) }
}

impl Focusable for AccountMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl AccountMenu {
    /// Who you are, and the button that copies it.
    fn head(&self, font: Pixels, cx: &mut Context<Self>) -> Div {
        let a = self.a.clone();
        let name = a.name.clone().unwrap_or_default();
        let about = if a.signed_in {
            let mut who = a.github.as_ref().map_or_else(|| a.email.clone().unwrap_or_default(), |g| format!("GitHub · {g}"));
            if a.devices.len() > 1 {
                who = format!("{who} · {}", tp("account.menu.computers", &[("count", &a.devices.len().to_string())]));
            }
            let ok = format!("✓ {}", t("account.signedIn"));
            let bold = vec![(0..ok.len(), HighlightStyle { color: Some(c("green")), font_weight: Some(FontWeight::BOLD), ..Default::default() })];
            div().child(StyledText::new(format!("{ok} · {who}")).with_highlights(bold))
        } else {
            div().child(t("account.menu.guest"))
        };
        let picture = a.avatar.as_deref().filter(|_| a.signed_in).and_then(|url| ui::pictures::picture(url, 108, cx));
        let face = div().flex_none().size(u(36.0)).rounded(u(2.0)).border_1().border_color(if hand::own() { line() } else { ca("accent", 0.6) }).overflow_hidden();
        let face = match picture {
            Some(p) => face.child(img(p).size_full().object_fit(ObjectFit::Cover)),
            None => face
                .flex()
                .items_center()
                .justify_center()
                .when(!hand::own(), |d| d.bg(ca("accent", 0.16)))
                .text_color(c("accent"))
                .text_size(u(16.0))
                .font_weight(FontWeight::BOLD)
                .child(name.trim().chars().next().map_or("?".to_owned(), |l| l.to_uppercase().to_string())),
        };
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(u(3.0))
            .child(div().flex().min_w_0().child(one_line(name).text_color(c("hi")).font_weight(FontWeight::BOLD)).child(div().flex_none().text_color(c(hand::either("accent-soft", "txt3"))).child(xp::tag_text(a.tag))))
            .child(about.text_color(c(hand::either("dim", "txt3"))).text_size(font / 1.2).line_height(relative(1.35)));
        div()
            .flex()
            .items_center()
            .gap(u(4.0))
            .mb(u(4.0))
            .pb(u(4.0))
            .map(|d| if hand::own() { d.relative().child(hand::dashes().absolute().left_0().bottom_0()) } else { d.border_b_1().border_color(ca("accent", 0.2)) })
            .child(self.spot(Pick::Me, format!("{}. {}", handle(&a), t("account.menu.yourProfile")), cx).flex_1().min_w_0().p(u(8.0)).tooltip(tip(t("account.menu.yourProfile"))).child(face).child(words))
            .child(self.spot(Pick::Copy, t("account.menu.copyLabel"), cx).flex_none().justify_center().size(u(30.0)).when(!hand::own(), |d| d.border_1().border_color(ca("accent", 0.35))).tooltip(tip(t("account.menu.copyTitle"))).child(icon(COPY, 1.12, if self.lit(Pick::Copy) { hand::on() } else { c(hand::either("txt", "sky")) })))
    }

    /// Your status, and the list of them beside it.
    fn status(&self, font: Pixels, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        self.opts.status.clone().map(|now| {
            let label = t(&format!("social.presence.{now}"));
            let row = self
                .spot(Pick::Status, format!("{}: {label}", t("account.menu.statusTitle")), cx)
                .px(u(10.0))
                .py(u(8.0))
                .aria_expanded(self.sub.is_some())
                .tooltip(tip(t("account.menu.statusTitle")))
                .child(div().px(u(3.5)).child(person::dot(&now, 9.0, hand::over_page(c("panel")))))
                .child(div().flex_1().child(label))
                .child(div().text_color(c("dim")).child("▸"));
            // Beside the row, or over the menu's right part where the window ends.
            let room = window.viewport_size().width - self.at.x > u(300.0 + 11.0 + 280.0 + 8.0).to_pixels(window.rem_size());
            let sub = self.sub.is_some().then(|| div().absolute().top(u(if room { -7.0 } else { 34.0 })).left(u(if room { 300.0 } else { 10.0 })).child(self.statuses(&now, font, cx)));
            div().relative().child(row).children(sub.map(|s| deferred(s).with_priority(3)))
        })
    }
}

impl Render for AccountMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let a = self.a.clone();
        // `font-size: 1.05em` of the page's text, which the menu hangs off.
        let font = ui::scope::em_size(window.viewport_size().width) * 1.05;
        let mut list = frame(300.0, false).child(self.head(font, cx));
        if let Some(status) = self.status(font, window, cx) {
            list = list.child(status).child(rule());
        }
        list = list.child(self.item(Pick::Profile, USER, t("account.menu.profile"), None, cx)).child(self.item(Pick::Settings, ACCOUNT, t("account.menu.settings"), None, cx));
        if a.signed_in {
            if let Some(on) = self.opts.sync {
                list = list.child(self.item(Pick::Sync, SYNC, t("account.menu.sync"), Some(t(if on { "common.on" } else { "common.off" })), cx));
            }
            list = list.child(self.item(Pick::SignOut, SIGNOUT, t("account.signOutHere"), None, cx));
        } else {
            list = list.when(a.methods.github || a.methods.email, |d| d.child(rule()));
            list = list.when(a.methods.github, |d| d.child(self.item(Pick::Github, GITHUB, t("account.signInGithub"), None, cx)));
            list = list.when(a.methods.email, |d| d.child(self.item(Pick::Email, MAIL, t("account.menu.email"), None, cx)));
        }
        let list = list
            .id("account-menu")
            .role(Role::Menu)
            .track_focus(&self.focus)
            .key_context("Menu")
            .text_color(c("txt"))
            .font_family(mono())
            .text_size(font)
            .line_height(relative(1.35))
            .on_key_down(cx.listener(|this, ev, window, cx| this.key(ev, window, cx)))
            .on_mouse_down_out(cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                if this.sub.is_some() && this.sub_at.get().contains(&ev.position) {
                    return;
                }
                cx.default_global::<OpenMenu>().shut = Some(Instant::now());
                this.close(window, cx);
            }));
        deferred(anchored().position(self.at).snap_to_window_with_margin(px(8.0)).child(list)).with_priority(2)
    }
}

impl AccountMenu {
    pub(super) fn rows(&self) -> Vec<Pick> {
        let (a, o) = (&self.a, &self.opts);
        [
            (Pick::Me, true),
            (Pick::Copy, true),
            (Pick::Status, o.status.is_some()),
            (Pick::Profile, true),
            (Pick::Settings, true),
            (Pick::Sync, a.signed_in && o.sync.is_some()),
            (Pick::SignOut, a.signed_in),
            (Pick::Github, !a.signed_in && a.methods.github),
            (Pick::Email, !a.signed_in && a.methods.email),
        ]
        .into_iter()
        .filter_map(|(p, there)| there.then_some(p))
        .collect()
    }

    pub(super) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(before) = self.before.take() {
            window.focus(&before, cx);
        }
        cx.emit(DismissEvent);
    }

    pub(super) fn run(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        if pick == Pick::Status {
            self.sub = Some(window.last_input_was_keyboard().then_some(0));
            return cx.notify();
        }
        // The pick goes out before the menu's own end: its owner lets go of it then, and hears nothing more.
        match pick {
            Pick::Me | Pick::Profile => window.defer(cx, |window, cx| profile::open("me", window, cx)),
            Pick::Copy => {
                let text = handle(&self.a);
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                layer::toast(tp("cloud.friends.copied", &[("text", &text)]), cx);
            }
            Pick::Settings => cx.emit(MenuEvent::Settings),
            Pick::Sync => cx.emit(MenuEvent::Sync(self.opts.sync != Some(true))),
            Pick::SignOut => window.defer(cx, sign_out),
            Pick::Github => github(cx),
            Pick::Email => {
                flow(cx).update(cx, |f, cx| f.set_mode(Mode::Email, cx));
                cx.emit(MenuEvent::Email);
            }
            Pick::Status => {}
        }
        self.close(window, cx);
    }

    pub(super) fn set_status(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(MenuEvent::Status(orbiterm_cloud::leaderboard::STATUSES[i].to_owned()));
        self.close(window, cx);
    }

    pub(super) fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let by = |at: Option<usize>, down: bool, n: usize| match (at, down) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        match (ev.keystroke.key.as_str(), self.sub) {
            (key @ ("down" | "up"), Some(at)) => self.sub = Some(Some(by(at, key == "down", orbiterm_cloud::leaderboard::STATUSES.len()))),
            (key @ ("down" | "up"), None) => {
                let rows = self.rows();
                self.picked = Some(rows[by(rows.iter().position(|r| Some(*r) == self.picked), key == "down", rows.len())]);
            }
            ("enter" | "space", Some(Some(i))) => self.set_status(i, window, cx),
            ("enter" | "space", None) => {
                if let Some(p) = self.picked {
                    self.run(p, window, cx);
                }
            }
            ("right", None) if self.picked == Some(Pick::Status) => self.sub = Some(Some(0)),
            ("escape" | "left", Some(_)) => (self.sub, self.picked) = (None, Some(Pick::Status)),
            ("escape", None) => self.close(window, cx),
            ("tab", _) => {}
            _ => return,
        }
        // The page behind it must not take a step back too.
        cx.stop_propagation();
        cx.notify();
    }

    /// A place to click: the pointer over another one closes the statuses.
    pub(super) fn spot(&self, pick: Pick, label: String, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.picked == Some(pick) || pick == Pick::Status && self.sub.is_some();
        let lit = move |d: Stateful<Div>| match (hand::own(), pick) {
            (false, _) => d.bg(ca("accent", 0.14)).text_color(c("hi")),
            (_, Pick::Copy) => d,
            _ => d.as_picked().text_color(hand::on()),
        };
        div()
            .id(pick as usize)
            .flex()
            .items_center()
            .gap(u(10.0))
            .rounded(u(5.0))
            .cursor(pointer())
            .role(Role::MenuItem)
            .aria_label(label)
            .when(on, lit)
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over {
                    this.picked = Some(pick);
                    this.sub = (pick == Pick::Status).then_some(this.sub.flatten());
                } else if this.picked == Some(pick) {
                    this.picked = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.run(pick, window, cx)))
    }

    /// Whether it shows as picked in the two themes, whose icons take the colour of the words then.
    fn lit(&self, pick: Pick) -> bool {
        hand::own() && self.picked == Some(pick)
    }

    pub(super) fn item(&self, pick: Pick, mark: &'static str, label: String, end: Option<String>, cx: &mut Context<Self>) -> Stateful<Div> {
        self.spot(pick, label.clone(), cx).px(u(10.0)).py(u(8.0)).child(icon(mark, 1.28, if self.lit(pick) { hand::on() } else { c(hand::either("accent-soft", "sky")) })).child(div().flex_1().min_w_0().child(label)).children(end.map(|e| div().flex_none().text_color(c("dim")).child(e)))
    }

    pub(super) fn statuses(&self, now: &str, font: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let at = self.sub.flatten();
        let name = |label: String, on: bool| div().when(on || !hand::own(), |d| d.font_weight(FontWeight::BOLD)).when(!hand::own(), |d| d.text_color(c("hi"))).child(label);
        let rows = orbiterm_cloud::leaderboard::STATUSES.iter().enumerate().map(|(i, st)| {
            let label = t(&format!("social.presence.{st}"));
            let on = *st == now;
            div()
                .id(("status", i))
                .flex()
                .items_center()
                .gap(u(10.0))
                .px(u(8.0))
                .py(u(7.0))
                .rounded(u(5.0))
                .cursor(pointer())
                .role(Role::MenuItemRadio)
                .aria_label(label.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .when(on || at == Some(i), |d| if hand::own() { d.as_picked().text_color(hand::on()) } else { d.bg(ca("accent", if at == Some(i) { 0.24 } else { 0.16 })) })
                .child(person::dot(st, 9.0, hand::over_page(c("panel"))))
                .child(div().flex_1().min_w_0().child(name(label, on)).child(div().text_color(c(hand::either("dim", "txt3"))).text_size(font * 0.88).child(t(&format!("social.presence.{st}.hint")))))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    if *over {
                        this.sub = Some(Some(i));
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| this.set_status(i, window, cx)))
        });
        let seen = self.sub_at.clone();
        frame(280.0, true)
            .id("statuses")
            .role(Role::Menu)
            .aria_label(t("cloud.status.yours"))
            .child(canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().inset_0())
            .children(rows)
            .backdrop(MENU.0, MENU.1, u(8.0))
    }
}
