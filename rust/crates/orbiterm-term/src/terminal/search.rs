//! The find field and the search it runs.
use super::*;

/// The find field's editor colors, following the theme at open time.
pub(super) fn find_input_style() -> InputEditorStyle {
    InputEditorStyle {
        foreground: crate::settings::color("foreground"),
        muted_foreground: crate::settings::color("muted"),
        background: crate::settings::color("input"),
        border: crate::settings::color("border"),
        selection: crate::settings::color("selection"),
        caret: crate::settings::color("foreground"),
        ..InputEditorStyle::default()
    }
}

impl TerminalView {
    pub(super) fn find_field_focused(&self, window: &Window, cx: &App) -> bool {
        self.search_open
            && self.search_input.as_ref().is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    /// Opens the find bar inside this terminal view. Keeping the input entity
    /// here means its query and selection survive tab switches independently.
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reopening = !self.search_open;
        let input = if let Some(input) = self.search_input.clone() {
            input
        } else {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| orbiterm_base::t("chat.find.placeholder")));
            cx.subscribe(&input, |this, input, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.search_query = input.read(cx).value().to_string();
                    this.pending_search_nav = None;
                    this.grid.borrow_mut().vt.set_search_needle(&this.search_query);
                    this.ensure_search_task(cx);
                    cx.notify();
                }
                InputEvent::PressEnter { shift, .. } => this.queue_search_navigation(*shift, cx),
                InputEvent::Focus => this.search_keys = true,
                _ => {}
            })
            .detach();
            self.search_input = Some(input.clone());
            input
        };
        // Re-applied on every open, so a theme change while the bar was closed
        // doesn't leave the field with the old colors.
        input.update(cx, |state, _| state.set_editor_style(find_input_style()));

        self.search_open = true;
        self.search_keys = true;
        self.search_query = input.read(cx).value().to_string();
        self.grid.borrow_mut().vt.start_search(&self.search_query);
        self.focus_search_input(window, cx);
        if reopening && !self.search_query.is_empty() {
            if let Some(input) = &self.search_input {
                input.update(cx, |state, cx| state.select_all(window, cx));
            }
        }
        self.ensure_search_task(cx);
        cx.notify();
    }

    pub(super) fn focus_search_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = &self.search_input {
            input.update(cx, |state, cx| state.focus(window, cx));
        }
    }

    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = false;
        self.pending_search_nav = None;
        self.search_task.take();
        self.grid.borrow_mut().vt.clear_search();
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn queue_search_navigation(&mut self, previous: bool, cx: &mut Context<Self>) {
        if !self.search_open || self.search_query.is_empty() {
            return;
        }
        if self.grid.borrow().vt.search_progress().complete {
            self.pending_search_nav = None;
            if self.grid.borrow_mut().vt.search_navigate(previous) {
                cx.notify();
            }
        } else {
            self.pending_search_nav = Some(previous);
            self.ensure_search_task(cx);
        }
    }

    pub(super) fn ensure_search_task(&mut self, cx: &mut Context<Self>) {
        if !self.search_open || self.search_query.is_empty() || self.search_task.is_some() {
            return;
        }
        self.search_task = Some(cx.spawn(async move |this, cx| loop {
            let delay = this.update(cx, |this, cx| {
                if !this.search_open {
                    return None;
                }
                if !this.shown.get() {
                    return Some(Duration::from_millis(250));
                }
                if this.search_query.is_empty() {
                    return Some(Duration::from_millis(200));
                }

                let mut grid = this.grid.borrow_mut();
                let mut changed = grid.vt.progress_search();
                if grid.vt.search_progress().complete
                    && let Some(previous) = this.pending_search_nav.take()
                {
                    changed |= grid.vt.search_navigate(previous);
                }
                let busy = !grid.vt.search_progress().complete || this.pending_search_nav.is_some();
                drop(grid);
                if changed {
                    cx.notify();
                }
                Some(if busy { Duration::from_millis(33) } else { Duration::from_millis(200) })
            }).unwrap_or(None);
            let Some(delay) = delay else { break };
            cx.background_executor().timer(delay).await;
        }));
    }

    /// Finds what is selected: the first line of it, in the find bar.
    pub(super) fn search_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = self.selected_text().and_then(|t| t.lines().next().map(|l| l.trim().to_owned())).filter(|l| !l.is_empty()) else { return };
        self.open_search(window, cx);
        if let Some(input) = self.search_input.clone() {
            input.update(cx, |i, cx| i.set_value(line.clone(), window, cx));
            self.search_query = line;
            self.grid.borrow_mut().vt.set_search_needle(&self.search_query);
            self.ensure_search_task(cx);
            cx.notify();
        }
    }

    /// What the find field says of the matches: "3 / 12", "12+" while it still looks.
    pub(super) fn find_label(&self) -> String {
        let search_progress = self.grid.borrow().vt.search_progress();
        if self.search_query.is_empty() {
            String::new()
        } else if !search_progress.complete {
            if search_progress.total == 0 { "…".to_owned() } else { format!("{}+", search_progress.total) }
        } else if search_progress.total == 0 {
            orbiterm_base::t("chat.find.noMatch")
        } else if let Some(selected) = search_progress.selected {
            format!("{} / {}", selected + 1, search_progress.total)
        } else {
            search_progress.total.to_string()
        }
    }

    /// The find field over the terminal's top right corner.
    pub(super) fn find_bar(&self, input: Entity<InputState>, label: String, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = &self.name;
        let button = |kind: &str, glyph: &'static str| {
            div()
                .id(SharedString::from(format!("find-{kind}-{name}")))
                .flex_none()
                .ml_1()
                .w(px(26.0))
                .h(px(26.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .hover(|d| d.bg(crate::settings::color("hover")))
                .cursor_pointer()
                .child(glyph)
        };
        div()
            .flex()
            .id(SharedString::from(format!("find-bar-{name}")))
            .absolute()
            .top_2()
            .left_0()
            .right_0()
            .ml_auto()
            .mr_2()
            .max_w(px(460.0))
            .min_h(px(38.0))
            .items_center()
            .justify_end()
            .overflow_hidden()
            .px_1()
            .rounded_md()
            .border_1()
            .border_color(crate::settings::color("border"))
            .bg(crate::settings::color("popover"))
            .shadow_md()
            .cursor_default()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().flex_1().min_w(px(48.0)).self_stretch().child(Input::new(&input)))
            .when(!label.is_empty(), |bar| {
                bar.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_initial()
                        .min_w_0()
                        .overflow_hidden()
                        // Keep the preferred slot and its gap shrinkable together.
                        .child(div().ml_1().w(px(58.0)).h_0())
                        .child(
                            div()
                                .pl_1()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_xs()
                                .text_color(crate::settings::color("muted"))
                                .child(label),
                        ),
                )
            })
            .child(button("next", "↑").on_click(cx.listener(|this, _, window, cx| {
                this.queue_search_navigation(false, cx);
                this.focus_search_input(window, cx);
            })))
            .child(button("prev", "↓").on_click(cx.listener(|this, _, window, cx| {
                this.queue_search_navigation(true, cx);
                this.focus_search_input(window, cx);
            })))
            .child(button("close", "×").on_click(cx.listener(|this, _, window, cx| this.close_search(window, cx))))
    }
}
