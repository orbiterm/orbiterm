//! What goes to her from the app, and what she asks of it.
use super::*;

/// `file.rs:42` out of a line of text.
pub(super) fn file_line(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'_' | b'.' | b'-')) {
            i += 1;
        }
        if i == start {
            // Maybe inside a letter of several bytes: nothing is cut out of the text here.
            i += 1;
            continue;
        }
        let word = &text[start..i];
        let named = word.rsplit_once('.').is_some_and(|(name, kind)| !name.is_empty() && !kind.is_empty() && kind.bytes().all(|c| c.is_ascii_alphanumeric()));
        if i < b.len() && b[i] == b':' && named {
            let digits = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 {
                return Some(format!("{word}:{}", &text[i + 1..i + 1 + digits]));
            }
        }
    }
    None
}

impl Overlay {
    pub(super) fn take(&mut self, m: Incoming, cx: &mut Context<Self>) {
        match m {
            Incoming::Flush => self.pump(cx),
            Incoming::Note(note) => self.note(note, cx),
        }
    }

    pub(super) fn note(&mut self, note: Note, cx: &mut Context<Self>) {
        match note {
            Note::Active(on) => {
                if !on {
                    self.release_cursor();
                }
                self.moved(cx);
                if on && self.shown {
                    self.send(json!({ "type": "appActive" }));
                }
            }
            #[cfg(target_os = "macos")]
            Note::Hidden => self.moved(cx),
            Note::Front => self.poll_windows(cx),
            Note::Screens => self.screens_changed(cx),
            Note::Awake(awake) => {
                if !awake {
                    self.release_cursor();
                    self.last_sulk = None;
                }
                self.asleep = !awake;
                self.sync_active(cx);
            }
        }
    }

