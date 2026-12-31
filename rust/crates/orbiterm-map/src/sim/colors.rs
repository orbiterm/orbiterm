//! The colours that mean something on the map: the tools', the states', the sessions', how full a context is. The map has its
//! own whatever the theme, but for one that draws the map its own way: there they are the theme's, as in the rest of the app.
use super::base::color;
use orbiterm_gpu::scene::Color;

/// The tool stations on the outer ring.
pub const CATS: [&str; 9] = ["web", "browser", "read", "search", "edit", "bash", "agent", "mcp", "plan"];
/// Where a subagent's own station is among them.
pub const AGENT: usize = 6;
pub const STATES: [&str; 4] = ["busy", "waiting", "idle", "ended"];
pub const VIOLET: u32 = 0x9d6bff;

#[derive(Clone, Debug, PartialEq)]
pub struct Colors {
    pub tools: [u32; 9],
    pub states: [u32; 4],
    /// The hues sessions are told apart by.
    pub sessions: [u32; 10],
    /// A context half empty, filling up, nearly full.
    pub context: [u32; 3],
}

impl Default for Colors {
    fn default() -> Self {
        Colors {
            tools: [0x38bdf8, 0x5b8cff, 0x3dffa8, 0xb8ff3d, 0xffd23f, 0xff5c8a, VIOLET, 0xe879f9, 0xa99bc4],
            states: [0xf88008, 0xff2e63, 0x00e5ff, 0x5c4d40],
            sessions: [0xffb057, 0x00e5ff, VIOLET, 0x3dffa8, 0xff5c8a, 0x5b8cff, 0xffd23f, 0xb8ff3d, 0xe879f9, 0xf5ebe0],
            context: [0xf88008, 0xffd23f, 0xff4d4d],
        }
    }
}

impl Colors {
    pub fn tool(&self, cat: &str) -> Option<u32> {
        CATS.iter().position(|c| *c == cat).map(|i| self.tools[i])
    }
    pub fn state(&self, state: &str) -> u32 {
        self.states[STATES.iter().position(|s| *s == state).unwrap_or(0)]
    }
    pub fn state_color(&self, state: &str) -> Color {
        color(self.state(state))
    }
    pub fn session(&self, number: usize) -> Color {
        color(self.sessions[number % self.sessions.len()])
    }
    pub fn context(&self, share: f32) -> u32 {
        self.context[if share < 0.5 { 0 } else if share < 0.8 { 1 } else { 2 }]
    }
}
