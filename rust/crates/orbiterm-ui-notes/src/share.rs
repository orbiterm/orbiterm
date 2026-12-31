//! The share sheet over a note: pick friends, see who is in it and who is here now, invite, remove, stop sharing or leave.

use crate::panel::{NotePanel, face_color};
use crate::signin::{SignIn, SignedIn};
use crate::state;
use crate::transfer;
use crate::strip::{Tone, face};
use crate::{c, ca, em, glyph, pt};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEditorStyle, InputEvent, InputState};
use orbiterm_base::json::{is_true, text};
use orbiterm_base::{t, tp};
use orbiterm_cloud::{account, social};
use orbiterm_notes::sync::Sharing;
use orbiterm_ui::controls::page_check;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::online::ask;
use orbiterm_ui::{layer, shape};
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::Arc;

/// A shared note has room for this many.
const ROOM: usize = 8;

#[derive(Clone)]
struct Friend {
    id: String,
    name: String,
    tag: i64,
    avatar: Option<String>,
    /// What the search looks in: the name with its number and the name I gave them.
    known: String,
    /// False: they need an account before they can open a shared note.
    signed_in: bool,
}

#[derive(Clone, PartialEq)]
enum Asks {
    Remove(String),
    Stop,
    Leave,
}

pub struct ShareSheet {
    panel: WeakEntity<NotePanel>,
    note: String,
    focus: FocusHandle,
    find: Entity<InputState>,
    friends: Vec<Friend>,
    chosen: BTreeSet<String>,
    risky: bool,
    adding: bool,
    busy: bool,
    keep: bool,
    asks: Option<Asks>,
    /// The key of what went wrong: the words are made when it is drawn, in the language of then.
    error: Option<String>,
    sign_in: Option<(Entity<SignIn>, Subscription)>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for ShareSheet {}

impl Focusable for ShareSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The key of what an error from the sharing says.
pub(crate) fn error_key(code: &str) -> String {
    if code == "offline" {
        return "notes.si.err.offline".into();
    }
    let keys = [format!("notes.sheet.err.{code}"), format!("errors.{code}")];
    keys.into_iter().find(|k| crate::known(k).is_some()).unwrap_or_else(|| "common.error.generic".into())
}

/// A quiet button: only words.
pub(crate) fn link(id: impl Into<ElementId>, label: String) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .min_h(pt(28.0))
        .px(pt(8.0))
        .rounded(pt(5.0))
        .text_color(c("txt2"))
        .cursor(shape::pointer())
        .hover(|s| if hand::own() { s.text_color(hand::on()) } else { s.bg(ca("accent", 0.18)).text_color(c("hi")) })
        .role(Role::Button)
        .aria_label(label.clone())
        .child(label)
}

/// What a button is for. Only the two themes draw the first three each its own way.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Main,
    Danger,
    Off,
}

/// `.sh-acts button`: its rule is more specific than `.sh-go`, `.sh-danger` and `.sh-quiet`, so main draws every button this way.
fn button(id: &'static str, label: String, kind: Kind) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(pt(28.0))
        .px(pt(12.0))
        .rounded(pt(6.0))
        .border_1()
        .border_color(crate::line())
        .text_color(c("txt"))
        .map(|d| match kind {
            _ if hand::own() => own_button(d, kind),
            Kind::Off => d.opacity(0.45),
            _ => d.cursor(shape::pointer()).hover(|s| s.border_color(c("accent")).text_color(c("hi"))),
        })
        .role(Role::Button)
        .aria_label(label.clone())
        .child(label)
}

fn own_button(d: Stateful<Div>, kind: Kind) -> Stateful<Div> {
    let d = d.font_weight(FontWeight::BOLD).border_color(transparent_black()).text_color(c("txt2"));
    match kind {
        Kind::Off => hand::resting(d),
        Kind::Main => d.as_main_key().cursor(shape::pointer()).hover(|s| s.as_main_key_over()),
        Kind::Plain => d.as_key().cursor(shape::pointer()).hover(|s| s.as_key_over()),
        Kind::Danger => d.text_color(hand::letters(c("red"))).as_key().cursor(shape::pointer()).hover(|s| s.bg(hand::touch(0.0))),
    }
}

