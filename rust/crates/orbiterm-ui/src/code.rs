//! What the code editors share (file-editor.js, env-editor.js: Monaco's defaults): the marks of what the cursor is on, the find and
//! go-to-line bars, the minimap, the scroll bars, the keys for whole lines, the command palette, and the list of words under the cursor. The
//! editors keep their own text and what only they have.

mod brackets;
mod colors;
mod fuzzy;
mod lights;
mod lines;
mod minimap;
mod palette;
mod quick;
mod search;
mod suggest;
mod tools;

use super::{c, ca, hair};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{EditorState, Input, InputEvent, InputState, Rope, RopeExt};
use fuzzy::{fuzzy, in_name, lit};
use quick::widget_fg;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

pub use brackets::{Bracket, Brackets, BracketsOf, join};
pub use colors::colors;
pub use lines::{LineOp, line_height, put_text, whole_lines};
pub use minimap::Cells;
pub use palette::{Command, Palette, PaletteEvent};
pub use search::is_word;
pub use suggest::{SUGGEST_ROWS, Take, gather, pick, suggest_box, suggest_height, suggest_top};
pub use tools::{Frame, Kept, Tools, style, text_left};
