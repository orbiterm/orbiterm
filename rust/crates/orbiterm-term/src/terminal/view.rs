//! The view: the grid, the find field, the bar, and which of them a key or a press is for.
use super::*;

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let terminal_focused = self.focus.is_focused(window);
        if terminal_focused {
            self.search_keys = false;
        }
        let search_focused = self.find_field_focused(window, cx);
        // The find input is part of this terminal's interaction, not a loss of
        // attention to the terminal itself. Keep core focus/cursor state, while
        // only installing the terminal's IME handler when its own focus handle
        // owns keyboard input.
        let focused = terminal_focused || search_focused;
        self.set_focused(focused);
        self.blink(focused && window.is_window_active(), cx);
        let cell = cell_size(window);
        self.look_for_link(window);
        let grid = self.grid.clone();
        let grid_paint = self.grid.clone();
        let selection_view = cx.entity().downgrade();
        let (input_focus, input_view) = (self.focus.clone(), cx.entity());
        let search_input = self.search_open.then(|| self.search_input.clone()).flatten();
        let search_label = self.find_label();
        let name = self.name.clone();

        div()
            .id(SharedString::from(format!("term-{name}")))
            .track_focus(&self.focus)
            .key_context(if self.agy { "Terminal Agy" } else { "Terminal" })
            .size_full()
            .relative()
            .when(!see_through(window, cx), |d| d.bg(hsla(vt::theme().bg)))
            .on_action(cx.listener(|this, _: &Copy, window, cx| {
                if this.find_field_focused(window, cx) || !(this.copy(cx) || this.copy_ai_selection()) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &Paste, window, cx| {
                if this.find_field_focused(window, cx) { cx.propagate() } else { this.paste(cx) }
            }))
            .on_action(cx.listener(|this, _: &SelectAll, window, cx| {
                if this.find_field_focused(window, cx) { cx.propagate() } else { this.select_all(cx) }
            }))
            .on_action(cx.listener(|this, _: &Find, window, cx| this.open_search(window, cx)))
            .on_action(cx.listener(|this, _: &FindNext, _, cx| this.queue_search_navigation(false, cx)))
            .on_action(cx.listener(|this, _: &FindPrevious, _, cx| this.queue_search_navigation(true, cx)))
            .on_action(cx.listener(|this, _: &ScrollToTop, _, cx| this.scroll_history(ScrollTarget::Top, cx)))
            .on_action(cx.listener(|this, _: &ScrollToBottom, _, cx| this.scroll_history(ScrollTarget::Bottom, cx)))
            .on_action(cx.listener(|this, _: &ScrollPageUp, _, cx| this.scroll_history(ScrollTarget::Pages(-1.0), cx)))
            .on_action(cx.listener(|this, _: &ScrollLineUp, _, cx| this.scroll_history(ScrollTarget::Lines(-1), cx)))
            .on_action(cx.listener(|this, _: &ScrollLineDown, _, cx| this.scroll_history(ScrollTarget::Lines(1), cx)))
            .on_action(cx.listener(|this, _: &FindSelection, window, cx| this.search_selection(window, cx)))
            .on_action(cx.listener(|this, _: &ScrollPageDown, _, cx| this.scroll_history(ScrollTarget::Pages(1.0), cx)))
            .on_action(cx.listener(|this, _: &ClearBuffer, _, cx| this.clear_buffer(cx)))
            .on_key_down(cx.listener(Self::key_down))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.focus.focus(window, cx);
                this.paste_paths(paths.paths(), cx);
            }))
            .on_scroll(cx.listener(Self::scroll))
            .when(self.link.is_some(), |d| d.cursor_pointer())
            .when(cfg!(windows) && matches!(self.link, Some(links::Target::File(_))), |d| d.tooltip(|_, cx| cx.new(|_| Hint(orbiterm_base::t("chat.ctrlClick").into())).into()))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered {
                    this.grid.borrow_mut().hover = None;
                    if this.link.is_some() {
                        cx.notify();
                    }
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            // Right-click is the app's menu, even when the program tracks the mouse
            // (agent TUIs do, and then a pane had no menu at all), unless the pane
            // sends right-clicks to its program.
            .on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if this.right_click_to_program && this.takes_mouse(ev.modifiers) {
                    this.mouse(GHOSTTY_MOUSE_ACTION_PRESS, Some(ev.button), ev.position, ev.modifiers);
                } else {
                    cx.emit(TerminalEvent::ContextMenu(ev.position));
                }
            }))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::press_middle))
            .on_mouse_move(cx.listener(Self::moved))
            .child(
                canvas(
                    move |bounds, window, _cx| {
                        let (cols, rows) = grid_size(bounds.size, cell);
                        let mut grid = grid.borrow_mut();
                        grid.fit(cols, rows, cell, window.scale_factor());
                    },
                    move |bounds, _, window, cx| {
                        window.with_content_mask(Some(ContentMask { bounds }), |window| {
                            paint_grid(bounds, &grid_paint, focused, window, cx);
                        });
                        let view = selection_view.clone();
                        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = view.update(cx, |this, cx| this.drag(ev, cx));
                            }
                        });
                        window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = selection_view.update(cx, |this, cx| this.let_go(ev, cx));
                            }
                        });
                        // While focused, the OS input methods (Pinyin, Japanese,
                        // dead keys) type into this terminal.
                        if terminal_focused {
                            window.handle_input(&input_focus, ElementInputHandler::new(bounds, input_view), cx);
                        }
                    },
                )
                .size_full(),
            )
            .when_some(search_input, |d, input| d.child(self.find_bar(input, search_label, cx)))
    }
}

