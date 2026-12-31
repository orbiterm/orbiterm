//! The find bar: at the terminal's top right, on the Mac SwiftTerm's and on Windows the terminal page's.
pub(super) mod own;

use super::*;
use orbiterm_base::t;

#[derive(Default)]
pub(super) struct Finder {
    open: bool,
    input: Option<Entity<InputState>>,
    look: vt::Look,
    /// What it finds, once something was looked for.
    needle: Option<vt::Needle>,
    /// Windows says which one is in front, and of how many.
    count: (Option<usize>, usize),
    /// Counts them again a moment after the program printed something.
    again: Option<Task<()>>,
}

/// The lines of the bar's signs, in a square of 16.
const UP: &[&[(f32, f32)]] = &[&[(3.5, 10.0), (8.0, 5.5), (12.5, 10.0)]];
const DOWN: &[&[(f32, f32)]] = &[&[(3.5, 6.0), (8.0, 10.5), (12.5, 6.0)]];
const TICK: &[&[(f32, f32)]] = &[&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]];
const GLASS: &[&[(f32, f32)]] = &[
    &[(12.3, 6.2), (11.5, 9.2), (9.2, 11.5), (6.2, 12.3), (3.2, 11.5), (0.9, 9.2), (0.1, 6.2), (0.9, 3.2), (3.2, 0.9), (6.2, 0.1), (9.2, 0.9), (11.5, 3.2), (12.3, 6.2)],
    &[(10.6, 10.6), (15.4, 15.4)],
];
const CROSS: &[&[(f32, f32)]] = &[&[(4.0, 4.0), (12.0, 12.0)], &[(12.0, 4.0), (4.0, 12.0)]];

/// One of them, in the colour of the text round it.
fn sign(lines: &'static [&'static [(f32, f32)]], side: f32, thick: f32) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let color = window.text_style().color;
        for line in lines {
            let mut path = PathBuilder::stroke(px(thick));
            for (i, (x, y)) in line.iter().enumerate() {
                let at = bounds.origin + point(px(x * side / 16.0), px(y * side / 16.0));
                if i == 0 { path.move_to(at) } else { path.line_to(at) }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    };
    canvas(|_, _, _| (), paint).size(px(side))
}

