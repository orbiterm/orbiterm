//! The sign-in steps: GitHub in the browser, the e-mail code, and what the account says when it is through.
use super::*;

impl Welcome {
    /// Asks the server with a token to sign in with, taken first when there is none yet (the first time a sign-in starts).
    pub(super) fn ask_signing<T: Send + 'static>(&self, ask: impl FnOnce(&Client) -> ApiResult<T> + Send + 'static, cx: &mut Context<Self>) -> Task<Result<T, String>> {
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

    pub(super) fn github(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    pub(super) fn watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let until = Instant::now() + account::POLL_FOR;
        self.poll = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(account::POLL_EVERY).await;
                let Ok(asked) = this.update(cx, |this, cx| {
                    if this.step != Step::Github || this.finished {
                        return None;
                    }
                    if Instant::now() > until {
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

    pub(super) fn load_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = online::ask(cx, account::get);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(a) = ask.await {
                let _ = this.update_in(cx, |this, window, cx| this.on_account(a, window, cx));
            }
        })
        .detach();
    }

    pub(super) fn send_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn verify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn state_changed(&mut self, s: &State, _window: &mut Window, cx: &mut Context<Self>) {
        if s.registered == Some(true) && s.hacker_name.as_deref().is_some_and(|n| !n.is_empty()) {
            if self.step == Step::Name || self.step == Step::NewName {
                let who = format!("{}{}", s.hacker_name.clone().unwrap_or_default(), tag_text(s.tag));
                layer::toast(tp("cloud.welcome.hello", &[("name", &who)]), cx);
            }
            self.finish(cx);
        }
    }

    /// Whoever got through the welcome agreed to the Terms by doing so (the line under its buttons): the API records it now.
    pub(super) fn finish(&mut self, cx: &mut Context<Self>) {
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
        // It goes off as the other dialogs do; then the app takes it away.
        self.closed = Some(Instant::now());
        let wait = if cx.reduce_motion() { Duration::ZERO } else { crt::OFF };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |_, cx| cx.emit(Done));
        })
        .detach();
        cx.notify();
    }
}