/// The page's own button (one without a look of its own): square, in the system's raised frame.
pub(crate) fn page_button(id: &'static str, label: String, off: bool) -> Stateful<Div> {
    if hand::own() {
        let d = div().id(id).flex().flex_none().items_center().min_h(pt(28.0)).px(pt(12.0)).border_1().text_size(pt(12.0)).role(Role::Button).aria_label(label);
        return own_button(d, if off { Kind::Off } else { Kind::Main });
    }
    let shade = || div().absolute().bg(hand::well(0.36));
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .px(pt(8.0))
        .py(pt(4.0))
        .bg(hand::wash(0.22))
        .text_color(c("hi"))
        .text_size(pt(PAGE_BUTTON))
        .line_height(pt((PAGE_BUTTON * 1.3).floor()))
        .child(div().absolute().inset_0().border(pt(2.0)).border_color(c("accent")))
        .child(shade().right_0().top_0().bottom_0().w(pt(2.0)))
        .child(shade().left_0().right(pt(2.0)).bottom_0().h(pt(2.0)))
        .when(off, |d| d.opacity(0.45))
        .role(Role::Button)
        .aria_label(label)
}

/// The text size of a button that has none from the page: WebKit's small controls, Chromium's own.
pub(crate) const PAGE_BUTTON: f32 = if cfg!(windows) { 13.333 } else { 11.0 };

impl NotePanel {
    pub(crate) fn toggle_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.take().is_some() {
            self.focus_text(window, cx);
            return cx.notify();
        }
        let Some(note) = self.id.clone() else { return };
        let panel = cx.entity().downgrade();
        let sheet = cx.new(|cx| ShareSheet::new(note, panel, window, cx));
        let closed = cx.subscribe_in(&sheet, window, |this, _, _: &DismissEvent, window, cx| {
            this.sheet = None;
            this.focus_text(window, cx);
            cx.notify();
        });
        self.sheet = Some((sheet, closed));
        cx.notify();
    }
}

