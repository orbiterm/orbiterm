# Orbiterm in Rust

One program for the Mac and Windows, drawn with GPUI, in place of the Swift app (`../mac`) and the Electron app (`../windows`).
Only the orbit map, Viktoria, the year's story and the 3D raid are still web pages; each has a web view only while it is on the
screen.

## Where things are

| Crate | What it holds |
| --- | --- |
| `orbiterm` | the program: windows, tabs, the dashboard, keys and menus, and what ties the screens to each other |
| `orbiterm-base` | paths, settings, texts (`t`, `tp`), themes, processes |
| `orbiterm-engine`, `orbiterm-usage` | which AIs run, what they do and spend, their limits |
| `orbiterm-model` | chats, launching, accounts, savers, shortcuts: rules without a screen |
| `orbiterm-term`, `ghostty-sys` | the terminals (Ghostty's VT) and the session host that keeps them alive |
| `orbiterm-cloud` | the API, the live line, updates |
| `orbiterm-git`, `orbiterm-env`, `orbiterm-notes` | Source Control and worktrees, env files, notes and their MCP servers |
| `orbiterm-ui` | the kit every screen is made of; `UI.md` says how |
| `orbiterm-ui-*` | the screens |
| `orbiterm-web` | the web windows |
| `vendor/` | GPUI and its base controls, with our changes |

The texts, themes, pictures, sounds and web pages are the ones in `../mac/Resources`: there is one copy of each.
`PORTING.md` has the rules the code follows.

## Building

Rust 1.95 (rustup takes it from `rust-toolchain.toml`), zig 0.16 for Ghostty's VT, libclang for its header.

Ghostty is a git submodule: `git submodule update --init --depth 1`.

- **Mac:** the Command Line Tools, `brew install rustup zig@0.16`.
- **Windows:** `winget install Rustlang.Rustup LLVM.LLVM JRSoftware.InnoSetup`, Visual Studio's Build Tools with "Desktop
  development with C++" (its Windows SDK has the shader compiler), zig 0.16 with its path in `ZIG`. The first `git checkout` may need
  `git config core.longpaths true`.

```sh
export PATH=/opt/homebrew/opt/rustup/bin:$PATH ZIG=/opt/homebrew/opt/zig@0.16/bin/zig
cargo run -p orbiterm                                               # the Mac
cargo check -p orbiterm --bins --target x86_64-pc-windows-gnu       # Windows, checked from the Mac (needs mingw-w64)
```

A build is a trial unless `ORBITERM_RELEASE=1` is set: it runs beside the installed Orbiterm, keeps its own data
(`orbiterm-rust`), takes the settings and the open chats over by copying them, and leaves the AIs' settings, their hooks and the
updates to the installed one.

| Variable | For |
| --- | --- |
| `ATALAY_API_URL` | another API (debug builds only) |
| `ORBITERM_DATA_DIR` | another data folder |
| `ORBITERM_HIDDEN=1` | no window on the screen |
| `ORBITERM_WEB_DIR` | another folder of web pages |

Started with `--new-terminal [folder]`, `--open-session <id>`, `--shortcuts` or `--update` it does that; a second start hands them
to the one that runs.

## Packages

`packaging/mac.sh` makes the Mac app, `packaging/windows.ps1` (on Windows) the installer. Both make the trial; `RELEASE=1` /
`-Release` the real one. The trial talks to the staging API and needs its keys, as today's staging builds do
(`~/.atalay-terminal/client-key-staging`, on Windows `client-key-windows-staging`, and `staging-access-key`). Neither script
publishes anything. `packaging/LICENSES.md` has the notices of everything inside; `licenses.py` writes it.
