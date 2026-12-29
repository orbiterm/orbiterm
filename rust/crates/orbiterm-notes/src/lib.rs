//! The notes and the MCP server.
pub mod ai;
pub mod attachments;
pub mod document;
pub mod editor;
pub mod fractional;
pub mod library;
pub mod line;
pub mod markdown;
pub mod mcp;
pub mod note;
pub mod pasted;
pub mod projects;
pub mod redact;
pub mod secrets;
pub mod store;
pub mod sync;
#[cfg(windows)]
pub mod unseal;
pub mod util;
pub mod view;
