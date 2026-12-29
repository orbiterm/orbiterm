//! The welcome (first launch): sign in with GitHub, sign in with a code sent by e-mail, or just pick a hacker name and go on as
//! a guest. Three ways in, alike and none pushed. A new account picks its name next. It stays until there is a name
//! (cloud.js openFirst / welcome).

use super::{err, machine, tag_text};
use crate::chrome::{pk, pk_body, pk_button, pk_foot, pk_off, pk_title};
use crate::common::{bold, marked, open_url};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::account::{self, AccountInfo};
use orbiterm_cloud::cloud::{Outcome, State};
use orbiterm_cloud::{ApiResult, Client};
use orbiterm_ui::backdrop::{BackdropExt, DIALOG};
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::{self as ui, c, ca, em, layer, mono};
use std::ops::Range;
use std::time::Duration;

const MAX: usize = 16;
const LEGAL: &str = "https://orbiterm.dev";
const GH: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><path fill=\"#000\" d=\"M12 .5C5.65.5.5 5.65.5 12c0 5.08 3.29 9.39 7.86 10.91.57.11.78-.25.78-.55v-2.1c-3.2.7-3.88-1.36-3.88-1.36-.52-1.33-1.28-1.68-1.28-1.68-1.05-.71.08-.7.08-.7 1.16.08 1.77 1.19 1.77 1.19 1.03 1.77 2.71 1.26 3.37.96.1-.75.4-1.26.73-1.55-2.55-.29-5.24-1.28-5.24-5.69 0-1.26.45-2.29 1.19-3.09-.12-.29-.52-1.47.11-3.06 0 0 .97-.31 3.18 1.18a11 11 0 0 1 5.78 0c2.21-1.49 3.18-1.18 3.18-1.18.63 1.59.23 2.77.11 3.06.74.8 1.19 1.83 1.19 3.09 0 4.42-2.69 5.39-5.26 5.68.42.36.79 1.07.79 2.16v3.2c0 .31.21.67.79.55A11.5 11.5 0 0 0 23.5 12C23.5 5.65 18.35.5 12 .5Z\"/></svg>";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Pick,
    Name,
    Email,
    Code,
    Github,
    /// Signed in to a new account: its name, the last step.
    NewName,
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Plain,
    Ok,
    Bad,
    Wait,
}

/// How far the name's field is off its place a fraction `k` into its shake: -5, 5, -5, 5 px at every fifth, each leg eased.
fn shake_at(k: f32) -> f32 {
    const LEGS: [f32; 6] = [0.0, -5.0, 5.0, -5.0, 5.0, 0.0];
    let at = (k.clamp(0.0, 1.0) * 5.0).min(4.999);
    let (leg, part) = (at as usize, at.fract());
    let part = part * part * (3.0 - 2.0 * part);
    LEGS[leg] + (LEGS[leg + 1] - LEGS[leg]) * part
}

/// The welcome is over: there is a name.
pub struct Done;

pub struct Welcome {
    /// A state and an account to show instead of the app's (pictures).
    pub over: Option<State>,
    pub account: Option<AccountInfo>,
    step: Step,
    email: String,
    say: Option<(Tone, String)>,
    busy: bool,
    /// The name was refused: the button waits for the next edit.
    blocked: bool,
    /// Opened with a token already (a restart halfway): the account says which step.
    resume: bool,
    /// An account with its name was signed in to: the app takes it in, nothing more to ask.
    finished: bool,
    done: bool,
    flash: bool,
    /// How many times the name's field was shaken (cloud.css `hk-shake`).
    shakes: usize,
    name: Option<Entity<InputState>>,
    email_in: Option<Entity<InputState>>,
    code_in: Option<Entity<InputState>>,
    poll: Option<Task<()>>,
    focus: FocusHandle,
    subs: Vec<Subscription>,
}

impl EventEmitter<Done> for Welcome {}

/// What the app puts over its window while `needed(&state)`; it covers the window, so nothing beside it can be clicked. Drop
/// it on `Done`.
pub fn new(window: &mut Window, cx: &mut App) -> Entity<Welcome> {
    cx.new(|cx| Welcome::new(window, cx))
}

