//! The corner's notes about a build: one is out, the app updated by itself, a required one restarts it (messages.js update,
//! updated and restart notices).

use super::notes;
use super::update::install;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::cloud::State;
use orbiterm_cloud::feed;
use orbiterm_ui::notice::{self, Coming, IN_MS, Look, OUT_MS, Stand, Tag, head, tag_words};
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::{self as ui, c, layer, pt};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq)]
enum Kind {
    /// A build is out.
    Update(String),
    /// The app updated by itself: its top changes, once the notes came.
    Updated { version: String, lines: Option<Vec<String>> },
    /// A required build restarts the app at this time.
    Restart { version: String, at_ms: f64 },
}

/// What a click on a note asks of the app.
#[derive(Clone, Copy)]
pub enum NoticeEvent {
    /// Show the update window.
    OpenUpdate,
    /// Show what's new in the version you are on (`whatsnew::open_whats_new`).
    OpenWhatsNew,
}

pub struct Notices {
    shown: Option<Kind>,
    queue: Vec<Kind>,
    /// Do not disturb: a build that is out waits (a required restart never does).
    pub quiet: bool,
    timer: Option<Task<()>>,
    /// Since when it stands, or is on its way out.
    since: Instant,
    leaving: bool,
    /// It took another's place: it doesn't slide in.
    again: bool,
    coming: Coming,
    over: bool,
    seen_error: Option<String>,
    seen_name_error: Option<String>,
    _sub: Option<Subscription>,
}

impl EventEmitter<NoticeEvent> for Notices {}

const SHOW_FOR: Duration = Duration::from_secs(12);

impl Notices {
    /// A note is up that isn't on its way out.
    pub fn stands(&self) -> bool {
        self.shown.is_some() && !self.leaving
    }

    /// The strip of a build that is out is up: it leaves by itself, the other notes stay until they are closed.
    pub fn passing(&self) -> bool {
        matches!(self.shown, Some(Kind::Update(_)))
    }

    /// The restart of a required build is told: nothing goes over that.
    pub fn restarting(&self) -> bool {
        matches!(self.shown, Some(Kind::Restart { .. }))
    }

    pub fn new(cx: &mut Context<Self>) -> Self {
        let sub = Online::global(cx).map(|o| {
            cx.subscribe(&o, |this, _, ev: &OnlineEvent, cx| this.take(ev, cx))
        });
        Notices { shown: None, queue: Vec::new(), quiet: false, timer: None, since: Instant::now(), leaving: false, again: false, coming: Coming::default(), over: false, seen_error: None, seen_name_error: None, _sub: sub }
    }

    /// What the line to the server says: a build is out, a forced restart is near or off, the state changed.
    pub fn take(&mut self, ev: &OnlineEvent, cx: &mut Context<Self>) {
        match ev {
            OnlineEvent::UpdateReady { version, .. } => self.add(Kind::Update(version.clone()), cx),
            OnlineEvent::ForceWarning { version, at_ms } => self.add(Kind::Restart { version: version.clone(), at_ms: *at_ms }, cx),
            OnlineEvent::ForceOver => self.over(cx),
            OnlineEvent::State => {
                if let Some(o) = Online::global(cx) {
                    let s = o.read(cx).state.clone();
                    self.errors(&s, cx);
                }
            }
            OnlineEvent::Live(_) => {}
        }
    }

    /// An update that failed, a name the API refused once it was back: said once each.
    fn errors(&mut self, s: &State, cx: &mut Context<Self>) {
        if s.update_error != self.seen_error {
            if let Some(e) = &s.update_error {
                layer::toast_error(t(if e == "not_writable" { "cloud.update.notWritable" } else { "cloud.update.failed" }), cx);
            }
            self.seen_error = s.update_error.clone();
        }
        if s.name_error != self.seen_name_error {
            if let Some(e) = &s.name_error {
                layer::toast_error(
                    t(match e.as_str() {
                        "name_full" => "cloud.name.fullSaved",
                        "name_reserved" => "cloud.name.reservedSaved",
                        _ => "cloud.name.saveFailed",
                    }),
                    cx,
                );
            }
            self.seen_name_error = s.name_error.clone();
        }
    }

