//! The command palette of VS Code (⇧⌘P, F1).
use super::quick::{ROW_H, quick, quick_row};
use super::*;
use crate::hand::{self, Looks};
use crate::pt;

/// One command of the palette: what it is called, and the keys that do it.
pub struct Command {
    pub id: &'static str,
    pub label: String,
    /// One box each: "⇧", "⌘", "P".
    pub keys: Vec<String>,
}

pub enum PaletteEvent {
    Run(&'static str),
    Shut,
}

/// A field and the commands that fit what is typed, by their names, the keys at the right of each.
pub struct Palette {
    /// The text it stands over: the list takes at most two fifths of its height.
    over: Entity<EditorState>,
    input: Entity<InputState>,
    all: Vec<Command>,
    /// The commands that fit with the letters found in them, and the one in front.
    shown: Vec<(usize, Vec<usize>)>,
    at: usize,
    scroll: ScrollHandle,
    _sub: Subscription,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Palette {
    pub fn new(mut all: Vec<Command>, over: Entity<EditorState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |i, cx| i.focus(window, cx));
        let sub = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| match event {
            InputEvent::Change => this.filter(cx),
            InputEvent::PressEnter { .. } => this.run(cx),
            InputEvent::Blur => cx.emit(PaletteEvent::Shut),
            _ => {}
        });
        all.sort_by_cached_key(|c| c.label.to_lowercase());
        let shown = (0..all.len()).map(|i| (i, vec![])).collect();
        Palette { over, input, all, shown, at: 0, scroll: ScrollHandle::new(), _sub: sub }
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        self.shown = self.all.iter().enumerate().filter_map(|(i, c)| Some((i, in_name(&query, &c.label)?))).collect();
        self.at = 0;
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        if let Some((i, _)) = self.shown.get(self.at) {
            cx.emit(PaletteEvent::Run(self.all[*i].id));
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if !self.shown.is_empty() {
            self.at = (self.at as isize + by).rem_euclid(self.shown.len() as isize) as usize;
            self.scroll.scroll_to_item(self.at);
            cx.notify();
        }
    }

    /// The keys the palette takes: up and down, Esc. True: taken.
    pub fn key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        if m.control || m.platform || m.alt {
            return false;
        }
        let page = (f32::from(self.scroll.bounds().size.height) / (ROW_H * crate::scope::zoom())) as isize;
        match k.key.as_str() {
            "down" => self.step(1, cx),
            "up" => self.step(-1, cx),
            "pagedown" => self.step(page.min(self.shown.len() as isize - 1 - self.at as isize), cx),
            "pageup" => self.step(-page.min(self.at as isize), cx),
            "escape" => cx.emit(PaletteEvent::Shut),
            _ => return false,
        }
        true
    }
}

/// The keys of a command, a box each; on Windows with a plus between them.
fn keys(command: &Command, on: bool) -> impl Iterator<Item = Div> {
    let boxes = command.keys.iter().enumerate().map(move |(i, k)| {
        let key = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .min_w(pt(24.0))
            .h(pt(18.0))
            .px(pt(5.0))
            .rounded(pt(3.0))
            .border_1()
            .map(|d| match on {
                _ if hand::own() => d.text_color(c("amber")).border_color(transparent_black()).as_key(),
                true => d.border_color(white().opacity(0.3)),
                false => d.border_color(rgba(0x33333399)).bg(rgba(0x8080802b)),
            })
            .text_size(pt(11.0))
            .child(k.clone())
            .when(!hand::own(), |d| d.child(div().absolute().left_0().right_0().bottom_0().h(px(1.0)).bg(hand::well(0.36))));
        let plus = (cfg!(windows) && i > 0).then(|| div().mr(pt(2.0)).child("+"));
        div().flex().flex_none().items_center().ml(pt(if cfg!(windows) { 2.0 } else { 4.0 })).children(plus).child(key)
    });
    boxes.collect::<Vec<_>>().into_iter()
}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.shown.iter().enumerate().map(|(row, (i, places))| {
            let (command, on) = (&self.all[*i], row == self.at);
            quick_row(on)
                .id(("palette-row", row))
                .cursor_pointer()
                .when(!on, |d| d.hover(|s| s.bg(hand::touch(0.1))))
                .child(div().flex_1().min_w_0().overflow_hidden().child(StyledText::new(command.label.clone()).with_highlights(lit(&command.label, places))))
                .children(keys(command, on))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.at = row;
                    this.run(cx);
                }))
        });
        let none = self.shown.is_empty().then(|| quick_row(true).child(orbiterm_base::t("editor.palette.none")));
        let room = f32::from(self.over.read(cx).input_bounds().size.height) / crate::scope::zoom() * 0.4;
        let list = div()
            .id("palette-rows")
            .flex()
            .flex_col()
            .max_h(pt((room / (2.0 * ROW_H)).floor().max(1.0) * 2.0 * ROW_H + 6.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
            .children(none);
        quick(">", &self.input, list)
    }
}
