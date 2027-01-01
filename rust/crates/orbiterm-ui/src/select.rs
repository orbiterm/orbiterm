//! Selecting text with the mouse and copying it: press and drag, a double click takes a word, a triple one a paragraph, Shift
//! and a click goes on from where it began. A window has it by one line at its root (`area`). Only what somebody would copy can
//! be selected, and its element says so (`text_selectable(true)`): a name, a message, an error, a link, never the labels, lists
//! and buttons around it. A selection stays in the element it began in.
//! GPUI notes where the texts are (vendor/gpui-pre/src/text_select.rs).

use crate::menu::Menu;
use crate::textmenu::{self, Edit};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Copy, SelectAll, SelectedText};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

mod follow;
mod look;

pub use look::colors;

/// So far the mouse goes on something that takes clicks before it selects.
const SLACK: f32 = 5.0;
/// How often a box is scrolled while the mouse is held beyond its edge, and the part of that way it goes each time: WebKit goes
/// all of it every 50 ms.
const STEP: Duration = Duration::from_millis(16);
const PACE: f32 = 0.32;

/// A place in a text: the byte of what is shown of it.
#[derive(Clone, Debug, PartialEq)]
struct Spot {
    key: TextKey,
    text: SharedString,
    at: usize,
}

/// A selected part of a text.
#[derive(Clone)]
struct Piece {
    key: TextKey,
    text: SharedString,
    shown: Range<usize>,
    /// The same, counted in all of the text, and how long what is shown of it is.
    whole: Range<usize>,
    len: usize,
    /// What a copy has between it and the text before.
    before: &'static str,
}

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Letter,
    Word,
    Paragraph,
}

/// The mouse is down.
struct Press {
    from: Point<Pixels>,
    now: Point<Pixels>,
    unit: Unit,
    clicked: bool,
    /// The box that scrolls when the mouse goes beyond it.
    scroller: Option<Bounds<Pixels>>,
    /// Something was selected by moving.
    moved: bool,
}

pub struct Selecting {
    focus: FocusHandle,
    press: Option<Press>,
    /// Where it began and where it has come to, each what one click takes there.
    ends: Option<((Spot, Spot), (Spot, Spot))>,
    pieces: Vec<Piece>,
    scrolling: Option<Task<()>>,
    _active: Subscription,
}

#[derive(Default)]
struct Windows(HashMap<WindowId, Entity<Selecting>>);
impl Global for Windows {}

fn of(window: &mut Window, cx: &mut App) -> Entity<Selecting> {
    let id = window.window_handle().window_id();
    if let Some(it) = cx.default_global::<Windows>().0.get(&id) {
        return it.clone();
    }
    let it = cx.new(|cx| Selecting {
        focus: cx.focus_handle(),
        press: None,
        ends: None,
        pieces: Vec::new(),
        scrolling: None,
        // Its colour tells whether the window has the keys.
        _active: cx.observe_window_activation(window, |this: &mut Selecting, window, cx| this.show(window, cx)),
    });
    let settle = it.downgrade();
    window.let_text_be_selected(Rc::new(move |window, cx| {
        let _ = settle.update(cx, |this, cx| this.follow(window, cx));
    }));
    let open: Vec<WindowId> = cx.windows().iter().map(|w| w.window_id()).collect();
    let all = &mut cx.global_mut::<Windows>().0;
    all.retain(|w, _| open.contains(w));
    all.insert(id, it.clone());
    it
}

/// What is selected in a field has the pages' colours, unless the field sets its own.
pub(crate) fn init(cx: &mut App) {
    cx.set_global(SelectedText(look::colors));
}

/// Lets text in a window be selected, where it says so: `root` is the window's own element, still empty. (What is painted
/// first hears a press first and a right click last, when a page's own menu is up.)
pub fn area<E: ParentElement + InteractiveElement>(root: E, window: &mut Window, cx: &mut App) -> E {
    let it = of(window, cx);
    let (copy, all, ears) = (it.clone(), it.clone(), it.clone());
    // Only with something selected: without anybody who hears them, Copy and Select All are grey in the menu. Select All takes
    // the rest of the element that something is selected in.
    let root = if it.read(cx).text().is_none() {
        root
    } else {
        let root = root.on_action(move |_: &SelectAll, window, cx| if typing(window) { cx.propagate() } else { all.update(cx, |s, cx| s.all(window, cx)) });
        root.on_action(move |_: &Copy, window, cx| {
            // A field or a terminal that has the keys and nothing to copy is not asking for the page's text.
            match copy.read(cx).text() {
                Some(text) if !typing(window) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
                _ => cx.propagate(),
            }
        })
    };
    root.child(div().absolute().size_0().track_focus(&it.read(cx).focus)).child(canvas(|_, _, _| (), move |_, _, window, _| ears.listen(window)).absolute().size_0())
}