    /// The app updated by itself since it last ran: the note at once, its top changes as soon as the notes come.
    pub fn updated(&mut self, version: &str, build: i64, cx: &mut Context<Self>) {
        self.add(Kind::Updated { version: version.to_owned(), lines: None }, cx);
        if !notes::ON {
            return;
        }
        let version = version.to_owned();
        cx.spawn(async move |this, cx| {
            let ask = |cx: &mut AsyncApp| cx.update(|cx| online::ask(cx, move |c| feed::release_of_build(c, build)));
            let mut got = ask(cx).await.ok().flatten();
            if got.is_none() {
                // One more try a little later: the network may still be waking up.
                cx.background_executor().timer(Duration::from_secs(8)).await;
                got = ask(cx).await.ok().flatten();
            }
            let Some(r) = got else { return };
            let (top, _) = notes::arrange(&r.notes, &[]);
            let lines: Vec<String> = top.iter().map(|l| notes::short(&l.text)).collect();
            let _ = this.update(cx, |this, cx| {
                for k in this.queue.iter_mut().chain(this.shown.iter_mut()) {
                    if let Kind::Updated { version: v, lines: l } = k
                        && *v == version
                    {
                        *l = Some(lines.clone());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn add(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if self.quiet && matches!(kind, Kind::Update(_)) {
            return;
        }
        if self.shown.as_ref() == Some(&kind) || self.queue.contains(&kind) {
            return;
        }
        let restart = matches!(kind, Kind::Restart { .. });
        if restart {
            ui::sound::play("wait");
        }
        match &self.shown {
            // Nothing goes over a restart. What a newer note covers comes back after it, but a build that is out was said.
            Some(Kind::Restart { .. }) if !restart => self.queue.push(kind),
            Some(old) => {
                if !matches!(old, Kind::Update(_) | Kind::Restart { .. }) || (restart && matches!(old, Kind::Update(_))) {
                    self.queue.insert(0, old.clone());
                }
                self.show(Some(kind), cx);
            }
            None => self.show(Some(kind), cx),
        }
        cx.notify();
    }

    fn show(&mut self, kind: Option<Kind>, cx: &mut Context<Self>) {
        self.timer = None;
        self.again = self.stands();
        (self.shown, self.leaving, self.since) = (kind, false, Instant::now());
        self.coming.forget();
        // The "updated" note and the restart stay until they're closed; the others go by themselves.
        if matches!(self.shown, Some(Kind::Update(_))) {
            self.timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SHOW_FOR).await;
                let _ = this.update(cx, |this, cx| this.close(cx));
            }));
        }
        cx.notify();
    }

    /// It slides out; then what waits comes.
    fn close(&mut self, cx: &mut Context<Self>) {
        if !self.stands() {
            return;
        }
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(OUT_MS as u64)).await;
            let _ = this.update(cx, |this, cx| {
                if this.leaving {
                    this.shown = None;
                    let next = if this.queue.is_empty() { None } else { Some(this.queue.remove(0)) };
                    this.show(next, cx);
                }
            });
        }));
        (self.leaving, self.since) = (true, Instant::now());
        cx.notify();
    }

    /// The required restart isn't coming any more.
    fn over(&mut self, cx: &mut Context<Self>) {
        self.queue.retain(|k| !matches!(k, Kind::Restart { .. }));
        if matches!(self.shown, Some(Kind::Restart { .. })) {
            self.close(cx);
        }
    }
}

/// What a note's strip says.
fn says(who: String) -> Div {
    notice::whose().child(div().flex_none().child(who))
}

/// The strip of a note: its plate, what it says, then the rest.
fn strip(tag: Tag, who: String, rest: impl IntoIterator<Item = AnyElement>) -> Div {
    head(tag, std::iter::once(says(who).into_any_element()).chain(rest))
}

/// A line of what's new: `›` before it.
fn news(line: String, tint: Hsla) -> Div {
    div().relative().pl(pt(14.0)).text_color(c("hi")).line_height(relative(1.55)).child(div().absolute().left(pt(1.0)).text_color(tint).font_weight(FontWeight::BOLD).child("›")).child(ui::one_line(line))
}

/// `.mb-actions button`, in the card's glow.
fn action(id: &'static str, label: String, main: bool, glow: Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex()
        .flex_none()
        .items_center()
        .h(pt(26.0))
        .px(pt(12.0))
        .rounded(pt(4.0))
        .border_1()
        .whitespace_nowrap()
        .cursor(ui::shape::pointer())
        .map(|d| if main { d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD) } else { d.border_color(glow.opacity(0.5)).text_color(c("txt")) })
        .hover(move |s| {
            let s = s.border_color(c("accent")).shadow(vec![notice::light(glow.opacity(0.4), 10.0)]);
            if main { s.bg(c("accent-soft")) } else { s.text_color(c("hi")) }
        })
        .child(label)
}