impl ShareSheet {
    fn new(note: String, panel: WeakEntity<NotePanel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("notes.sheet.find")));
        find.update(cx, |f, _| f.set_editor_style(hand::typed(InputEditorStyle { foreground: c("txt"), muted_foreground: orbiterm_ui::plain_hint(), ..InputEditorStyle::default() })));
        let mut subs = vec![cx.subscribe(&find, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        })];
        // The note's people, its line and who is here.
        subs.extend(panel.upgrade().map(|p| cx.observe(&p, |_, _, cx| cx.notify())));
        let lib = state::library(cx);
        let shared = lib.as_ref().is_some_and(|l| l.shared_of(&note).is_some());
        let risky = !shared && lib.is_some_and(|l| l.blocks(&note).is_some_and(|b| b.iter().any(|b| !orbiterm_notes::secrets::secrets_in(b.get("text").and_then(Value::as_str).unwrap_or("")).is_empty())));
        let mut me = ShareSheet {
            panel,
            note,
            focus: cx.focus_handle(),
            find,
            friends: Vec::new(),
            chosen: BTreeSet::new(),
            risky,
            adding: false,
            busy: false,
            keep: true,
            asks: None,
            error: None,
            sign_in: None,
            _subs: subs,
        };
        me.load_friends(cx);
        if !shared {
            let asked = ask(cx, account::get);
            cx.spawn_in(window, async move |this, cx| {
                if asked.await.is_ok_and(|a| !a.signed_in) {
                    let _ = this.update_in(cx, |s, window, cx| s.ask_sign_in(window, cx));
                }
            })
            .detach();
            me.find.update(cx, |f, cx| f.focus(window, cx));
        } else {
            window.focus(&me.focus, cx);
        }
        me
    }

    fn load_friends(&mut self, cx: &mut Context<Self>) {
        let got = ask(cx, social::snapshot);
        cx.spawn(async move |this, cx| {
            let Ok(v) = got.await else { return };
            let _ = this.update(cx, |s, cx| {
                s.friends = v.get("friends").and_then(Value::as_array).into_iter().flatten().map(friend).collect();
                cx.notify();
            });
        })
        .detach();
    }

    /// Without an account the sheet asks for one, before friends are picked.
    fn ask_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let card = cx.new(|_| SignIn::new("notes.si.text.share"));
        let done = cx.subscribe_in(&card, window, |this, _, _: &SignedIn, _, cx| {
            (this.sign_in, this.error) = (None, None);
            this.load_friends(cx);
            if let Some(n) = state::global(cx) {
                n.update(cx, |n, cx| n.signed_in(cx));
            }
            cx.notify();
        });
        self.sign_in = Some((card, done));
        cx.notify();
    }

    fn fail(&mut self, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = false;
        self.asks = None;
        self.error = Some(error_key(code));
        // Those invited before the one that failed are in the note.
        if let Some(sh) = state::library(cx).and_then(|l| l.shared_of(&self.note)) {
            let there = sh.get("members").and_then(Value::as_array).cloned().unwrap_or_default();
            self.chosen.retain(|id| !there.iter().any(|m| text(m, "id") == id));
        }
        if code == "sign_in" {
            self.ask_sign_in(window, cx);
        }
        cx.notify();
    }

    /// A call to the server, off this thread; `done` runs here when it worked.
    fn call(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        call: impl FnOnce(&Sharing) -> Result<(), String> + Send + 'static,
        done: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(sharing): Option<Arc<Sharing>> = state::sharing(cx) else { return self.fail("offline", window, cx) };
        (self.busy, self.error) = (true, None);
        cx.notify();
        let ran = cx.background_spawn(async move { call(&sharing) });
        cx.spawn_in(window, async move |this, cx| {
            let ran = ran.await;
            let _ = this.update_in(cx, |s, window, cx| match ran {
                Ok(()) => {
                    s.busy = false;
                    done(s, window, cx);
                    cx.notify();
                }
                Err(code) => s.fail(&code, window, cx),
            });
        })
        .detach();
    }

    fn share(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.chosen.is_empty() {
            return;
        }
        let (note, them): (String, Vec<String>) = (self.note.clone(), self.chosen.iter().cloned().collect());
        self.call(window, cx, move |s| s.share(&note, &them).map_err(|e| e.to_string()), |s, _, cx| {
            s.chosen.clear();
            transfer::send_own(&s.note, cx);
        });
    }

    fn invite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.chosen.is_empty() {
            return;
        }
        let (note, them): (String, Vec<String>) = (self.note.clone(), self.chosen.iter().cloned().collect());
        // The friends fold up, whatever comes of it.
        self.adding = false;
        self.call(window, cx, move |s| s.invite(&note, &them).map_err(|e| e.to_string()), |s, _, _| s.chosen.clear());
    }

    fn remove(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let note = self.note.clone();
        self.call(window, cx, move |s| s.remove_member(&note, &id).map_err(|e| e.to_string()), |s, _, _| s.asks = None);
    }

    /// Stops the sharing, or leaves the note. Its files come to this computer first: the server's copies go with it.
    fn end(&mut self, mine: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (note, keep) = (self.note.clone(), mine || self.keep);
        (self.busy, self.error) = (true, None);
        cx.notify();
        let here = if keep { transfer::copy_here(&note, cx) } else { Task::ready(Ok(())) };
        cx.spawn_in(window, async move |this, cx| {
            let here = here.await;
            let _ = this.update_in(cx, |s, window, cx| {
                if let Err(code) = here {
                    (s.busy, s.asks) = (false, None);
                    s.error = Some(if code == "download_limit" { "notes.file.say.download_limit" } else { "notes.file.copyFail" }.into());
                    return cx.notify();
                }
                let end = move |s: &Sharing| if mine { s.stop_sharing(&note) } else { s.leave(&note, keep) }.map_err(|e| e.to_string());
                s.call(window, cx, end, move |_, _, cx| {
                    if keep {
                        layer::toast(t(if mine { "notes.share.stopped" } else { "notes.share.left" }), cx);
                    }
                    cx.emit(DismissEvent);
                });
            });
        })
        .detach();
    }

    // ---------- drawing ----------

    fn picker(&self, taken: &[String], window: &Window, cx: &mut Context<Self>) -> Div {
        let rim = if self.find.read(cx).focus_handle(cx).is_focused(window) { hand::either(c("accent"), hand::on()) } else { crate::line() };
        let q = self.find.read(cx).value().trim().to_lowercase();
        let pool: Vec<Friend> = self
            .friends
            .iter()
            .filter(|f| !taken.contains(&f.id) && f.known.contains(&q))
            .cloned()
            .collect();
        let none = pool.is_empty().then(|| div().mx(pt(4.0)).my(pt(6.0)).text_color(c(hand::either("dim", "txt3"))).child(t(if self.friends.is_empty() { "notes.sheet.noFriends" } else { "notes.sheet.noMatch" })));
        let rows: Vec<AnyElement> = pool
            .into_iter()
            .enumerate()
            .map(|(i, f)| {
                let on = self.chosen.contains(&f.id);
                let color = face_color(&f.id, "", None);
                let id = f.id.clone();
                row(("friend", i))
                    .cursor(shape::pointer())
                    .when(on && hand::own(), |d| d.bg(hand::pick(0.0)))
                    .hover(|s| s.bg(hand::touch(0.1)))
                    .role(Role::CheckBox)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .aria_label(f.name.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.chosen.remove(&id) {
                            this.chosen.insert(id.clone());
                        }
                        cx.notify();
                    }))
                    .child(page_check(on, pt))
                    .child(face(&f.name, color, f.avatar.as_deref(), 22.0, 11.0, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().flex().items_center().gap(pt(4.0)).child(orbiterm_ui::one_line(f.name.clone())).child(small(format!("#{:04}", f.tag))))
                            .when(!f.signed_in, |d| d.child(small(t("notes.sheet.needsSignIn")).mt(px(1.0)).ml(pt(4.0)))),
                    )
                    .into_any_element()
            })
            .collect();
        let clear = orbiterm_ui::controls::search_clear(&self.find, cx).map(|x| x.ml(pt(4.0)).size(pt(12.0)));
        div()
            .child(div().mb(pt(4.0)).flex().items_center().h(pt(28.0)).px(pt(8.0)).rounded(pt(6.0)).border_1().border_color(rim).bg(ca("bg", 0.5)).as_field().text_color(c("txt")).children(hand::prompt(true)).child(div().flex_1().min_w_0().child(Input::new(&self.find))).children(clear))
            .child(div().id("friends").max_h(pt(150.0)).overflow_y_scroll().scroll_bar(orbiterm_ui::scroll::slim()).mb(pt(8.0)).children(none).children(rows))
    }

    fn new_share(&self, d: Stateful<Div>, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let d = d.child(heading(t("notes.sheet.title")));
        if let Some((card, _)) = &self.sign_in {
            return d.child(card.clone());
        }
        let n = self.chosen.len();
        let label = match (self.busy, n) {
            (true, _) => t("notes.sheet.sharing"),
            (_, 0) => t("notes.share.btn"),
            _ => tp(if self.risky { "notes.sheet.shareAnyway" } else { "notes.sheet.shareWith" }, &[("count", &n.to_string())]),
        };
        let can = n > 0 && !self.busy;
        d.child(div().mb(pt(10.0)).text_color(c("txt2")).child(t("notes.sheet.explain")))
            .when(self.risky, |d| d.child(careful().mb(pt(10.0)).text_size(pt(11.5)).line_height(crate::line_px(11.5, 1.45)).child(t("notes.sheet.risky"))))
            .child(self.picker(&[], window, cx))
            .children(self.error_line())
            .child(acts().child(button("share-go", label, if can { Kind::Main } else { Kind::Off }).when(can, |d| d.on_click(cx.listener(|this, _, window, cx| this.share(window, cx))))))
    }

    fn error_line(&self) -> Option<AnyElement> {
        self.error.as_deref().map(|e| div().id("share-error").role(Role::Alert).my(pt(6.0)).text_color(c("red")).text_size(pt(11.5)).line_height(crate::line_px(11.5, 1.45)).child(t(e)).into_any_element())
    }

    fn shared(&self, d: Stateful<Div>, sh: &Value, panel: &Entity<NotePanel>, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let me = state::me(cx).or_else(|| Some(text(sh, "me").to_owned()));
        let mine = is_true(sh, "mine");
        let members: Vec<Value> = sh.get("members").and_then(Value::as_array).cloned().unwrap_or_default();
        let chip = panel.read(cx).chip(cx);
        let note = panel.read(cx).brief.clone();

        let here = self.here(&members, panel, cx);
        let people: Vec<AnyElement> = members.iter().enumerate().map(|(i, m)| self.member(i, m, mine, me.as_deref(), face_color(text(m, "id"), "", note.as_ref()), cx)).collect();
        let taken: Vec<String> = members.iter().map(|m| text(m, "id").to_owned()).collect();
        let n = self.chosen.len();

        d.child(heading(t("notes.sheet.sharedTitle")))
            .children(chip.map(|k| div().mb(pt(10.0)).text_color(c("txt2")).child(if k.tone == Tone::Big { t("notes.sheet.bigLine") } else { k.tip })))
            .when(!here.is_empty(), |d| {
                d.child(
                    div()
                        .mb(pt(8.0))
                        .pb(pt(6.0))
                        .map(|d| match hand::under_row() {
                            Some(dashes) => d.relative().child(dashes),
                            None => d.border_b_1().border_color(crate::hair()),
                        })
                        .child(div().mb(pt(2.0)).text_size(pt(10.0)).line_height(pt(16.0)).font_weight(FontWeight(650.0)).text_color(hand::either(c("txt3"), hand::heading(c("hi")))).child(shape::spaced(&shape::upper(&t("notes.sheet.hereNow")), 0.06)))
                        .children(here),
                )
            })
            .child(div().mb(pt(8.0)).children(people))
            .when(mine && members.len() < ROOM, |d| {
                d.child(
                    div()
                        .id("share-add")
                        .flex()
                        .items_center()
                        .h(crate::line_px(12.0, 1.45))
                        .when(!self.adding, |d| d.mb(pt(10.0)))
                        .text_color(c("accent"))
                        .cursor(shape::pointer())
                        .role(Role::Button)
                        .aria_expanded(self.adding)
                        .aria_label(t("notes.sheet.add"))
                        .hover(|s| s.text_color(hand::either(c("accent"), hand::on())))
                        .when(hand::own(), |d| d.min_h(pt(24.0)).child(div().flex_none().mr(em(0.6)).font_weight(FontWeight::BOLD).child(if self.adding { "-" } else { "+" })))
                        .when(!hand::own(), |d| d.child(div().flex().flex_none().items_center().w(pt(12.6)).child(crate::panel::svg_icon(if self.adding { glyph::TRI_DOWN } else { glyph::TRI_RIGHT }, 8.0, c("accent")).ml(pt(0.8)))))
                        .child(t("notes.sheet.add"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.adding = !this.adding;
                            cx.notify();
                        })),
                )
                .when(self.adding, |d| {
                    d.child(self.picker(&taken, window, cx)).when(n > 0, |d| {
                        // `.sh-go` outside `.sh-acts`: only its own rule applies to the page's default button.
                        let label = tp("notes.sheet.invite", &[("count", &n.to_string())]);
                        d.child(div().flex().mb(pt(10.0)).child(page_button("share-invite", label.clone(), self.busy).child(label).when(!self.busy, |d| d.on_click(cx.listener(|this, _, window, cx| this.invite(window, cx))))))
                    })
                })
            })
            .children(self.error_line())
            .child(self.ending(mine, cx))
    }

    /// The others in the note now.
    fn here(&self, members: &[Value], panel: &Entity<NotePanel>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // Who is here is known only while the line is up.
        let here = if panel.read(cx).down().is_none() { panel.read(cx).here().to_vec() } else { Vec::new() };
        here.into_iter()
            .enumerate()
            .map(|(i, p)| {
                let words = panel.read(cx).editor().and_then(|e| e.read(cx).words_at(&p.id));
                let place = words.as_ref().filter(|w| !w.is_empty()).map_or_else(|| t("notes.sheet.inNote"), |w| tp("notes.sheet.onText", &[("text", w)]));
                let avatar = members.iter().find(|m| text(m, "id") == p.id).and_then(|m| m.get("avatar")?.as_str().map(str::to_owned));
                let id = p.id.clone();
                row(("here", i))
                    .child(face(&p.name, p.color, avatar.as_deref(), 22.0, 11.0, cx))
                    .child(div().flex_1().min_w_0().flex().gap(pt(4.0)).child(div().flex_none().child(p.name.clone())).child(div().min_w_0().child(orbiterm_ui::one_line(place).text_size(pt(11.0)).text_color(c("txt2")))))
                    .when(words.is_some(), |d| {
                        d.cursor(shape::pointer()).hover(|s| s.bg(hand::touch(0.12))).role(Role::Button).aria_label(p.name.clone()).on_click(cx.listener(move |this, _, window, cx| {
                            let id = id.clone();
                            let _ = this.panel.update(cx, |p, cx| p.go_to(&id, window, cx));
                            cx.emit(DismissEvent);
                        }))
                    })
                    .into_any_element()
            })
            .collect()
    }

    /// The end of the sheet: stopping or leaving, and the question before it.
    fn ending(&self, mine: bool, cx: &mut Context<Self>) -> Div {
        match &self.asks {
            Some(Asks::Stop) => question(t("notes.sheet.stopQ"), t("notes.sheet.stopText"))
                .child(self.yes_no("share-stop-yes", t("notes.sheet.stop"), cx, |this, window, cx| this.end(true, window, cx))),
            Some(Asks::Leave) => question(t("notes.sheet.leaveQ"), String::new())
                .child(
                    div()
                        .id("share-keep")
                        .flex()
                        .items_start()
                        .gap(pt(9.0))
                        .mt(pt(4.0))
                        .mb(pt(10.0))
                        .cursor(shape::pointer())
                        .role(Role::CheckBox)
                        .aria_toggled(if self.keep { Toggled::True } else { Toggled::False })
                        .aria_label(t("notes.sheet.keepCopy"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.keep = !this.keep;
                            cx.notify();
                        }))
                        .child(div().pt(pt(2.0)).child(page_check(self.keep, pt)))
                        .child(div().flex_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).text_color(c("hi")).child(t("notes.sheet.keepCopy"))).child(small(t("notes.sheet.keepCopyText")))),
                )
                .child(self.yes_no("share-leave-yes", t("notes.sheet.leave"), cx, |this, window, cx| this.end(false, window, cx))),
            _ => acts().child(button("share-end", t(if mine { "notes.sheet.stop" } else { "notes.sheet.leave" }), Kind::Plain).on_click(cx.listener(move |this, _, _, cx| {
                (this.asks, this.error) = (Some(if mine { Asks::Stop } else { Asks::Leave }), None);
                cx.notify();
            }))),
        }
    }

    fn member(&self, i: usize, m: &Value, mine: bool, me: Option<&str>, color: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let (id, name) = (text(m, "id").to_owned(), text(m, "name").to_owned());
        let (owner, invited) = (is_true(m, "owner"), is_true(m, "invited"));
        if self.asks == Some(Asks::Remove(id.clone())) {
            return question(tp("notes.sheet.removeQ", &[("name", &name)]), t(if invited { "notes.sheet.removeInvite" } else { "notes.sheet.removeCopy" }))
                .child(self.yes_no("share-remove-yes", t("common.remove"), cx, move |this, window, cx| this.remove(id.clone(), window, cx)))
                .into_any_element();
        }
        let mut tag = format!("#{:04}", m.get("tag").and_then(Value::as_i64).unwrap_or(0));
        if me == Some(&id) {
            tag = format!("{tag} · {}", t("notes.sheet.you"));
        }
        let role = if owner { t("notes.sheet.owner") } else if invited { t("notes.sheet.invited") } else { String::new() };
        let avatar = m.get("avatar").and_then(Value::as_str);
        row(("member", i))
            .child(face(&name, color, avatar, 22.0, 11.0, cx))
            .child(div().flex_1().min_w_0().flex().items_center().gap(pt(4.0)).child(orbiterm_ui::one_line(name.clone())).child(small(tag).flex_none()))
            .child(small(role))
            .when(mine && !owner, |d| {
                d.child(link(("remove", i), t("common.remove")).aria_label(tp("notes.sheet.removeAria", &[("name", &name)])).on_click(cx.listener(move |this, _, _, cx| {
                    this.asks = Some(Asks::Remove(id.clone()));
                    cx.notify();
                })))
            })
            .into_any_element()
    }

    fn yes_no(&self, id: &'static str, yes: String, cx: &mut Context<Self>, run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> Div {
        acts()
            .child(button(id, yes, if self.busy { Kind::Off } else { Kind::Danger }).on_click(cx.listener(move |this, _, window, cx| {
                if !this.busy {
                    run(this, window, cx);
                }
            })))
            .child(button("share-cancel", t("common.cancel"), Kind::Plain).on_click(cx.listener(|this, _, _, cx| {
                (this.asks, this.error) = (None, None);
                cx.notify();
            })))
    }
}

