//! The menu of a right click on text that can be typed in: the system's, as the pages of today's app leave it to the system.

use crate::menu::{Item, Menu};
use crate::system::may_show;
use gpui::*;
use gpui_base::input::{Copy, Cut, InputBaseState, InputModeKind, InputState, Paste, SelectAll, TextareaState};
use orbiterm_base::t;
use std::rc::Rc;

/// What an item of it does.
#[derive(Clone, Copy)]
pub enum Edit {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// Cut, Copy, Paste and Select All, those that can't be used now dimmed.
pub fn items(editable: bool, selected: bool, act: impl Fn(Edit, &mut Window, &mut App) + 'static) -> Vec<Item> {
    let act = Rc::new(act);
    let item = |key: &str, letter: &str, edit: Edit| {
        let act = act.clone();
        let item = Item::new(t(key), move |window, cx| act(edit, window, cx));
        if cfg!(windows) { item.keys(format!("Ctrl+{letter}")) } else { item }
    };
    let mut items = Vec::new();
    if editable {
        items.push(item("menu.cut", "X", Edit::Cut).only_if(selected));
    }
    items.push(item("menu.copy", "C", Edit::Copy).only_if(selected));
    if editable {
        items.push(item("menu.paste", "V", Edit::Paste));
    }
    items.push(Item::Separator);
    items.push(item("menu.selectAll", "A", Edit::SelectAll));
    items
}

/// Every text field has it, not the code editors: today's has a menu of its own, the .env's none. A hidden run opens none.
pub(crate) fn init(cx: &mut App) {
    cx.observe_new(|state: &mut InputState, _, _| attach(state)).detach();
    cx.observe_new(|state: &mut TextareaState, _, _| attach(state)).detach();
}

fn attach<M: InputModeKind>(state: &mut InputBaseState<M>) {
    state.on_context_menu(Rc::new(|_, can, at, window, cx| {
        if !may_show() {
            return;
        }
        let list = items(can.is_editable(), can.is_copyable(), |edit, window, cx| {
            let action: Box<dyn Action> = match edit {
                Edit::Cut => Box::new(Cut),
                Edit::Copy => Box::new(Copy),
                Edit::Paste => Box::new(Paste),
                Edit::SelectAll => Box::new(SelectAll),
            };
            window.dispatch_action(action, cx);
        });
        Menu::system(list, at, window, cx);
    }));
}