impl Welcome {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let registered = Online::global(cx).is_some_and(|o| o.read(cx).state.registered == Some(true));
        let mut subs = Vec::new();
        if let Some(o) = Online::global(cx) {
            subs.push(cx.subscribe_in(&o, window, |this, o, ev: &OnlineEvent, window, cx| {
                if matches!(ev, OnlineEvent::State) {
                    let s = o.read(cx).state.clone();
                    this.state_changed(&s, window, cx);
                }
            }));
        }
        let mut this = Welcome {
            over: None,
            account: None,
            step: Step::Pick,
            email: String::new(),
            say: None,
            busy: false,
            blocked: false,
            resume: registered,
            finished: false,
            done: false,
            flash: false,
            shakes: 0,
            name: None,
            email_in: None,
            code_in: None,
            poll: None,
            focus: cx.focus_handle(),
            subs,
        };
        this.go(Step::Pick, window, cx);
        if registered {
            this.load_account(window, cx);
        }
        this
    }

    /// The step shown (for a picture).
    pub fn show(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.go(step, window, cx);
    }

    pub fn step(&self) -> Step {
        self.step
    }

    fn state_of(&self, cx: &App) -> State {
        super::current(&self.over, cx)
    }

    fn set_say(&mut self, tone: Tone, text: impl Into<String>, cx: &mut Context<Self>) {
        self.say = Some((tone, text.into()));
        cx.notify();
    }

    fn go(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.poll = None;
        self.step = step;
        self.shakes = 0;
        self.flash = false;
        self.say = None;
        self.busy = false;
        self.blocked = false;
        self.name = None;
        self.email_in = None;
        self.code_in = None;
        match step {
            Step::Pick | Step::Github => window.focus(&self.focus, cx),
            Step::Name | Step::NewName => {
                // GitHub's login, or else the address's first half, as it fits a hacker name: only offered, editable.
                let from = if step == Step::NewName {
                    self.account.as_ref().map(|a| a.github.clone().unwrap_or_else(|| a.email.clone().unwrap_or_else(|| self.email.clone()).split('@').next().unwrap_or_default().to_owned())).unwrap_or_default()
                } else {
                    String::new()
                };
                let login: String = from.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')).take(MAX).collect();
                let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("cloud.name.placeholder")).default_value(if login.chars().count() >= 2 { login } else { String::new() }));
                self.subs.push(cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, window, cx| match ev {
                    InputEvent::Change => this.name_changed(input, window, cx),
                    InputEvent::PressEnter { .. } => this.submit_name(window, cx),
                    _ => {}
                }));
                input.update(cx, |s, cx| s.focus(window, cx));
                self.name = Some(input);
            }
            Step::Email => {
                let email = self.email.clone();
                let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("cloud.welcome.emailPlaceholder")).default_value(email));
                self.subs.push(cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
                    if matches!(ev, InputEvent::PressEnter { .. }) {
                        this.send_code(window, cx);
                    }
                }));
                input.update(cx, |s, cx| s.focus(window, cx));
                self.email_in = Some(input);
            }
            Step::Code => {
                let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("cloud.welcome.codePlaceholder")));
                self.subs.push(cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, window, cx| match ev {
                    // The sixth digit signs in (a pasted code too).
                    InputEvent::Change => {
                        let digits: String = input.read(cx).value().chars().filter(char::is_ascii_digit).take(6).collect();
                        if input.read(cx).value().as_ref() != digits {
                            input.update(cx, |s, cx| s.set_value(digits.clone(), window, cx));
                        }
                        if digits.len() == 6 {
                            this.verify(window, cx);
                        }
                    }
                    InputEvent::PressEnter { .. } => this.verify(window, cx),
                    _ => {}
                }));
                input.update(cx, |s, cx| s.focus(window, cx));
                self.code_in = Some(input);
            }
        }
        cx.notify();
    }

    /// Letters, digits, _ . - and single spaces between words; 16 at most.
    fn name_changed(&mut self, input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let v = input.read(cx).value().to_string();
        let mut clean = String::new();
        for ch in v.chars() {
            let ok = ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-') || (ch == ' ' && !clean.is_empty() && !clean.ends_with(' '));
            if ok && clean.chars().count() < MAX {
                clean.push(ch);
            }
        }
        self.blocked = false;
        if clean != v {
            input.update(cx, |s, cx| s.set_value(clean, window, cx));
            self.nudge(cx);
        }
        self.say = None;
        cx.notify();
    }

    /// The field shakes and the hint under it flashes for 0.9 s (cloud.js `nudge`).
    fn nudge(&mut self, cx: &mut Context<Self>) {
        self.shakes += 1;
        self.flash = true;
        let shakes = self.shakes;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(900)).await;
            let _ = this.update(cx, |this, cx| {
                if this.shakes == shakes {
                    this.flash = false;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn name_value(&self, cx: &App) -> String {
        self.name.as_ref().map(|n| n.read(cx).value().trim().to_owned()).unwrap_or_default()
    }

    fn name_ready(&self, cx: &App) -> bool {
        self.name_value(cx).chars().count() >= 2 && !self.blocked && !self.busy
    }

    fn submit_name(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.name_ready(cx) {
            return self.nudge(cx);
        }
        let name = self.name_value(cx);
        let Some(online) = Online::global(cx) else { return self.set_say(Tone::Bad, err("offline"), cx) };
        let cloud = online.read(cx).cloud.clone();
        self.busy = true;
        self.set_say(Tone::Wait, t("cloud.name.registering"), cx);
        let task = cx.background_spawn(async move { cloud.register(&name) });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match outcome {
                    // The new state arrives and closes the window.
                    Outcome::Done => {}
                    Outcome::Queued => {
                        layer::toast(tp("cloud.name.queued", &[("machine", machine())]), cx);
                        this.finish(cx);
                    }
                    Outcome::Failed(code) => {
                        this.blocked = code != "offline";
                        this.set_say(Tone::Bad, err(&code), cx);
                        this.nudge(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks the server with a token to sign in with, taken first when there is none yet (the first time a sign-in starts).
    fn ask_signing<T: Send + 'static>(&self, ask: impl FnOnce(&Client) -> ApiResult<T> + Send + 'static, cx: &mut Context<Self>) -> Task<Result<T, String>> {
        let registered = self.state_of(cx).registered == Some(true);
        let cloud = Online::global(cx).map(|o| o.read(cx).cloud.clone());
        cx.background_spawn(async move {
            let Some(cloud) = cloud else { return Err("offline".to_owned()) };
            if !registered && let Outcome::Failed(code) = cloud.begin() {
                return Err(code);
            }
            ask(cloud.client()).map_err(|e| e.code)
        })
    }

    fn github(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Step::Github, window, cx);
        self.set_say(Tone::Wait, t("cloud.welcome.opening"), cx);
        let started = self.ask_signing(account::github_start, cx);
        self.poll = Some(cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            let _ = this.update_in(cx, |this, window, cx| match started {
                Err(code) => this.set_say(Tone::Bad, err(&code), cx),
                Ok(url) => {
                    open_url(&url, cx);
                    this.set_say(Tone::Wait, t("cloud.welcome.waiting"), cx);
                    this.watch(window, cx);
                }
            });
        }));
    }

    /// The browser comes back to the API, not here: the account is asked every 2 s, for 10 minutes, only while this step shows.
    fn watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let until = std::time::Instant::now() + account::POLL_FOR;
        self.poll = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(account::POLL_EVERY).await;
                let Ok(asked) = this.update(cx, |this, cx| {
                    if this.step != Step::Github || this.finished {
                        return None;
                    }
                    if std::time::Instant::now() > until {
                        this.set_say(Tone::Bad, t("cloud.welcome.tooLong"), cx);
                        return None;
                    }
                    Some(online::ask(cx, account::get))
                }) else {
                    break;
                };
                let Some(asked) = asked else { break };
                let got = asked.await;
                let alive = this.update_in(cx, |this, window, cx| {
                    if let Ok(a) = got {
                        this.on_account(a, window, cx);
                    }
                    this.step == Step::Github && !this.finished
                });
                if !alive.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    fn load_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = online::ask(cx, account::get);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(a) = ask.await {
                let _ = this.update_in(cx, |this, window, cx| this.on_account(a, window, cx));
            }
        })
        .detach();
    }

    fn send_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = &self.email_in {
            self.email = i.read(cx).value().trim().to_owned();
        }
        if self.email.is_empty() {
            return self.go(Step::Email, window, cx);
        }
        if self.busy {
            return;
        }
        self.busy = true;
        self.set_say(Tone::Wait, t("cloud.welcome.sending"), cx);
        let email = self.email.clone();
        let sent = self.ask_signing(move |c| account::email_start(c, &email), cx);
        let step = self.step;
        cx.spawn_in(window, async move |this, cx| {
            let sent = sent.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // Gone back meanwhile: the answer is for a step that isn't there.
                if this.step != step {
                    return;
                }
                this.busy = false;
                match sent {
                    Err(code) => this.set_say(Tone::Bad, err(&code), cx),
                    Ok(_) => {
                        let email = this.email.clone();
                        this.go(Step::Code, window, cx);
                        this.set_say(Tone::Ok, tp("cloud.welcome.codeOnWay", &[("email", &email)]), cx);
                    }
                }
            });
        })
        .detach();
    }

    fn verify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.code_in.as_ref().map(|i| i.read(cx).value().to_string()).unwrap_or_default();
        let Some(code) = account::clean_code(&value) else {
            if let Some(i) = &self.code_in {
                i.update(cx, |s, cx| s.focus(window, cx));
            }
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        self.set_say(Tone::Wait, t("cloud.welcome.checking"), cx);
        let email = self.email.clone();
        let ask = online::ask(cx, move |c| account::email_verify(c, &email, &code));
        cx.spawn_in(window, async move |this, cx| {
            let r = ask.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match r {
                    Err(e) => {
                        this.set_say(Tone::Bad, err(&e.code), cx);
                        if let Some(i) = &this.code_in {
                            i.update(cx, |s, cx| s.select_all(window, cx));
                        }
                    }
                    // The account says what's next: its name and XP, or a name for a new one; a merge question if this
                    // computer had its own.
                    Ok((_, a)) => {
                        this.set_say(Tone::Ok, t("cloud.welcome.signedInShort"), cx);
                        this.on_account(a, window, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// The account as it is now: a sign-in finished (in the browser, with a code, or before a restart).
    pub fn on_account(&mut self, a: AccountInfo, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        let resume = std::mem::take(&mut self.resume);
        let step = self.step;
        self.account = Some(a.clone());
        // This computer had something of its own: which name to keep is asked in front of this.
        if a.pending.is_some() {
            return self.set_say(Tone::Wait, t("cloud.welcome.oneMore"), cx);
        }
        // GitHub came back without signing in (turned down, cut short, refused): why, at once, not after 10 minutes.
        if step == Step::Github
            && let Some(code) = &a.github_failed
        {
            self.poll = None;
            return self.set_say(Tone::Bad, err(code), cx);
        }
        if !a.signed_in {
            return;
        }
        // A new account without its name: the name, right after signing in or on coming back to it.
        let Some(name) = a.name.clone() else {
            if resume || matches!(step, Step::Github | Step::Code) {
                self.go(Step::NewName, window, cx);
            }
            return;
        };
        // An account with its name: it's back. The app takes it in (name, XP), and the window closes once it has.
        self.poll = None;
        self.finished = true;
        let who = format!("{name}{}", tag_text(a.tag));
        self.set_say(Tone::Ok, tp("cloud.welcome.backSay", &[("name", &who)]), cx);
        layer::toast(tp("cloud.welcome.back2", &[("name", &who)]), cx);
        if let Some(o) = Online::global(cx) {
            let cloud = o.read(cx).cloud.clone();
            cx.background_spawn(async move { cloud.kick() }).detach();
        }
    }

    fn state_changed(&mut self, s: &State, _window: &mut Window, cx: &mut Context<Self>) {
        if s.registered == Some(true) && s.hacker_name.as_deref().is_some_and(|n| !n.is_empty()) {
            if self.step == Step::Name || self.step == Step::NewName {
                let who = format!("{}{}", s.hacker_name.clone().unwrap_or_default(), tag_text(s.tag));
                layer::toast(tp("cloud.welcome.hello", &[("name", &who)]), cx);
            }
            self.finish(cx);
        }
    }

    /// Whoever got through the welcome agreed to the Terms by doing so (the line under its buttons): the API records it now.
    fn finish(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.done, true) {
            return;
        }
        self.finished = true;
        self.poll = None;
        let ask = online::ask(cx, |c| {
            let a = account::get(c)?;
            if a.terms.accepted < a.terms.current {
                account::accept_terms(c, a.terms.current)?;
            }
            Ok(())
        });
        cx.background_spawn(async move {
            let _ = ask.await;
        })
        .detach();
        cx.emit(Done);
    }

    // ---------- drawing ----------

    fn say_line(&self, cx: &App) -> Div {
        let (tone, text) = self.say.clone().unwrap_or((Tone::Plain, String::new()));
        let (color, mark) = match tone {
            Tone::Plain => (c("dim"), ""),
            Tone::Ok => (c("green"), "✓ "),
            Tone::Bad => (c("red"), "✕ "),
            Tone::Wait => (c("dim"), ""),
        };
        // The three dots after a wait come one by one, 0 to 3 of them, four steps in 1.2 s (cloud.css `hk-dots`).
        let dots = (tone == Tone::Wait && !text.is_empty()).then(|| {
            let calm = cx.reduce_motion();
            div().flex().children((0..3usize).map(move |i| {
                let dot = div().child(".");
                if calm {
                    return dot.into_any_element();
                }
                dot.with_animation(("hk-dot", i), Animation::new(Duration::from_millis(1200)).repeat().with_max_fps(10.0), move |d, k| d.opacity(if ((k * 4.0) as usize) > i { 1.0 } else { 0.0 })).into_any_element()
            }))
        });
        div().min_h(em(1.4)).flex().text_color(color).child(div().min_w_0().child(if text.is_empty() { String::new() } else { format!("{mark}{text}") })).children(dots)
    }

    fn hint(&self, text: impl Into<SharedString>, flash: bool) -> Div {
        div().mt(px(6.0)).text_color(if flash { c("amber") } else { c("dim") }).text_size(em(0.9)).child(text.into())
    }

    /// A sentence with words in it that act: `{mark}` in the text becomes the label, clickable.
    fn linked(&self, id: &'static str, key: &str, links: Vec<(&str, String, Box<dyn Fn(&mut Window, &mut App)>)>) -> AnyElement {
        let params: Vec<(&str, &str)> = links.iter().map(|(mark, label, _)| (*mark, label.as_str())).collect();
        let text = tp(key, &params);
        let mut marks = Vec::new();
        let mut ranges: Vec<Range<usize>> = Vec::new();
        let mut actions = Vec::new();
        for (_, label, act) in links {
            if let Some(at) = text.find(&label) {
                ranges.push(at..at + label.len());
                marks.push((at..at + label.len(), HighlightStyle { color: Some(c("accent-soft")), underline: Some(UnderlineStyle { thickness: px(1.0), color: Some(c("accent-soft")), wavy: false }), ..Default::default() }));
                actions.push(act);
            }
        }
        InteractiveText::new(id, StyledText::new(text).with_highlights(marks)).on_click(ranges, move |i, window, cx| actions[i](window, cx)).into_any_element()
    }

    fn field(&self, prompt: &'static str, input: &Entity<InputState>, count: Option<String>, window: &Window, cx: &App) -> Div {
        let focused = input.read(cx).focus_handle(cx).contains_focused(window, cx);
        div()
            .flex()
            .items_center()
            .gap(px(9.0))
            .h(px(44.0))
            .mt(px(12.0))
            .mb(px(6.0))
            .px(px(12.0))
            .border_1()
            .border_color(if focused { c("accent") } else { ca("accent", 0.4) })
            .bg(black().opacity(0.42))
            .when(focused, |d| d.shadow(vec![BoxShadow { color: ca("accent", 0.35), offset: point(px(0.0), px(0.0)), blur_radius: px(16.0), spread_radius: px(0.0), inset: false }]))
            .child(div().text_color(c("accent")).font_weight(FontWeight::BOLD).child(prompt))
            .child(div().flex_1().min_w_0().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c("hi")).child(Input::new(input)))
            .children(count.map(|n| div().text_color(c("dim")).text_size(em(0.9)).child(n)))
    }

    fn way(&self, id: &'static str, glyph: AnyElement, title: String, sub: String, cx: &mut Context<Self>, go: fn(&mut Self, &mut Window, &mut Context<Self>)) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(13.0))
            .w_full()
            .min_h(px(54.0))
            .px(px(14.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(ca("accent", 0.4))
            .bg(ca("accent", 0.06))
            .cursor_pointer()
            .aria_label(format!("{title}. {sub}"))
            .hover(|s| s.border_color(c("accent")).bg(ca("accent", 0.15)).shadow(vec![BoxShadow { color: ca("accent", 0.32), offset: point(px(0.0), px(0.0)), blur_radius: px(16.0), spread_radius: px(0.0), inset: false }]))
            .on_click(cx.listener(move |this, _, window, cx| go(this, window, cx)))
            .child(div().flex_none().w(px(18.0)).flex().justify_center().text_color(c("accent")).child(glyph))
            .child(div().flex().flex_col().gap(px(3.0)).min_w_0().child(div().text_color(c("hi")).text_size(em(1.15)).font_weight(FontWeight::BOLD).child(title)).child(div().text_color(c("dim")).text_size(em(0.95)).child(sub)))
    }

    fn back_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        pk_button("w-back", t("cloud.welcome.back"), false).on_click(cx.listener(|this, _, window, cx| this.go(Step::Pick, window, cx)))
    }

    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Div, Div) {
        let me = cx.weak_entity();
        let m = machine();
        match self.step {
            Step::Pick => {
                let a = self.way("w-github", ui::icon(GH, 1.4, c("accent")).into_any_element(), t("cloud.welcome.github"), t("cloud.welcome.githubSub"), cx, |t, w, c| t.github(w, c));
                let e = self.way("w-email", div().font_weight(FontWeight::BOLD).text_size(px(17.0)).child("@").into_any_element(), t("cloud.welcome.email"), t("cloud.welcome.emailSub"), cx, |t, w, c| t.go(Step::Email, w, c));
                let n = self.way("w-name", div().font_weight(FontWeight::BOLD).text_size(px(17.0)).child("$").into_any_element(), t("cloud.welcome.name"), tp("cloud.welcome.nameSub", &[("machine", m)]), cx, |t, w, c| t.go(Step::Name, w, c));
                let terms = self.linked(
                    "w-terms",
                    "cloud.terms.line",
                    vec![
                        ("terms", t("cloud.terms.terms"), Box::new(|_, cx| open_url(&format!("{LEGAL}/terms/"), cx))),
                        ("privacy", t("cloud.terms.privacy"), Box::new(|_, cx| open_url(&format!("{LEGAL}/privacy/"), cx))),
                    ],
                );
                (
                    pk_body()
                        .child(typed("w-link", format!("> {}", t("cloud.welcome.link")), c("dim"), 250.0))
                        .child(typed("w-identify", format!("> {}", t("cloud.welcome.identify")), c("accent-soft"), 950.0))
                        .child(div().flex().flex_col().gap(px(8.0)).mt(px(11.0)).mb(px(6.0)).child(a).child(e).child(n))
                        .child(self.say_line(cx))
                        .child(self.hint(t("cloud.welcome.haveAccount"), false))
                        .child(div().mt(px(10.0)).text_color(c("dim")).text_size(em(0.9)).child(terms)),
                    pk_foot().child(div().flex_1().text_color(c("dim")).child(t("cloud.welcome.footPick"))),
                )
            }
            Step::Name | Step::NewName => {
                let input = self.name.clone();
                let count = input.as_ref().map(|i| format!("{}/{MAX}", i.read(cx).value().chars().count()));
                let ready = self.name_ready(cx);
                let new = self.step == Step::NewName;
                let a = self.account.clone();
                let mut body = pk_body();
                if new {
                    let github = a.as_ref().and_then(|a| a.github.clone());
                    let mark = if github.is_some() { ui::icon(GH, 1.1, c("txt2")).into_any_element() } else { div().child("@").into_any_element() };
                    let who = github.or_else(|| a.as_ref().and_then(|a| a.email.clone())).unwrap_or_default();
                    body = body
                        .child(heading(t("cloud.welcome.newHead")))
                        .child(div().mb(px(8.0)).flex().items_center().gap(px(6.0)).text_color(c("txt2")).child(t("cloud.welcome.signedIn")).child(mark).child(ui::one_line(who).text_color(c("hi")).font_weight(FontWeight::BOLD)))
                        .child(div().mb(px(8.0)).text_color(c("txt2")).line_height(relative(1.5)).child(t("cloud.welcome.lastStep")));
                } else {
                    body = body.child(heading(t("cloud.welcome.nameHead")));
                }
                if let Some(i) = &input {
                    // `.hk-h + .hk-field` has no top margin; after a paragraph the 12 px collapses with its 8 px bottom margin.
                    let field = self.field("$", i, count, window, cx).mt(px(if new { 4.0 } else { 0.0 }));
                    // It shakes once for every refusal (hk-shake: 5 px each way, 0.32 s).
                    body = body.child(if self.shakes > 0 && !cx.reduce_motion() {
                        field.relative().with_animation(("hk-shake", self.shakes), Animation::new(Duration::from_millis(320)), |d, k| d.left(px(shake_at(k)))).into_any_element()
                    } else {
                        field.into_any_element()
                    });
                }
                body = body
                    .child(self.say_line(cx))
                    .child(self.hint(tp("cloud.name.hint1", &[("max", &MAX.to_string())]), self.flash))
                    .child(self.hint(t("cloud.name.hint2"), false));
                if new && let Some(hint) = a.as_ref().and_then(|a| a.email_hint.clone()) {
                    let text = marked(&tp("cloud.welcome.hintOther", &[("email", &hint)]), bold(c("hi")));
                    let go = pk_button("w-hint", t("cloud.welcome.hintGo"), true).on_click(cx.listener(|this, _, window, cx| {
                        this.email = this.account.as_ref().and_then(|a| a.email_hint.clone()).unwrap_or_default();
                        this.send_code(window, cx);
                    }));
                    body = body.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .mt(px(12.0))
                            .px(px(10.0))
                            .py(px(8.0))
                            .border_1()
                            .border_color(ca("accent", 0.3))
                            .rounded(px(6.0))
                            .bg(ca("accent", 0.06))
                            .text_color(c("txt2"))
                            .child(div().flex_1().min_w_0().child(text))
                            .child(div().flex_none().child(go)),
                    );
                }
                let enter = pk_button("w-enter", t("cloud.welcome.enter"), true);
                let enter = if ready { enter.on_click(cx.listener(|this, _, window, cx| this.submit_name(window, cx))) } else { pk_off(enter) };
                let note = if new { t("cloud.welcome.footNew") } else { tp("cloud.welcome.footName", &[("machine", m)]) };
                (body, pk_foot().child(self.back_button(cx)).child(div().flex_1().min_w_0().text_color(c("dim")).child(note)).child(enter))
            }
            Step::Email => {
                let input = self.email_in.clone();
                let mut body = pk_body().child(heading(t("cloud.welcome.emailHead")));
                if let Some(i) = &input {
                    body = body.child(self.field("@", i, None, window, cx).mt(px(0.0)));
                }
                body = body.child(self.say_line(cx)).child(self.hint(t("cloud.welcome.emailHint"), false));
                let send = pk_button("w-send", t("cloud.welcome.sendCode"), true).on_click(cx.listener(|this, _, window, cx| this.send_code(window, cx)));
                (body, pk_foot().child(self.back_button(cx)).child(div().flex_1()).child(send))
            }
            Step::Code => {
                let text = marked(&tp("cloud.welcome.codeSent", &[("email", &self.email)]), bold(c("hi")));
                let again = me.clone();
                let other = me.clone();
                let links = self.linked(
                    "w-nocode",
                    "cloud.welcome.noCode",
                    vec![
                        (
                            "again",
                            t("cloud.welcome.newCode"),
                            Box::new(move |window, cx| {
                                let _ = again.update(cx, |this, cx| this.send_code(window, cx));
                            }),
                        ),
                        (
                            "other",
                            t("cloud.welcome.otherAddress"),
                            Box::new(move |window, cx| {
                                let _ = other.update(cx, |this, cx| this.go(Step::Email, window, cx));
                            }),
                        ),
                    ],
                );
                let mut body = pk_body()
                    .child(heading(t("cloud.welcome.codeHead")))
                    .child(div().mb(px(8.0)).text_color(c("txt2")).line_height(relative(1.5)).child(text));
                if let Some(i) = self.code_in.clone() {
                    body = body.child(self.field("#", &i, None, window, cx).mt(px(4.0)));
                }
                body = body.child(self.say_line(cx)).child(div().mt(px(6.0)).text_color(c("dim")).text_size(em(0.9)).child(links));
                let verify = pk_button("w-verify", t("cloud.welcome.signIn"), true).on_click(cx.listener(|this, _, window, cx| this.verify(window, cx)));
                (body, pk_foot().child(self.back_button(cx)).child(div().flex_1()).child(verify))
            }
            Step::Github => {
                let again = me.clone();
                let links = self.linked(
                    "w-notab",
                    "cloud.welcome.noTab",
                    vec![(
                        "again",
                        t("cloud.welcome.openAgain"),
                        Box::new(move |window, cx| {
                            let _ = again.update(cx, |this, cx| this.github(window, cx));
                        }),
                    )],
                );
                (
                    pk_body()
                        .child(heading(t("cloud.welcome.githubHead")))
                        .child(div().mb(px(8.0)).text_color(c("txt2")).line_height(relative(1.5)).child(t("cloud.welcome.githubWait")))
                        .child(self.say_line(cx))
                        .child(div().mt(px(6.0)).text_color(c("dim")).text_size(em(0.9)).child(links)),
                    pk_foot().child(self.back_button(cx)).child(div().flex_1()),
                )
            }
        }
    }
}

fn heading(text: String) -> Div {
    div().mb(px(7.0)).text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(em(0.82)).child(text)
}

/// A line that types itself once, as at a console: `wait` ms, then its letters in 0.7 s.
fn typed(id: &'static str, text: String, color: Hsla, wait: f32) -> impl IntoElement {
    let total = wait + 700.0;
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
    div().mb(px(3.0)).whitespace_nowrap().text_color(color).with_animation(id, Animation::new(Duration::from_millis(total as u64)), move |line, at| {
        let shown = ends[((at * total - wait).max(0.0) / 700.0 * (ends.len() - 1) as f32).round() as usize];
        line.child(StyledText::new(text.clone()).with_highlights([(shown..text.len(), HighlightStyle { color: Some(transparent_black()), ..Default::default() })]))
    })
}

impl Focusable for Welcome {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Welcome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (body, foot) = self.body(window, cx);
        // `.pk` sets its own 12 px; `#cloudui.first` blurs what is behind by 8.
        orbiterm_ui::scope::dialog(div()
            .id("welcome")
            .track_focus(&self.focus)
            .key_context("Welcome")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(c("deep").opacity(0.78))
            .font_family(mono())
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if this.step != Step::Pick && !this.finished {
                        this.go(Step::Pick, window, cx);
                    }
                }
            }))
            .child(
                pk(38.4)
                    .id("welcome-box")
                    .role(Role::Dialog)
                    .aria_label("ORBITERM")
                    .child(pk_title("ORBITERM", t("cloud.welcome.for"), None, cx))
                    .child(body)
                    .child(foot)
                    .backdrop(DIALOG.0, DIALOG.1, px(12.0)),
            )
            .backdrop(8.0, 1.0, px(0.0)))
    }
}
