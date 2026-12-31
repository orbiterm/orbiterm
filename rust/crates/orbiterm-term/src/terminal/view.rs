//! The view: the grid, the find field, the bar, and which of them a key or a press is for.
use super::*;

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let terminal_focused = self.focus.is_focused(window);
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
        let find_bar = self.find_bar(window, cx);

        div()
            .id(SharedString::from(format!("term-{}", self.name)))
            .track_focus(&self.focus)
            .key_context(if self.agy { "Terminal Agy" } else { "Terminal" })
            .size_full()
            .relative()
            .when(!see_through(window, cx), |d| d.bg(hsla(vt::theme().bg)))
            .map(|d| Self::commands(d, cx))
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.focus.focus(window, cx);
                this.paste_paths(paths.paths(), cx);
                cx.emit(TerminalEvent::Dropped);
            }))
            .map(|d| self.pointer(d, cx))
            .child(self.screen(focused, cell, window, cx))
            .children(self.address.clone().filter(|_| cfg!(target_os = "macos")).map(address))
            .children(find_bar)
    }
}

/// Where the marked link under the pointer leads, at the bottom left.
fn address(link: SharedString) -> impl IntoElement {
    let theme = vt::theme();
    div()
        .absolute()
        .left_0()
        .bottom_0()
        .max_w_full()
        .px(px(2.0))
        .bg(hsla(theme.fg))
        .text_color(hsla(theme.bg))
        .font_family("Optima")
        .text_size(px(12.0))
        .line_height(px(15.0))
        .truncate()
        .child(link)
}

impl TerminalView {
    /// The commands of the menus and the keys, which the find field has first.
    fn commands(d: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        d.on_action(cx.listener(|this, _: &Copy, window, cx| {
            if this.find_field_focused(window, cx) || !(this.copy(cx) || this.copy_ai_selection(cx)) {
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
            .on_action(cx.listener(|this, _: &FindNext, window, cx| this.find_step(false, window, cx)))
            .on_action(cx.listener(|this, _: &FindPrevious, window, cx| this.find_step(true, window, cx)))
            .on_action(cx.listener(|this, _: &ScrollToTop, _, cx| this.scroll_history(ScrollTarget::Top, cx)))
            .on_action(cx.listener(|this, _: &ScrollToBottom, _, cx| this.scroll_history(ScrollTarget::Bottom, cx)))
            .on_action(cx.listener(|this, _: &ScrollPageUp, _, cx| this.scroll_history(ScrollTarget::Pages(-1.0), cx)))
            .on_action(cx.listener(|this, _: &ScrollLineUp, _, cx| this.scroll_history(ScrollTarget::Lines(-1), cx)))
            .on_action(cx.listener(|this, _: &ScrollLineDown, _, cx| this.scroll_history(ScrollTarget::Lines(1), cx)))
            .on_action(cx.listener(|this, _: &FindSelection, window, cx| this.search_selection(window, cx)))
            .on_action(cx.listener(|this, _: &ScrollPageDown, _, cx| this.scroll_history(ScrollTarget::Pages(1.0), cx)))
            .on_action(cx.listener(|this, _: &ClearBuffer, _, cx| this.clear_buffer(cx)))
    }

    /// What the mouse does over it, and how it looks there.
    fn pointer(&self, d: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let tracks = self.grid.borrow().vt.mouse_tracking();
        d.on_scroll(cx.listener(Self::scroll))
            // On Windows a hand over a link, and an arrow where the program has the mouse; on the Mac always the text's pointer.
            .cursor_text()
            .when(cfg!(windows) && tracks, |d| d.cursor_default())
            .when(cfg!(windows) && self.link.is_some(), |d| d.cursor_pointer())
            .when(cfg!(windows) && matches!(self.link, Some(links::Target::File(_))), |d| d.tooltip(|_, cx| cx.new(|_| Hint(orbiterm_base::t("chat.ctrlClick").into())).into()))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered {
                    this.grid.borrow_mut().hover = None;
                    this.bar_pointer(false, None, cx);
                    if this.link.is_some() {
                        cx.notify();
                    }
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            // Right-click is the app's menu, even when the program tracks the mouse
            // (agent TUIs do, and then a pane had no menu at all), unless the pane
            // sends right-clicks to its program.
            .on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.focus.focus(window, cx);
                if this.right_click_to_program && this.takes_mouse(ev.modifiers) {
                    this.mouse(GHOSTTY_MOUSE_ACTION_PRESS, Some(ev.button), ev.position, ev.modifiers);
                } else {
                    cx.emit(TerminalEvent::ContextMenu(ev.position));
                }
            }))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::press_middle))
            .on_mouse_move(cx.listener(Self::moved))
    }

