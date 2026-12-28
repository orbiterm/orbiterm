# Orbiterm's own patches

On top of `PATCHES-HERDR.md`. Each is marked `ORBITERM:` in the code.

| Crate | What | Why | Delete when |
| --- | --- | --- | --- |
| `gpui-pre-macos` | `ask_before_quitting(fn() -> bool)`, asked in `applicationShouldTerminate:` | The Dock's Quit and a logout ask about running terminals, as ⌘Q does; without it they end at once. | GPUI has a hook that can keep the app open. |