/// For the prepaint of an element that draws its letters itself, of the text it shows this much, each in its room: they can
/// be selected as other text.
pub(crate) fn note(text: &SharedString, shown: SharedString, rooms: &[Pixels], bounds: Bounds<Pixels>, window: &mut Window) -> Option<NotedLine> {
    let (style, rem) = (window.text_style(), window.rem_size());
    let size = style.font_size.to_pixels(rem);
    let line = window.text_system().shape_line(shown.clone(), size, &[style.to_run(shown.len())], None);
    window.note_line(text, line, rooms, style.line_height_in_pixels(rem), bounds)
}

/// What is selected in a window, as a copy has it.
pub fn selected(window: &Window, cx: &App) -> Option<String> {
    cx.try_global::<Windows>()?.0.get(&window.window_handle().window_id())?.read(cx).text()
}

/// Whether something that is typed in has the keys.
fn typing(window: &Window) -> bool {
    window.context_stack().iter().any(|c| c.contains("Input") || c.contains("Terminal"))
}

trait Listen {
    fn listen(self, window: &mut Window);
}

impl Listen for Entity<Selecting> {
    /// Hears the mouse before the page does, which may keep a press to itself.
    fn listen(self, window: &mut Window) {
        let it = self.clone();
        window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| match (phase, ev.button) {
            (DispatchPhase::Capture, MouseButton::Left) => it.update(cx, |s, cx| s.pressed(ev, window, cx)),
            (DispatchPhase::Bubble, MouseButton::Right) => menu(&it, ev.position, window, cx),
            _ => {}
        });
        let it = self.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
            if phase.capture() && it.read(cx).press.is_some() {
                it.update(cx, |s, cx| s.dragged(ev, window, cx));
            }
        });
        window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
            if phase.capture() && ev.button == MouseButton::Left {
                self.update(cx, |s, _| s.let_go());
            }
        });
    }
}

/// A right click on what is selected, where the page has no menu of its own.
fn menu(it: &Entity<Selecting>, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    if !crate::system::may_show() || window.default_prevented() || !it.read(cx).covers(at, window) {
        return;
    }
    let act = |edit, window: &mut Window, cx: &mut App| match edit {
        Edit::SelectAll => window.dispatch_action(Box::new(SelectAll), cx),
        _ => window.dispatch_action(Box::new(Copy), cx),
    };
    Menu::system(textmenu::items(false, true, act), at, window, cx);
}

impl Selecting {
    fn pressed(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.let_go();
        let (text, at, inside, clicked) = match window.text_press() {
            TextPress::Leave => return,
            TextPress::Clear => return self.clear(window, cx),
            TextPress::Start { text, at, inside, clicked } => (text, at, inside, clicked),
        };
        let unit = match ev.click_count {
            2 if inside => Unit::Word,
            3.. if inside => Unit::Paragraph,
            _ => Unit::Letter,
        };
        let here = taken(&window.noted_texts().all()[text], at, unit);
        let on = ev.modifiers.shift && self.ends.is_some();
        match &mut self.ends {
            Some((_, to)) if on => *to = here,
            ends => *ends = Some((here.clone(), here)),
        }
        let scroller = window.text_scroller(ev.position);
        self.press = Some(Press { from: ev.position, now: ev.position, unit, clicked, scroller, moved: false });
        self.pick(window, cx);
        if on || unit != Unit::Letter {
            self.take_keys(ev.position, window, cx);
        }
    }

    fn dragged(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The mouse was let go where nobody told of it, or it moves something.
        if !ev.dragging() || cx.has_active_drag() || window.captured_hitbox().is_some() {
            return self.let_go();
        }
        let Some(press) = &mut self.press else { return };
        press.now = ev.position;
        let way = press.now - press.from;
        if !press.moved && press.clicked && f32::from(way.x).hypot(f32::from(way.y)) < SLACK {
            return;
        }
        let (first, from) = (!press.moved, press.from);
        self.reach(window);
        self.pick(window, cx);
        if self.pieces.is_empty() {
            return;
        }
        if let Some(press) = &mut self.press {
            press.moved = true;
        }
        window.text_is_dragged();
        if first {
            self.take_keys(from, window, cx);
        }
        self.scroll(window, cx);
    }

    fn let_go(&mut self) {
        self.press = None;
        self.scrolling = None;
        if self.pieces.is_empty() {
            self.ends = None;
        }
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ends = None;
        self.pick(window, cx);
    }

