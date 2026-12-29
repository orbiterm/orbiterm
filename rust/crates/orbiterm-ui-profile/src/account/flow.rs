//! Signing in: the GitHub / e-mail flow and the sync switch.
use super::*;

pub(super) struct SyncSwitch(pub(super) Rc<dyn Fn(bool, &mut App)>);

impl Global for SyncSwitch {}

/// What a click on "sync settings across your computers" does. Without it the row isn't there.
pub fn set_sync(change: impl Fn(bool, &mut App) + 'static, cx: &mut App) {
    cx.set_global(SyncSwitch(Rc::new(change)));
}

pub(super) fn sync_on() -> bool {
    prefs::string("sync.on").as_deref() != Some("0")
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    None,
    Email,
    Code,
}

pub(super) struct Flow {
    pub(super) mode: Mode,
    pub(super) email: String,
    pub(super) msg: String,
    pub(super) bad: bool,
    pub(super) busy: bool,
    /// Waiting for the browser; a new one ends it.
    pub(super) wait: Option<Task<()>>,
    /// The merge that was asked about.
    pub(super) asked: Option<String>,
}

pub(super) struct FlowGlobal(pub(super) Entity<Flow>);

impl Global for FlowGlobal {}

pub(super) fn flow(cx: &mut App) -> Entity<Flow> {
    if let Some(f) = cx.try_global::<FlowGlobal>() {
        return f.0.clone();
    }
    let f = cx.new(|_| Flow { mode: Mode::None, email: String::new(), msg: String::new(), bad: false, busy: false, wait: None, asked: None });
    cx.set_global(FlowGlobal(f.clone()));
    f
}

/// Signs in with GitHub: the browser does it, and this program follows for ten minutes.
pub fn github(cx: &mut App) {
    flow(cx).update(cx, Flow::github);
}

/// A sign-in met another account and nobody was asked yet which name stays.
pub(crate) fn to_ask(cx: &mut App) -> Option<Pending> {
    let p = mine(cx).read(cx).account.as_ref()?.pending.clone()?;
    (flow(cx).read(cx).asked.as_ref() != Some(&p.id) && p.mine.is_object() && p.theirs.is_object()).then_some(p)
}

pub(crate) fn ask_pending(window: &mut Window, cx: &mut App) {
    if let Some(p) = to_ask(cx) {
        flow(cx).update(cx, |f, _| f.asked = Some(p.id.clone()));
        merge_sheet(p, window, cx);
    }
}

impl Flow {
    pub(super) fn say(&mut self, msg: impl Into<String>, bad: bool, cx: &mut Context<Self>) {
        self.msg = msg.into();
        self.bad = bad;
        cx.notify();
    }

    pub(super) fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.say("", false, cx);
    }

    pub(super) fn github(&mut self, cx: &mut Context<Self>) {
        self.say(t("account.github.opening"), false, cx);
        let was = mine(cx).read(cx).account.as_ref().map(|a| (a.signed_in, a.github.clone()));
        let start = online::ask(cx, account::github_start);
        self.wait = Some(cx.spawn(async move |this, cx| {
            match start.await {
                // The browser is opened at GitHub's own page and nowhere else.
                Ok(url) if !url.starts_with("https://github.com/login/oauth/authorize?") => {
                    let _ = this.update(cx, |this, cx| this.say(t("notes.si.githubOff"), true, cx));
                    return;
                }
                Ok(url) => _ = this.update(cx, |this, cx| {
                    cx.open_url(&url);
                    this.say(t("account.github.finish"), false, cx);
                }),
                Err(e) => {
                    let _ = this.update(cx, |this, cx| this.say(err_text(&e.code), true, cx));
                    return;
                }
            }
            let until = Instant::now() + account::POLL_FOR;
            while Instant::now() < until {
                cx.background_executor().timer(account::POLL_EVERY).await;
                let Ok(ask) = this.update(cx, |_, cx| online::ask(cx, account::get)) else { return };
                let Ok(info) = ask.await else { continue };
                let done = this.update(cx, |this, cx| {
                    let failed = info.github_failed.clone();
                    let changed = info.pending.is_some() || was.as_ref().is_none_or(|(signed, github)| *signed != info.signed_in || *github != info.github);
                    if failed.is_some() || changed {
                        mine(cx).update(cx, |m, cx| m.set_account(info, cx));
                    }
                    match failed {
                        Some(why) => this.say(err_text(&why), true, cx),
                        None if changed => this.signed_in(cx),
                        None => return false,
                    }
                    true
                });
                if !matches!(done, Ok(false)) {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| this.say("", false, cx));
        }));
    }

    pub(super) fn signed_in(&mut self, cx: &mut Context<Self>) {
        self.set_mode(Mode::None, cx);
        let Some(a) = mine(cx).read(cx).account.clone().filter(|a| a.pending.is_none()) else { return };
        layer::toast(a.github.or(a.email).map_or_else(|| t("account.toast.signedIn"), |who| tp("account.toast.signedInAs", &[("who", &who)])), cx);
        refresh_cloud(cx);
    }

    /// Sends a code to `email`; the one typed before when it is empty.
    pub(super) fn send_code(&mut self, email: &str, cx: &mut Context<Self>) {
        self.email = email.trim().to_owned();
        if self.busy || self.email.is_empty() {
            return;
        }
        if !account::email_ok(&self.email) {
            return self.say(err_text("bad_email"), true, cx);
        }
        self.busy = true;
        self.say(t("account.code.sending"), false, cx);
        let email = self.email.clone();
        let task = online::ask(cx, move |c| account::email_start(c, &email));
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match got {
                    Err(e) => this.say(err_text(&e.code), true, cx),
                    Ok(()) => {
                        this.mode = Mode::Code;
                        this.say(tp("account.code.sent", &[("email", &this.email)]), false, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn verify(&mut self, code: &str, cx: &mut Context<Self>) {
        let Some(code) = account::clean_code(code).filter(|_| !self.busy) else { return };
        self.busy = true;
        self.say(t("account.code.checking"), false, cx);
        let email = self.email.clone();
        let task = online::ask(cx, move |c| account::email_verify(c, &email, &code));
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match got {
                    Err(e) => this.say(err_text(&e.code), true, cx),
                    Ok((_, info)) => {
                        mine(cx).update(cx, |m, cx| m.set_account(info, cx));
                        this.signed_in(cx);
                    }
                }
            });
        })
        .detach();
    }
}
