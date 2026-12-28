# Rules for moving Orbiterm to Rust

What the Swift app (`mac/Sources/AtalayTerminal`) and the Electron app (`windows/src`) do is the specification. Every
feature stays; a behaviour is only different when the platform makes it so, and then the comment says why.

## Code
- One crate per area under `crates/`. Work only in the crate you were given. Never edit the workspace `Cargo.toml`,
  `vendor/`, `mac/`, `windows/` or another crate; a crate that isn't in the workspace's dependency list is declared with
  its version in your own `Cargo.toml`. Never leave a `Cargo.toml` that doesn't parse: it stops everyone's build.
- Cross-platform in one place: `cfg(target_os = "macos")` / `cfg(windows)` around the parts that really differ. For the
  Windows side read the Electron app's file of the same area, not only the Swift one.
- `orbiterm_base` has the shared parts: `paths` (home, data, claude, codex, agy, make_private, write_private), `prefs`
  (settings.json, the UserDefaults names), `i18n` (`t`, `tp`), `themes`, `color`, `proc` (libproc / Toolhelp), `now_ms`.
- Synchronous code on threads, `async-channel` for events to the UI. No tokio. `ureq` for HTTP, `tungstenite` for sockets.
- Errors reach the caller (`anyhow::Result`) or are logged with `tracing`; nothing is dropped in silence. No `unwrap` on
  anything that comes from a file, the network or another process.
- Nothing polls without need: this move exists to use less memory and CPU. Read files from where the last read ended,
  keep only what is shown, no clone of whole transcripts.
- Comments as in the Swift code: short, plain English, only what the code can't say itself.
- Every text the user sees comes from the catalogs (`mac/Resources/web/i18n/{en,tr}`), by the same keys. If a key is
  missing, list it in your report; never write English into the code.
- No test files, no `#[cfg(test)]`. Check by building and by running a throwaway program from the scratchpad on real data.

## Safety
- The user's own data is read-only while you work: never write to `~/.claude`, `~/.codex`, `~/.gemini`, `~/.cursor`,
  `~/Library/Application Support/atalay-terminal`, `%APPDATA%\Atalay's Terminal`, or a git repository of the user's.
  To try something that writes, set `HOME`, `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and `ORBITERM_DATA_DIR` to folders in the
  scratchpad.
- Never call Orbiterm's servers, start the app, open a window, end a process you didn't start, or touch the running
  Orbiterm. Never print a key, a token or an env file's value.
- No git commands that change anything (no commit, no branch, no stash).

## Building
```sh
export PATH=/opt/homebrew/opt/rustup/bin:$PATH ZIG=/opt/homebrew/opt/zig@0.16/bin/zig
cargo check -p <crate>                                   # the Mac
cargo check -p <crate> --target x86_64-pc-windows-gnu    # Windows, checked from the Mac
cargo clippy -p <crate>
```