fn friend(v: &Value) -> Friend {
    let nick = text(v, "nick");
    let tag = v.get("tag").and_then(Value::as_i64).unwrap_or(0);
    Friend {
        known: format!("{}#{tag} {nick}", text(v, "name")).to_lowercase(),
        id: text(v, "id").to_owned(),
        name: if nick.is_empty() { text(v, "name") } else { nick }.to_owned(),
        tag,
        avatar: v.get("avatar").and_then(Value::as_str).map(str::to_owned),
        signed_in: v.get("signedIn") != Some(&Value::Bool(false)),
    }
}

fn heading(s: String) -> Div {
    div().mb(pt(6.0)).text_size(pt(13.0)).line_height(pt(18.0)).font_weight(hand::either(FontWeight::SEMIBOLD, FontWeight::BOLD)).text_color(hand::heading(c("hi"))).child(s)
}

/// The box of a warning: behind a line at its left in the two themes.
fn careful() -> Div {
    if !hand::own() {
        return div().px(pt(9.0)).py(pt(7.0)).rounded(pt(6.0)).bg(ca("accent", 0.14)).text_color(c("hi"));
    }
    div().relative().pl(pt(12.0)).text_color(c("warn")).children(hand::beside(c("warn")))
}

fn small(s: String) -> Div {
    div().text_size(pt(11.0)).line_height(crate::line_px(11.0, 1.45)).text_color(c(hand::either("txt2", "txt3"))).child(s)
}