    /// Her actions on the app (views, taps, closing terminals) stop the moment she is switched off or hidden.
    pub(super) fn message(&mut self, v: &Value, cx: &mut Context<Self>) {
        let Some(kind) = v.get("type").and_then(Value::as_str) else { return };
        let acts = matches!(kind, "openView" | "navTap" | "closeTerminal" | "hideTerminal");
        if acts && (!Self::enabled(cx) || !self.shown) {
            return;
        }
        let num = |o: &Value, k: &str| o.get(k).and_then(Value::as_f64).filter(|n| n.is_finite());
        let text = |k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty() && s.len() <= 512).map(str::to_owned);
        let host = || cx.try_global::<crate::Hosted>().map(|h| h.0.clone());
        match kind {
            "ready" => self.page_ready(cx),
            "loadFailed" => asset::load_failed(cx),
            "hitRect" => {
                self.hit = v.get("rect").filter(|r| r.is_object()).and_then(|r| {
                    let (x, y, w, h) = (num(r, "x")?, num(r, "y")?, num(r, "w")?, num(r, "h")?);
                    let (pw, ph) = self.view()?.size();
                    // She is drawn about 136 x 256: never accept more than twice that, and keep the origin on the panel.
                    Some(Rect { x: x.clamp(0.0, pw), y: y.clamp(0.0, ph), w: w.clamp(0.0, 300.0), h: h.clamp(0.0, 520.0) })
                });
                self.update_hit_test();
            }
            "dragging" => {
                let on = v.get("on").and_then(Value::as_bool) == Some(true);
                if on && !self.dragging {
                    self.drag_since = Instant::now();
                    self.start_drag_watch(cx);
                }
                self.dragging = on;
                self.crossed = false;
                if !on {
                    self.stop_drag_watch();
                }
                self.update_hit_test();
            }
            "crossScreen" => {
                if let (Some(dir), Some(y)) = (num(v, "dir"), num(v, "y")) {
                    self.cross_screen(dir as i32, y, cx);
                }
            }
            // What her hands do in the app runs after this: it draws windows and tells her things in turn.
            "openView" => {
                // Going back to the dashboard undoes her mischief and activates nothing: allowed in the background.
                if let (Some(view), Some(host)) = (text("view"), host())
                    && (sys::app_active() || view == "dash")
                {
                    cx.defer(move |cx| host.open_view(&view, cx));
                }
            }
            "navTap" => {
                if let (Some(id), Some(host)) = (text("id"), host())
                    && (sys::app_active() || id == "settings:close")
                {
                    cx.defer(move |cx| host.nav_tap(&id, cx));
                }
            }
            "closeTerminal" => {
                let (Some(id), Some(host)) = (text("id"), host()) else { return };
                let active = sys::app_active();
                // Not while the user is still typing there: she keeps waiting at the X and asks again.
                if active && self.typed.get(&id).is_some_and(|t| t.elapsed() < Duration::from_millis(1200)) {
                    return;
                }
                cx.defer(move |cx| {
                    if !active || host.press_close(&id, cx) {
                        send(json!({ "type": "closeDone", "id": id }), cx);
                    }
                });
            }
            "grabReady" => {
                if let (Some(x), Some(y)) = (num(v, "x"), num(v, "y")) {
                    self.begin_hold((x, y), num(v, "ms").unwrap_or(2500.0).clamp(0.0, 10_000.0), cx);
                }
            }
            "grabHand" => {
                if let (true, Some(x), Some(y)) = (self.held, num(v, "x"), num(v, "y")) {
                    self.hold_target = (x, y);
                }
            }
            "hideTerminal" => {
                if let (true, Some(id), Some(host)) = (sys::app_active(), text("id"), host()) {
                    cx.defer(move |cx| host.hide_terminal(&id, cx));
                }
            }
            _ => {}
        }
    }

    /// Her page says `ready` once `window.__mascot` exists. Not when the document is done: it finishes before its module script
    /// has run, so everything sent then went nowhere.
    pub(super) fn page_ready(&mut self, cx: &mut Context<Self>) {
        self.loaded = true;
        // A new page has none of the lists yet.
        self.forget_lists();
        self.last_idle = -1.0;
        self.send(json!({ "type": "mischief", "level": crate::mischief() }));
        self.send_screen();
        self.sync_active(cx);
        if self.shown {
            self.poll_windows(cx);
            self.push_terminals();
            self.greet();
        }
    }

    pub(super) fn send(&self, event: Value) {
        if !self.loaded {
            return;
        }
        self.outbox.borrow_mut().push(event);
        let _ = self.inbox.try_send(Incoming::Flush);
    }

    pub(super) fn sessions(&mut self, list: &[SessionBrief]) {
        for b in list.iter().filter(|b| b.live) {
            if let Some(prev) = self.status.get(&b.id).filter(|p| **p != b.status).cloned()
                && (b.status == "waiting" || (b.status == "idle" && (prev == "busy" || prev == "waiting")) || b.status == "failed") {
                    self.send(json!({ "type": "sessionStatus", "sid": b.id, "status": b.status, "prev": prev }));
                }
            self.status.insert(b.id.clone(), b.status.clone());
        }
        self.push_terminals();
    }

    pub(super) fn native_events(&mut self, events: &[NativeEvent]) {
        if !self.loaded {
            return;
        }
        for e in events {
            if e.kind == "result" {
                if let Some(ok) = e.ok {
                    let mut p = json!({ "type": "toolResult", "sid": e.sid, "ok": ok });
                    if let Some(loc) = (!ok).then(|| file_line(&e.label).or_else(|| file_line(&e.meta))).flatten() {
                        p["loc"] = loc.into();
                    }
                    self.send(p);
                }
            } else if e.kind == "sys" && (e.meta.to_lowercase().contains("err") || e.label.to_lowercase().contains("err")) {
                let mut p = json!({ "type": "sysErr", "sid": e.sid });
                if let Some(loc) = file_line(&e.label).or_else(|| file_line(&e.meta)) {
                    p["loc"] = loc.into();
                }
                self.send(p);
            }
        }
    }

    pub(super) fn social(&mut self, text: &str) {
        let Ok(o) = serde_json::from_str::<Value>(text) else { return };
        match o.get("type").and_then(Value::as_str) {
            Some("xp") if o["levelUp"] == true || o["rankUp"] == true => self.send(json!({ "type": "levelup", "level": o.get("level").cloned().unwrap_or(json!(0)) })),
            Some("badge" | "badge_unlock") => self.send(json!({ "type": "badge" })),
            _ => {}
        }
    }

    /// The user typed into a chat terminal: she hears of it at most once in about 2 s for each chat.
    pub(super) fn typing(&mut self, chat: &str) {
        if chat.is_empty() {
            return;
        }
        self.typed.insert(chat.to_owned(), Instant::now());
        if !self.loaded || !self.shown || crate::mischief() == 0 {
            return;
        }
        if self.typing_sent.get(chat).is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.typing_sent.insert(chat.to_owned(), Instant::now());
        self.send(json!({ "type": "typing", "id": chat }));
    }

    pub(super) fn idle(&mut self, seconds: f64) {
        if !self.loaded {
            return;
        }
        if (seconds - self.last_idle).abs() < 1.5 && !(self.last_idle >= 2.0 && seconds < 2.0) {
            return;
        }
        self.last_idle = seconds;
        self.send(json!({ "type": "idle", "seconds": seconds }));
    }
}
