# Orbiterm in Rust: how this code is built

For every AI and every person who changes something under `rust/`. Read it before the first edit; what you write has to fit it.
`README.md` says how to build, `UI.md` how a screen is drawn.

## The architecture: layers, with ports

An onion (ports and adapters), cut into crates so that Cargo itself keeps the direction. A crate may use the layers below it,
never one above and never a neighbour that isn't listed here.

| Layer | Crates | What belongs there | What never does |
| --- | --- | --- | --- |
| 5 App | `orbiterm` | starts everything, windows, tabs, keys, menus; implements the ports and plugs the parts together | rules of an area, drawing of a page |
| 4 Screens | `orbiterm-ui-*`, `orbiterm-map`, `orbiterm-mascot` | one area's pages: they show state and pass on what the user does | HTTP, SQL, file formats, business rules, another screen's inside (only `orbiterm-ui-profile` uses others: the pieces of messages, moments, community and settings it shows on its pages) |
| 3 Kit | `orbiterm-ui`, `orbiterm-gpu`, `orbiterm-flame` | colours, sizes, controls, sheets, menus, charts, a person's plate and face, tagged texts, what a screen reader hears, 3D, card flames (`orbiterm-flame` sits on `orbiterm-gpu`); `Hub` and `Online`, which hand the logic's state to the screens | anything only one screen needs |
| 2 Logic | `orbiterm-engine`, `orbiterm-usage`, `orbiterm-model`, `orbiterm-cloud`, `orbiterm-git`, `orbiterm-env`, `orbiterm-notes`; `orbiterm-term` (with its terminal view) | the rules, the services, storage, the server's API, the session host | GPUI (only `orbiterm-term`'s view has it), texts written in the code |
| 1 Base | `orbiterm-base`, `ghostty-sys` | paths, settings, texts, themes, layouts, processes, the shell and its quoting, masking of keys, streamer names | anything about chats, accounts, notes |

- **Neighbours in layer 2:** the engine uses usage, the model uses engine and usage, git uses the model. Cloud, env, notes, term and
  usage use the base alone.
- **Ports:** a lower layer that needs something from above declares a small trait (`pub trait Host`) and the app implements it:
  `orbiterm_engine::Host`, `orbiterm_cloud::Host`, `orbiterm_ui_notes::host::Host`, `orbiterm_ui_layouts::host::Host`. Never
  a call upwards, a callback in a global, or a new dependency to get around it.
- **Layouts:** Orbit is the app's own window (`orbiterm/src/window.rs`). A layout that arranges the whole main window in
  another way is a view in `orbiterm-ui-layouts`, one variant of `Docked` each, with the terminals as tabs of that window
  (`desk::dock`). Through its port it gets the tabs, the stage the terminals are drawn on and the app's own screens; it
  keeps no terminal, chat or account of its own. What its lists show is a rule in `orbiterm-model` (`inbox`).
- **Services:** an area's work is behind one type or a few functions of its logic crate (`Cloud`, `Library`, `Engine`,
  `SidebarModel`). A screen calls those. It doesn't know which file or address is behind them.
- **HTTP** is in `orbiterm-cloud` only, and in `orbiterm-usage` for an AI's own usage. A `ureq` in another `Cargo.toml` is a mistake.
- **State has one owner.** The engine's is in `Hub`, the server's in `Online`, an area's in its store. Screens read it and
  subscribe to its events; they keep no copy that can go stale.
- **Where does my change go?** A rule or a calculation: logic. A call to the server: `orbiterm-cloud`. A look two screens
  share: the kit. A page: its screen crate. A layout of the whole window: `orbiterm-ui-layouts`. A new area: a logic crate
  and a screen crate of its own, joined in the app.

## SOLID, as it is meant here

- One subject per file and per type. A file that passes about 800 lines or a function that passes about 80 is split by
  subject before more goes in; the name of the new file says the subject.
- Extend by a new type, an enum's variant or a port, not by an `if` for a special case in five places.
- Traits are small, and exist only where there are two sides or a layer to cross. No trait, builder, macro or generic "for later".
- The outer layers depend on the inner ones; what differs by system sits behind one function with a `cfg(target_os = "macos")`
  and a `cfg(windows)` side, not all over the callers.
- Look for what is there first: `grep` the kit and the logic crate. No second copy of a helper, a constant, a key or a rule.
- Leave nothing dead: what your change makes unused goes in the same change.

## Rules that hold everywhere

- **The old apps are the specification** while people still use them: `../mac/Sources` and `../mac/Resources/web` (Mac),
  `../windows/src` (Windows). A behaviour differs only where somebody decided so, and then a comment says why.
- **Both systems, always.** Every feature works on the Mac and on Windows. Check both before you say it is done (below).
- **Texts** come from `../mac/Resources/web/i18n/{en,tr}` by their key (`t`, `tp`), English and Turkish together.
- **Errors** go to the caller (`anyhow::Result`) or into the log (`tracing`). No `unwrap` or `expect` on what comes from a file,
  the network, the user or another process. Never log a token, a key, a note or an env value.
- **Nothing blocks the window.** Files, git, the network and long work run on a background thread (`cx.background_spawn`); the
  answer comes back with `this.update`. No lock is held while something slow runs. There is no tokio here.
- **Nothing runs unseen.** No polling, timer or animation in a page that isn't on the screen; long lists are virtual.
- **The user's data** is written whole or not at all (`orbiterm_base::paths::write_private`), and nothing of theirs is deleted
  without them asking. A changed file format still reads the old one.
- **Colours and sizes** come from the kit (`c`, `ca`, `em`, `scope`): themes and the text size setting must keep working.
- **`vendor/`** is GPUI with our patches. Change it only if there is no other way, mark it `ORBITERM:` and add a line to
  `vendor/PATCHES-ORBITERM.md`.
- Comments are short, plain English, and say only what the code can't.
- No test files unless somebody asks for them. Run the program and look.
- **An AI works on somebody's own computer:** try things with `ORBITERM_DATA_DIR` (and `HOME`, `CLAUDE_CONFIG_DIR`, `CODEX_HOME` when the
  logic writes there) in a scratch folder, never on `~/.claude`, `~/.codex`, `~/.gemini`, the installed app's data or its running chats.

## Before you say it is done

```sh
export PATH=/opt/homebrew/opt/rustup/bin:$PATH ZIG=/opt/homebrew/opt/zig@0.16/bin/zig
cargo check -p orbiterm --bins                                   # the Mac
cargo check -p orbiterm --bins --target x86_64-pc-windows-gnu    # Windows, from the Mac
```

Both without warnings. Then go through your own diff: is each piece in the layer it belongs to, does anything point upwards, is
something there twice, is a file too long now? If the architecture itself has to change, say so and change this file with it.
