//! Orbiterm's layouts that keep the terminals inside the main window, in tabs and splits, with their own frame round
//! them. Each is a layout of Herdr's made ours: its sizes, colours and ways, with Orbiterm's own parts in its look. The app
//! plugs in through `host::Host`, and dresses its terminals with `pane`.

pub mod host;
mod look;
mod lucide;
pub mod pane;
pub mod t3;

use gpui::prelude::*;
use gpui::*;

actions!(dock, [GoHome, GoTo, NewMenu, ToggleLists, SettleFront, UndoPut, Details, NextAgent, PreviousAgent]);

/// The frame of the layout that is on, round the app's tabs.
pub enum Docked {
    T3(Entity<t3::T3>),
}

impl Docked {
    /// The frame of a layout by its id. None: it has none, the app draws its own.
    pub fn new(id: &str, window: &mut Window, cx: &mut App) -> Option<Docked> {
        match id {
            "t3" => Some(Docked::T3(cx.new(|cx| t3::T3::new(window, cx)))),
            _ => None,
        }
    }

    /// The layout's id.
    pub fn id(&self) -> &'static str {
        match self {
            Docked::T3(_) => "t3",
        }
    }

    pub fn view(&self) -> AnyView {
        match self {
            Docked::T3(t3) => t3.clone().into(),
        }
    }

    /// The list of chats shows or hides.
    pub fn toggle_chats(&self, cx: &mut App) {
        match self {
            Docked::T3(t3) => t3.update(cx, |t3, cx| t3.toggle_side(cx)),
        }
    }

    /// The layout's own keys, heard at the window's root: they work whatever has the keys in it.
    pub fn keys(&self, root: Div) -> Div {
        let Docked::T3(t3) = self;
        fn on<A: Action>(root: Div, t3: &Entity<t3::T3>, act: fn(&mut t3::T3, &mut Window, &mut Context<t3::T3>)) -> Div {
            let t3 = t3.clone();
            root.on_action(move |_: &A, window, cx| t3.update(cx, |t3, cx| act(t3, window, cx)))
        }
        let root = on::<GoHome>(root, t3, |t, window, cx| t.go_home(window, cx));
        let root = on::<GoTo>(root, t3, |t, window, cx| t.open_pick(false, window, cx));
        let root = on::<NewMenu>(root, t3, |t, window, cx| t.open_pick(true, window, cx));
        let root = on::<ToggleLists>(root, t3, |t, _, cx| t.toggle_lists(cx));
        let root = on::<SettleFront>(root, t3, |t, window, cx| {
            if let Some(id) = t.viewed(cx) {
                t.settle(&id, window, cx);
            }
        });
        let root = on::<UndoPut>(root, t3, |t, _, cx| t.undo(cx));
        let root = on::<Details>(root, t3, |t, window, cx| t.toggle_details(window, cx));
        let root = on::<NextAgent>(root, t3, |t, window, cx| t.step(1, window, cx));
        on::<PreviousAgent>(root, t3, |t, window, cx| t.step(-1, window, cx))
    }
}