    /// The grid and the bar over it.
    fn screen(&self, focused: bool, cell: Size<Pixels>, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let terminal_focused = self.focus.is_focused(window);
        let grid = self.grid.clone();
        let grid_paint = self.grid.clone();
        let selection_view = cx.entity().downgrade();
        let (input_focus, input_view) = (self.focus.clone(), cx.entity());
        let bar_view = selection_view.clone();
        canvas(
            move |bounds, window, cx| {
                let (settles, wait, room) = {
                    let mut grid = grid.borrow_mut();
                    let settles = grid.settle(grid_size(bounds.size, cell), cell, window.scale_factor());
                    (settles, grid.lay_bar(bounds, cx.reduce_motion()), grid.bar_room())
                };
                if settles {
                    let view = bar_view.clone();
                    cx.spawn(async move |cx| {
                        // A timer may be a little early.
                        cx.background_executor().timer(SETTLE + Duration::from_millis(5)).await;
                        let _ = view.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                }
                if let Some(wait) = wait {
                    let _ = bar_view.update(cx, |this, cx| this.watch_bar(wait, cx));
                }
                room.filter(|_| cfg!(windows)).map(|room| window.insert_hitbox(room, HitboxBehavior::Normal))
            },
            move |bounds, bar, window, cx| {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    paint_grid(bounds, &grid_paint, focused, window, cx);
                });
                if let Some(bar) = bar {
                    window.set_cursor_style(CursorStyle::Arrow, &bar);
                }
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
        .size_full()
    }

    /// The link under the pointer now, and what of it is underlined.
    fn look_for_link(&mut self, window: &Window) {
        let hover = self.grid.borrow().hover;
        // Windows underlines a path under the pointer at once (and says how to open it); the Mac and a web address wait for the key.
        let held = link_mods(&window.modifiers());
        let found = hover
            .filter(|_| held || cfg!(windows))
            .and_then(|pos| self.link_at(pos))
            .filter(|(link, _)| held || (cfg!(windows) && matches!(link, links::Target::File(_))));
        let (link, hit) = found.unzip();
        self.link = link;
        let (address, spans) = hit.map(|hit| (hit.marked.then(|| hit.target.into()), hit.spans)).unwrap_or_default();
        self.address = address;
        self.grid.borrow_mut().link_spans = spans;
    }

    /// The left button: the bar, a link, the program, or the start of a selection.
    fn press(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        cx.notify();
        if self.press_bar(ev, cx) { return cx.stop_propagation(); }
        if link_mods(&ev.modifiers) && self.click_link(ev.position, cx) { return; }
        (self.picking, self.picked) = (None, None);
        self.asked.take();
        if self.mouse(GHOSTTY_MOUSE_ACTION_PRESS, Some(ev.button), ev.position, ev.modifiers) {
            // The program took the click: the old selection ends, so a copy can't repeat it.
            self.clear_selection(cx);
            self.picking = Some((ev.position, ev.click_count > 1));
            cx.emit(TerminalEvent::Picking);
        } else {
            self.start_selection(ev.position, ev.modifiers.shift && ev.click_count <= 1, cx);
        }
    }

    fn press_middle(&mut self, ev: &MouseDownEvent, _: &mut Window, _: &mut Context<Self>) {
        self.mouse(GHOSTTY_MOUSE_ACTION_PRESS, Some(ev.button), ev.position, ev.modifiers);
    }

    /// The pointer moved over the terminal.
    fn moved(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.grid.borrow_mut().hover = Some(ev.position);
        self.bar_pointer(true, Some(ev.position), cx);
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

    /// The pointer moved anywhere in the window while a button may be held: the bar, the program's drag, a selection.
    fn drag(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.drag_bar(ev, cx) {
            return;
        }
        if !self.selecting && ev.pressed_button.is_some() && !self.grid.borrow().buttons_down.is_empty() {
            self.mouse(GHOSTTY_MOUSE_ACTION_MOTION, ev.pressed_button, ev.position, ev.modifiers);
            if ev.pressed_button == Some(MouseButton::Left) {
                // Past a hand's shake: a click selects nothing.
                if let Some((from, moved)) = &mut self.picking {
                    *moved |= (ev.position - *from).magnitude() > 4.0;
                }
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
        if ev.button == MouseButton::Left && self.let_bar_go(cx) {
            return cx.stop_propagation();
        }
        if ev.button == MouseButton::Left {
            self.edge_drag = None;
        }
        if (!self.selecting || ev.button != MouseButton::Left) && self.grid.borrow().buttons_down.contains(&ev.button) {
            self.mouse(GHOSTTY_MOUSE_ACTION_RELEASE, Some(ev.button), ev.position, ev.modifiers);
        }
        if ev.button == MouseButton::Left && self.picking.take().is_some_and(|(_, moved)| moved) && self.ai_front() {
            let at = orbiterm_base::now_ms();
            self.picked = Some(Picked { at, text: None });
            cx.emit(TerminalEvent::Picked(at));
        }
        if self.selecting && ev.button == MouseButton::Left {
            self.selection_scroll = None;
            self.finish_selection(Some(ev.position), cx);
            cx.stop_propagation();
        }
    }
}