impl Notices {
    /// What is in a note, its glow, and whether a press on it opens something.
    fn face(&self, kind: Kind, light: f32, cx: &mut Context<Self>) -> (Look, Option<NoticeEvent>, Div) {
        let close = |glow: Hsla, cx: &mut Context<Self>| {
            let x = notice::close(t("messages.close"), glow).ml_auto().on_click(cx.listener(|this, _, _, cx| {
                // Not a click on the note itself.
                cx.stop_propagation();
                this.close(cx);
            }));
            x.into_any_element()
        };
        match kind {
            Kind::Update(version) => {
                let tint = c("cyan");
                let tag = Tag::strip(tag_words(&t("messages.update.tag")), tint).light(light);
                let see = div().flex_none().text_size(pt(10.0)).text_color(c("dim")).font_weight(FontWeight::NORMAL).child(t("messages.update.see"));
                (Look::new(tint), Some(NoticeEvent::OpenUpdate), head(tag, [says(tp("messages.update.out", &[("version", &version)])).child(see).into_any_element()]))
            }
            Kind::Updated { version, lines } => {
                let tint = c("cyan");
                let tag = Tag::new(tag_words(&t("messages.updated.tag")), tint).light(light);
                let lines = lines.unwrap_or_default();
                let foot = div()
                    .flex()
                    .items_baseline()
                    .gap(pt(10.0))
                    .px(pt(12.0))
                    .pt(pt(5.0))
                    .pb(pt(9.0))
                    .child(ui::one_line(t("messages.updated.foot")).flex_1().text_size(pt(10.0)).text_color(c("dim")))
                    .child(div().flex_none().text_color(tint).child(t("messages.update.see")));
                let body = div()
                    .child(strip(tag, tp("messages.updated.on", &[("version", &version)]), [close(tint, cx)]))
                    .when(!lines.is_empty(), |d| d.child(div().px(pt(12.0)).pt(pt(8.0)).children(lines.into_iter().map(|l| news(l, tint)))))
                    .child(foot);
                (Look::new(tint), Some(NoticeEvent::OpenWhatsNew), body)
            }
            Kind::Restart { version, at_ms } => {
                let tint = c("warn");
                let tag = Tag::new(tag_words(&t("messages.restart.tag")), tint).light(light);
                let words = div().px(pt(12.0)).pt(pt(9.0)).pb(pt(4.0)).text_color(c("hi")).text_size(pt(13.0)).line_height(relative(1.45)).child(tp("messages.restart.text", &[("version", &version)]));
                let now = action("restart-now", t("messages.restart.now"), true, tint).on_click(cx.listener(|this, _, _, cx| {
                    this.queue.retain(|k| !matches!(k, Kind::Restart { .. }));
                    this.close(cx);
                    install(cx);
                }));
                let later = action("restart-ok", t("messages.ok"), false, tint).on_click(cx.listener(|this, _, _, cx| this.close(cx)));
                let body = div()
                    .child(strip(tag, tp("messages.restart.at", &[("time", &notice::stamp(at_ms))]), [close(tint, cx)]))
                    .child(words)
                    .child(div().flex().gap(pt(8.0)).px(pt(12.0)).pt(pt(6.0)).pb(pt(12.0)).child(now).child(later));
                (Look::new(tint).edge([tint, c("amber"), c("accent"), tint], 6.0), None, body)
            }
        }
    }
}

impl Render for Notices {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(kind) = self.shown.clone() else {
            self.over = false;
            return div().into_any_element();
        };
        let since = self.since.elapsed().as_secs_f32() * 1000.0;
        let (stand, takes) = match () {
            _ if self.leaving => (Stand::leaving(since), OUT_MS),
            _ if self.again => (Stand::HERE, 0.0),
            _ => (Stand::coming(since), IN_MS),
        };
        if since < takes {
            window.request_animation_frame();
        }
        let short = matches!(kind, Kind::Update(_));
        let light = stand.light * if self.over { 1.15 } else { 1.0 };
        let (look, opens, body) = self.face(kind, light, cx);
        let card = notice::card(Look { light, ..look }, body).id("note").occlude().map(|d| if short { d.max_w(pt(372.0)) } else { d.w(pt(372.0)) }).when_some(opens, |d, opens| {
            d.cursor(ui::shape::pointer())
                .aria_label(t("messages.update.title"))
                .tooltip(ui::tip(t("messages.update.title")))
                .on_hover(cx.listener(|this, over: &bool, _, cx| {
                    this.over = *over;
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close(cx);
                    cx.emit(opens);
                }))
        });
        self.coming.place(stand, card).into_any_element()
    }
}
