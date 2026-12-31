//! The welcome (first launch): sign in with GitHub, sign in with a code sent by e-mail, or just pick a hacker name and go on as
//! a guest. Three ways in, alike and none pushed. A new account picks its name next. It stays until there is a name
//! (cloud.js openFirst / welcome).

mod parts;
mod signin;
mod steps;

use parts::*;
use super::{err, machine, tag_text};
use super::heading;
use crate::chrome::{pk, pk_body, pk_button, pk_edge, pk_foot, pk_note, pk_off, pk_title};
use crate::common::{bold, marked, open_url};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEditorStyle, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::account::{self, AccountInfo};
use orbiterm_cloud::cloud::{Outcome, State};
use orbiterm_cloud::{ApiResult, Client};
use orbiterm_ui::backdrop::{BackdropExt, DIALOG};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::crt::{self, crt};
use orbiterm_ui::glow::glow;
use orbiterm_ui::scope::cpx;
use orbiterm_ui::{self as ui, c, ca, em, layer, mono};
use std::ops::Range;
use std::time::{Duration, Instant};

const MAX: usize = 16;
const LEGAL: &str = "https://orbiterm.dev";
const GH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="#000" d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8z"/></svg>"##;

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
    opened: Instant,
    closed: Option<Instant>,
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
            opened: Instant::now(),
            closed: None,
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
                let input = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("cloud.name.placeholder")).default_value(if login.chars().count() >= 2 { login } else { String::new() }));
                self.subs.push(cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, window, cx| match ev {
                    InputEvent::Change => this.name_changed(input, window, cx),
                    InputEvent::PressEnter { .. } => this.submit_name(window, cx),
                    _ => {}
                }));
                input.update(cx, |s, cx| {
                    s.set_editor_style(hand::typed(field_style()));
                    s.focus(window, cx);
                    s.select_all(window, cx);
                });
                self.name = Some(input);
            }
            Step::Email => {
                let email = self.email.clone();
                let input = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("cloud.welcome.emailPlaceholder")).default_value(email));
                self.subs.push(cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
                    if matches!(ev, InputEvent::PressEnter { .. }) {
                        this.send_code(window, cx);
                    }
                }));
                input.update(cx, |s, cx| {
                    s.set_editor_style(hand::typed(field_style()));
                    s.focus(window, cx)
                });
                self.email_in = Some(input);
            }
            Step::Code => {
                let input = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("cloud.welcome.codePlaceholder")));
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
                input.update(cx, |s, cx| {
                    s.set_editor_style(hand::typed(field_style()));
                    s.focus(window, cx)
                });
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
            .bg(hand::dimmed(c("deep").opacity(0.78)))
            .children(hand::veil())
            .font_family(mono())
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if this.step != Step::Pick && !this.finished {
                        this.go(Step::Pick, window, cx);
                    }
                }
            }))
            .child(crt(
                pk(38.4)
                    .max_w(relative(0.92))
                    .id("welcome-box")
                    .role(Role::Dialog)
                    .aria_label("ORBITERM")
                    .child(pk_title("ORBITERM", t("cloud.welcome.for"), None))
                    .child(body)
                    .child(foot)
                    .child(pk_edge())
                    .backdrop(DIALOG.0, DIALOG.1, cpx(12.0)),
                self.opened,
                self.closed,
            ))
            .backdrop(8.0, 1.0, px(0.0)))
    }
}