    fn all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let noted = window.noted_texts();
        let Some(texts) = self.began_in(noted).and_then(|these| noted.all().get(these)) else { return };
        let (Some(first), Some(last)) = (texts.first(), texts.last()) else { return };
        let ends = (spot(first, 0), spot(last, last.shown_len()));
        self.ends = Some(((ends.0.clone(), ends.0), (ends.1.clone(), ends.1)));
        self.pick(window, cx);
    }

    /// The end the mouse holds, where the mouse is now.
    fn reach(&mut self, window: &Window) {
        let Some(press) = &self.press else { return };
        let screen = window.viewport_size();
        let at = point(press.now.x.clamp(px(0.0), screen.width - px(1.0)), press.now.y.clamp(px(0.0), screen.height - px(1.0)));
        let (noted, unit) = (window.noted_texts(), press.unit);
        // Where it began may be scrolled out of its list: then what is under the mouse.
        let near = match self.began_in(noted) {
            Some(these) => noted.nearest_in(these, at),
            None => noted.nearest(at),
        };
        if let (Some((text, byte)), Some((_, to))) = (near, &mut self.ends) {
            *to = taken(&noted.all()[text], byte, unit);
        }
    }

    /// The texts of the element the selection began in.
    fn began_in(&self, noted: &NotedTexts) -> Option<Range<usize>> {
        let key = self.ends.as_ref()?.0.0.key;
        noted.all().iter().position(|text| text.key == key).map(|ix| noted.together(ix))
    }

    /// The page a selection was made in gets the keys, so that they copy it: not what is typed in, nor nobody.
    fn take_keys(&self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.focus.clone();
        // After the press itself, which may have moved them.
        window.defer(cx, move |window, cx| {
            if (window.focused(cx).is_none() || typing(window)) && !window.focus_text_at(at, cx) {
                window.focus(&focus, cx);
            }
        });
    }

    fn covers(&self, at: Point<Pixels>, window: &Window) -> bool {
        let noted = window.noted_texts();
        let Some((text, byte)) = noted.nearest(at) else { return false };
        let key = noted.all()[text].key;
        self.pieces.iter().any(|p| p.key == key && p.shown.start <= byte && byte <= p.shown.end)
    }

    fn text(&self) -> Option<String> {
        let mut out = String::new();
        for (i, piece) in self.pieces.iter().enumerate() {
            if i > 0 {
                out.push_str(piece.before);
            }
            out.push_str(piece.text.get(piece.whole.clone()).unwrap_or_default());
        }
        (!out.is_empty()).then_some(out)
    }

    /// Scrolls on while the mouse is held beyond the edge of the box it began in.
    fn scroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.beyond().is_none() {
            self.scrolling = None;
        } else if self.scrolling.is_none() {
            self.scrolling = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(STEP).await;
                    let Ok(Some((at, way))) = this.read_with(cx, |s, _| s.beyond()) else { return };
                    let turn = ScrollEvent { position: at, delta: ScrollDelta::Pixels(point(-way.x * PACE, -way.y * PACE)), ..Default::default() };
                    if cx.update(|window, cx| window.dispatch_event(PlatformInput::Scroll(turn), cx)).is_err() {
                        return;
                    }
                }
            }));
        }
    }

    /// The nearest place inside the box, and how far beyond its edge the mouse is.
    fn beyond(&self) -> Option<(Point<Pixels>, Point<Pixels>)> {
        let press = self.press.as_ref()?;
        let b = press.scroller?;
        let inside = point(press.now.x.clamp(b.left(), b.right() - px(1.0)), press.now.y.clamp(b.top(), b.bottom() - px(1.0)));
        let way = press.now - inside;
        (way != Point::default()).then_some((inside, way))
    }
}

fn spot(text: &NotedText, at: usize) -> Spot {
    Spot { key: text.key, text: text.text.clone(), at }
}

/// What a click takes: a place, a double one the word, a triple one the paragraph.
fn taken(text: &NotedText, at: usize, unit: Unit) -> (Spot, Spot) {
    let shown = if unit == Unit::Letter { String::new() } else { text.shown() };
    let range = match unit {
        Unit::Letter => at..at,
        Unit::Word => {
            let mut words = shown.split_word_bound_indices().skip_while(|(i, w)| i + w.len() <= at);
            let word = words.next().map_or(at..at, |(i, w)| i..i + w.len());
            // Chromium takes the space behind it along on Windows.
            let space = words.next().filter(|(_, w)| cfg!(windows) && w.trim_matches(' ').is_empty() && !shown[word.clone()].trim().is_empty());
            word.start..space.map_or(word.end, |(i, w)| i + w.len())
        }
        Unit::Paragraph => shown[..at].rfind('\n').map_or(0, |i| i + 1)..shown[at..].find('\n').map_or(shown.len(), |i| at + i),
    };
    (spot(text, range.start), spot(text, range.end))
}