impl TerminalView {
    pub(super) fn find_field_focused(&self, window: &Window, cx: &App) -> bool {
        self.finder.open && self.finder.input.as_ref().is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    fn find_input(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(input) = &self.finder.input {
            return input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("chat.find.placeholder")));
        cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Change => this.find_anew(cx),
            InputEvent::PressEnter { shift, .. } => this.find(*shift, false, cx),
            _ => {}
        })
        .detach();
        self.finder.input = Some(input.clone());
        input
    }

    /// Opens the bar and gives it the keys. On the Mac it begins with what is selected, or was looked for last, in any app.
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.find_input(window, cx);
        let text = if cfg!(windows) { None } else { self.selected_line().or_else(|| last_find(cx)) };
        input.update(cx, |input, cx| {
            if let Some(text) = text {
                input.set_value(text, window, cx);
            }
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.finder.open = true;
        if !input.read(cx).value().is_empty() {
            self.find_anew(cx);
        }
        cx.notify();
    }

    /// Finds what is selected: the first line of it, in the find bar.
    pub(super) fn search_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(windows) {
            let Some(line) = self.selected_line() else { return };
            self.find_input(window, cx).update(cx, |input, cx| input.set_value(line, window, cx));
        }
        self.open_search(window, cx);
    }

    fn selected_line(&self) -> Option<String> {
        self.selected_text()?.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_owned)
    }

    /// The bar goes, and the terminal has the keys again. What was found stays selected.
    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finder.open = false;
        self.finder.again = None;
        self.grid.borrow_mut().vt.light(None);
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// The next one or the one before, also from the terminal: Windows then shows the bar, the Mac goes on without it.
    pub(super) fn find_step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.find_input(window, cx);
        if cfg!(windows) {
            if input.read(cx).value().is_empty() {
                return self.open_search(window, cx);
            }
            self.finder.open = true;
        } else if !self.finder.open && let Some(text) = last_find(cx) {
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
        self.find(back, false, cx);
    }

    /// The bar says something else than before: what is in front may still be it.
    fn find_anew(&mut self, cx: &mut Context<Self>) {
        self.find(false, true, cx);
    }

    fn find(&mut self, back: bool, anew: bool, cx: &mut Context<Self>) {
        let Some(text) = self.finder.input.as_ref().map(|input| input.read(cx).value()) else { return };
        let mut grid = self.grid.borrow_mut();
        if text.is_empty() {
            self.finder.needle = None;
            grid.vt.light(None);
            if cfg!(target_os = "macos") && anew {
                grid.vt.clear_selection();
            }
        } else {
            #[cfg(target_os = "macos")]
            cx.write_to_find_pasteboard(ClipboardItem::new_string(text.to_string()));
            let needle = vt::Needle::new(&text, self.finder.look);
            grid.vt.find(&needle, back, anew);
            if cfg!(windows) {
                self.finder.count = grid.vt.count(&needle);
                grid.vt.light(Some(needle.clone()));
            }
            self.finder.needle = Some(needle);
        }
        drop(grid);
        self.selection_changed(cx);
        cx.notify();
    }

    /// The program printed something: Windows counts once it has been still for a moment.
    pub(super) fn count_soon(&mut self, cx: &mut Context<Self>) {
        if !cfg!(windows) || !self.finder.open || self.finder.needle.is_none() {
            return;
        }
        self.finder.again = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(needle) = &this.finder.needle {
                    this.finder.count = this.grid.borrow_mut().vt.count(needle);
                    cx.notify();
                }
            });
        }));
    }

    pub fn finding(&self) -> bool {
        self.finder.open
    }

    pub(super) fn find_bar(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let input = self.finder.input.clone().filter(|_| self.finder.open)?;
        if let Some(look) = own::Look::of_theme() {
            return Some(self.own_bar(look, input, window, cx).into_any_element());
        }
        Some(if cfg!(windows) { self.windows_bar(input, window, cx).into_any_element() } else { self.mac_bar(input, window, cx).into_any_element() })
    }

    fn bar(&self) -> Stateful<Div> {
        div().id("find").absolute().flex().items_center().occlude().cursor_default().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    /// Which one is in front and of how many, and whether there is none.
    fn counted(&self) -> (String, bool) {
        let empty = self.finder.needle.is_none();
        let (front, total) = self.finder.count;
        let count = match front {
            _ if empty => String::new(),
            _ if total == 0 => t("chat.find.noMatch"),
            Some(front) => format!("{}/{total}", front + 1),
            None => format!("{total}{}", if total >= vt::MOST { "+" } else { "" }),
        };
        (count, !empty && total == 0)
    }

    fn windows_bar(&self, input: Entity<InputState>, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let color = crate::settings::color;
        let (accent, hi, dim) = (color("accent"), color("hi"), color("dim"));
        input.update(cx, |input, _| {
            input.set_editor_style(InputEditorStyle { foreground: hi, muted_foreground: dim, background: gpui::transparent_black(), selection: accent.opacity(0.45), caret: hi, ..Default::default() });
        });
        let focused = input.read(cx).focus_handle(cx).is_focused(window);
        let (count, none) = self.counted();
        let button = |id: &'static str, lines, hint: &'static str| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(22.0))
                .h(px(20.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(gpui::transparent_black())
                .text_color(color("accent-soft"))
                .hover(move |d| d.border_color(accent).text_color(hi))
                .tooltip(move |_, cx| cx.new(|_| Hint(t(hint).into())).into())
                .child(sign(lines, 12.0, 1.125))
        };
        self.bar()
            .top(px(7.0))
            .right(px(22.0))
            .h(px(28.0))
            .pl(px(6.0))
            .pr(px(4.0))
            .gap(px(4.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(accent.opacity(0.55))
            .bg(hsla(vt::mix(vt::theme().bg, Rgb(0, 0, 0), 0.12)))
            .shadow(vec![
                BoxShadow { color: gpui::black().opacity(0.5), offset: point(px(0.0), px(4.0)), blur_radius: px(14.0), spread_radius: px(0.0), inset: false },
                BoxShadow { color: accent.opacity(0.25), offset: Point::default(), blur_radius: px(8.0), spread_radius: px(0.0), inset: false },
            ])
            .font_family(crate::settings::installed(&["Cascadia Mono", "Consolas"]))
            .text_size(px(11.5))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .w(px(if window.viewport_size().width < px(420.0) { 110.0 } else { 190.0 }))
                    .h(px(20.0))
                    .px(px(6.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(if focused { accent } else { accent.opacity(0.3) })
                    .bg(gpui::black().opacity(0.35))
                    .child(Input::new(&input)),
            )
            .child(div().flex_none().min_w(px(54.0)).text_right().whitespace_nowrap().text_size(px(10.5)).text_color(if none { color("red") } else { dim }).child(count))
            .child(button("find-prev", UP, "chat.find.prev").on_click(cx.listener(|this, _, _, cx| this.find(true, false, cx))))
            .child(button("find-next", DOWN, "chat.find.next").on_click(cx.listener(|this, _, _, cx| this.find(false, false, cx))))
            .child(button("find-close", CROSS, "chat.find.close").on_click(cx.listener(|this, _, window, cx| this.close_search(window, cx))))
    }

    /// A tick with its name: it changes how the finder looks, and looks again.
    fn tick(&self, id: &'static str, name: String, hint: &'static str, on: bool, flip: fn(&mut vt::Look), cx: &mut Context<Self>) -> Stateful<Div> {
        let own = own::Look::of_theme().map(|look| look.tick(on));
        let square = div().flex().items_center().justify_center().size(px(14.0)).rounded(px(4.0)).text_color(gpui::white());
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .text_size(px(11.0))
            .child(own.unwrap_or_else(|| if on { square.bg(gpui::rgb(BLUE)).child(sign(TICK, 11.0, 1.6)) } else { square.bg(white(0.1)) }))
            .child(name)
            .tooltip(move |_, cx| cx.new(|_| Hint(t(hint).into())).into())
            .on_click(cx.listener(move |this, _, _, cx| {
                flip(&mut this.finder.look);
                if this.finder.needle.is_some() {
                    this.find_anew(cx);
                }
                cx.notify();
            }))
    }

    /// The Mac's search field: a glass, the text and, once there is some, a cross that empties it.
    fn mac_field(&self, input: Entity<InputState>, window: &Window, cx: &mut Context<Self>) -> Div {
        input.update(cx, |input, _| {
            input.set_editor_style(InputEditorStyle { foreground: white(0.85), muted_foreground: white(0.5), background: gpui::transparent_black(), selection: gpui::rgb(0x3f638b).into(), caret: white(0.85), ..Default::default() });
        });
        let ring = BoxShadow { color: Hsla::from(gpui::rgb(BLUE)).opacity(0.5), offset: Point::default(), blur_radius: px(0.0), spread_radius: px(3.0), inset: false };
        div()
            .flex()
            .flex_1()
            .items_center()
            .min_w(px(200.0))
            .h(px(24.0))
            .pl(px(7.0))
            .pr(px(6.0))
            .gap(px(4.5))
            .rounded(px(12.0))
            .bg(gpui::rgb(0x1e1e1e))
            .border(px(0.5))
            .border_color(white(0.1))
            .when(input.read(cx).focus_handle(cx).is_focused(window), |d| d.shadow(vec![ring]))
            .text_size(px(13.0))
            .child(div().text_color(white(0.55)).child(sign(GLASS, 12.5, 1.1)))
            .child(div().flex_1().child(Input::new(&input)))
            .when(!input.read(cx).value().is_empty(), |d| {
                let cross = div().flex().items_center().justify_center().size(px(13.0)).rounded_full().bg(white(0.55)).text_color(gpui::rgb(0x1e1e1e)).child(sign(CROSS, 11.0, 1.2));
                d.child(cross.id("find-clear").on_click(cx.listener(move |this, _, window, cx| {
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                    this.find_anew(cx);
                })))
            })
    }

    /// AppKit's own controls, as they look in the dark: a search field, three buttons and three ticks on a popover's glass.
    fn mac_bar(&self, input: Entity<InputState>, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let button = |id: &'static str, lines, side, hint: &'static str| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(20.0))
                .h(px(16.0))
                .pb(px(1.5))
                .rounded(px(4.0))
                .border_1()
                .border_color(white(0.05))
                .text_color(gpui::rgb(BLUE))
                .active(move |d| d.bg(white(0.12)))
                .tooltip(move |_, cx| cx.new(|_| Hint(t(hint).into())).into())
                .child(sign(lines, side, 1.1))
        };
        let (look, field) = (self.finder.look, self.mac_field(input, window, cx));
        let blur = |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
            window.paint_backdrop(bounds, Corners::all(px(8.0)), px(20.0), 1.2);
            window.paint_quad(fill(bounds, gpui::rgba(0x262626cc)).corner_radii(px(8.0)));
        };
        let glass = self
            .bar()
            .relative()
            .flex_1()
            .max_w(px(520.0))
            .p(px(8.0))
            .py(px(6.0))
            .gap(px(6.0))
            .rounded(px(8.0))
            .text_color(white(0.85))
            .font_family(".SystemUIFont")
            .child(canvas(|_, _, _| (), blur).absolute().inset_0())
            .child(field)
            .child(button("find-prev", UP, 17.0, "chat.find.prev.aria").on_click(cx.listener(|this, _, _, cx| this.find(true, false, cx))))
            .child(button("find-next", DOWN, 17.0, "chat.find.next.aria").on_click(cx.listener(|this, _, _, cx| this.find(false, false, cx))))
            .child(self.tick("find-case", "Aa".into(), "chat.find.case", look.case, |l| l.case = !l.case, cx))
            .child(self.tick("find-regex", ".*".into(), "chat.find.regex", look.regex, |l| l.regex = !l.regex, cx))
            .child(self.tick("find-word", t("chat.find.word"), "chat.find.word.help", look.word, |l| l.word = !l.word, cx))
            .child(button("find-close", CROSS, 16.0, "common.close").on_click(cx.listener(|this, _, window, cx| this.close_search(window, cx))));
        div().absolute().top(px(8.0)).left(px(8.0)).right(px(8.0)).flex().justify_end().child(glass)
    }
}

/// The Mac's accent colour in the dark.
const BLUE: u32 = 0x0a84ff;

fn white(alpha: f32) -> Hsla {
    gpui::white().opacity(alpha)
}

/// What was looked for last on this Mac, in any app.
fn last_find(cx: &App) -> Option<String> {
    #[cfg(target_os = "macos")]
    return cx.read_from_find_pasteboard().and_then(|item| item.text()).filter(|text| !text.is_empty());
    #[cfg(not(target_os = "macos"))]
    {
        let _ = cx;
        None
    }
}