fn row(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id).flex().items_center().gap(pt(8.0)).min_h(pt(30.0)).px(pt(4.0)).py(pt(2.0)).rounded(pt(6.0))
}

fn acts() -> Div {
    div().flex().flex_wrap().gap(pt(8.0)).justify_end().mt(pt(6.0))
}

fn question(title: String, body: String) -> Div {
    let bold = 0..title.len();
    let words = if body.is_empty() { title } else { format!("{title} {body}") };
    crate::pop::parted(div().mt(pt(6.0)).pt(pt(8.0)))
        .child(div().mb(pt(8.0)).child(StyledText::new(words).with_highlights([(bold, FontWeight::BOLD.into())])))
}

impl Render for ShareSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let room = window.viewport_size();
        let sheet = div()
            .id("share-sheet")
            .track_focus(&self.focus)
            .occlude()
            .w(pt(330.0))
            .max_w(room.width - px(16.0))
            // (The two themes' frame is whole in a low window.)
            .max_h((room.height - px(hand::either(44.0, 72.0))).max(px(120.0)))
            .overflow_y_scroll()
            .scroll_bar(orbiterm_ui::scroll::slim())
            .px(pt(14.0))
            .py(pt(12.0))
            .rounded(pt(10.0))
            .bg(c("surface"))
            .shadow(vec![
                BoxShadow { color: ca("accent", 0.4), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(1.0), inset: false },
                BoxShadow { color: black().opacity(0.55), offset: point(px(0.0), px(18.0)), blur_radius: px(48.0), spread_radius: px(0.0), inset: false },
            ])
            .when(hand::own(), |d| d.shadow(Vec::new()).border_1().as_float())
            .font_family(orbiterm_ui::shape::sans())
            .text_size(pt(12.0))
            .line_height(crate::line_px(12.0, 1.45))
            .text_color(c("txt"))
            .role(Role::Dialog)
            .aria_label(t("notes.sheet.title"))
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(DismissEvent);
                }
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)));
        let Some(panel) = self.panel.upgrade() else { return sheet };
        let shared = panel.read(cx).shared().cloned();
        match shared {
            Some(sh) => self.shared(sheet, &sh, &panel, window, cx),
            None => self.new_share(sheet, window, cx),
        }
    }
}