impl TerminalView {
    /// The link under the pointer now, and what of it is underlined.
    fn look_for_link(&mut self, window: &Window) {
        let hover = self.grid.borrow().hover;
        // Windows underlines a path under the pointer at once (and says how to open it); the Mac and a web address wait for the key.
        let held = link_mods(&window.modifiers());
        let found = hover
            .filter(|_| held || cfg!(windows))
            .and_then(|pos| self.link_at(pos))
            .filter(|(link, ..)| held || (cfg!(windows) && matches!(link, links::Target::File(_))));
        let (link, spans) = found.map(|(link, spans, _)| (link, spans)).unzip();
        self.link = link;
        self.grid.borrow_mut().link_spans = spans.unwrap_or_default();
    }

    /// The left button: a link, the scrollbar, the program, or the start of a selection.
    fn press(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        cx.notify();
        if link_mods(&ev.modifiers) && self.click_link(ev.position, cx) { return; }
        let mut g = self.grid.borrow_mut();
        if let (Some(track), Some(thumb)) = (g.track, g.thumb)
            && track.contains(&ev.position)
        {
            let grab = scrollbar_grab_at(f32::from(thumb.origin.y), f32::from(thumb.size.height), f32::from(ev.position.y));
            self.scrollbar_grab = Some(grab);
            if !thumb.contains(&ev.position) {
                let sb = g.vt.scrollbar();
                let top = f32::from(ev.position.y - track.origin.y) - grab;
                let min = f32::from(g.cell.height);
                g.vt.scroll_to_row(scrollbar_row_at(sb.total, sb.len, f32::from(track.size.height), min, top));
            }
            drop(g);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        drop(g);
        if self.mouse(GHOSTTY_MOUSE_ACTION_PRESS, Some(ev.button), ev.position, ev.modifiers) {
            // The program took the click: the old selection ends, so a copy can't repeat it.
            self.clear_selection(cx);
        } else {
            self.start_selection(ev.position, ev.modifiers.shift && ev.click_count <= 1, cx);
        }
    }

    /// The middle button pastes the primary selection where there is one.
    fn press_middle(&mut self, ev: &MouseDownEvent, _: &mut Window, _cx: &mut Context<Self>) {
        if !self.mouse(GHOSTTY_MOUSE_ACTION_PRESS, Some(ev.button), ev.position, ev.modifiers) {
            // Without a PRIMARY selection (the Mac, Windows) an unclaimed middle-click does nothing.
            #[cfg(target_os = "linux")]
            if let Some(text) = _cx.read_from_primary().and_then(|item| item.text()).filter(|text| !text.is_empty()) {
                let bytes = self.grid.borrow().vt.paste_bytes(&text);
                self.send(&bytes);
            }
        }
    }

    /// The pointer moved over the terminal.
    fn moved(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.grid.borrow_mut().hover = Some(ev.position);
        let moved = cfg!(windows) && {
            let g = self.grid.borrow();
            let (x, y) = local(&g, ev.position);
            let at = ((x / f32::from(g.cell.width)) as u16, (y / f32::from(g.cell.height)) as u16);
            self.hover_cell.replace(at) != at
        };
        if link_mods(&ev.modifiers) || self.link.is_some() || moved {
            cx.notify();
        }
        if !self.selecting && ev.pressed_button.is_none() {
            self.mouse(GHOSTTY_MOUSE_ACTION_MOTION, None, ev.position, ev.modifiers);
        }
    }

    /// The pointer moved anywhere in the window while a button may be held: the scrollbar's thumb, the program's drag, a selection.
    fn drag(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.scrollbar_grab.is_some() {
            if ev.pressed_button != Some(MouseButton::Left) {
                self.scrollbar_grab = None;
                return;
            }
            let mut g = self.grid.borrow_mut();
            let sb = g.vt.scrollbar();
            let (track, min) = (f32::from(g.cell.height) * f32::from(g.vt.rows), f32::from(g.cell.height));
            let top = f32::from(ev.position.y - g.origin.y) - self.scrollbar_grab.unwrap_or(0.0);
            g.vt.scroll_to_row(scrollbar_row_at(sb.total, sb.len, track, min, top));
            drop(g);
            cx.notify();
            return;
        }
        if !self.selecting && ev.pressed_button.is_some() && !self.grid.borrow().buttons_down.is_empty() {
            self.mouse(GHOSTTY_MOUSE_ACTION_MOTION, ev.pressed_button, ev.position, ev.modifiers);
            if ev.pressed_button == Some(MouseButton::Left) {
                self.edge_drag_to(ev.position, cx);
            }
        }
        if self.selecting {
            self.selection_pointer = ev.position;
            if ev.pressed_button == Some(MouseButton::Left) {
                self.select(Select::Drag, ev.position, cx);
            } else {
                self.selection_scroll = None;
                self.finish_selection(Some(ev.position), cx);
            }
        }
    }

    /// A button was let go anywhere in the window.
    fn let_go(&mut self, ev: &MouseUpEvent, cx: &mut Context<Self>) {
        if self.scrollbar_grab.is_some() {
            if ev.button == MouseButton::Left {
                self.scrollbar_grab = None;
                cx.stop_propagation();
            }
            return;
        }
        if ev.button == MouseButton::Left {
            self.edge_drag = None;
        }
        if (!self.selecting || ev.button != MouseButton::Left) && self.grid.borrow().buttons_down.contains(&ev.button) {
            self.mouse(GHOSTTY_MOUSE_ACTION_RELEASE, Some(ev.button), ev.position, ev.modifiers);
        }
        if self.selecting && ev.button == MouseButton::Left {
            self.selection_scroll = None;
            self.finish_selection(Some(ev.position), cx);
            cx.stop_propagation();
        }
    }
}
