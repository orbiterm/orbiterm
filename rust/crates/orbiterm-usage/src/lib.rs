//! What the AIs used and what is left: the spend and token ledgers, the limits, the hooks that tell what Codex and Cursor do.
//! One module per Swift file (`Engine/Ledger.swift` is `ledger`, `TokenSavers.swift` is `savers`); `support` holds what
//! they take from `Engine/Support.swift` (prices, model names, ISO times).

pub mod agy_usage;
pub mod codex_hooks;
pub mod codex_usage;
mod copies;
pub mod cursor_hooks;
pub mod cursor_usage;
pub mod ledger;
pub mod limits;
pub mod prices;
pub mod savers;
pub mod support;
pub mod token_ledger;
mod transcript;
