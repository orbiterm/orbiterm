//! Moderation: an admin's powers on someone's profile, behind one switch. `Mode` is the switch (off at every start, off after 15
//! idle minutes), `Console` is what the mode draws over a profile, `ModeSwitch` and `OwnShield` are the two controls of a
//! profile's own page, and `open` shows one person's console as a page of its own.

mod console;
mod mode;
mod page;
mod parts;
mod words;

pub use console::{Changed, Console};
pub use mode::{Mode, ModeEvent};
pub use page::{ModerationPage, OwnShield, mode_switch, open};

/// Whether this computer's account is an admin: `me.admin` of the social snapshot (`orbiterm_cloud::social::snapshot`). Only an
/// admin's app has the mode; the API decides every action anyway.
pub fn is_admin(snapshot: &serde_json::Value) -> bool {
    snapshot.pointer("/me/admin").and_then(serde_json::Value::as_bool) == Some(true)
}
