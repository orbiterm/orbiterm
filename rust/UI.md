# Drawing Orbiterm's screens

Read `PORTING.md` first: its rules hold here too. The screens are drawn with GPUI (`vendor/gpui-pre`), without web pages.

## Where things are
- `crates/orbiterm-ui` is the shared kit. `use orbiterm_ui::{self as ui, c, ca, em, …}`.
  - `c("accent")`, `ca("accent", 0.2)`: the theme's colours by the names the pages' CSS uses (`--accent`, `--txt2`, `--dim`,
    `--panel`, `--line` = `ui::line()`, `--line-soft` = `ui::hair()`, `--red`, `--hue3`…). Never a colour of your own.
  - `em(n)`: sizes, 1 = the app's text. Use it for everything that should grow with the text setting; `px` for hairlines.
  - `icon`, `icon_button`, `icon_main`, `tip`, `kbd`, `one_line`, `panel`, `field`; `icons::*` (add yours at the end of
    `icons.rs`, 16×16, one stroke width, black).
  - `controls`: `button(id, label, Look::{Plain, Main, Danger, Quiet})`, `off`, `switch`, `segments`, `Select`, `row`
    (title and hint at the left, control at the right), `heading`, `pill`, `meter`, `avatar`, `empty`, `column`, `card`.
  - `ask`: `ask`, `confirm`, `say` (questions); `layer`: `sheet(view)`, `close_sheet`, `frame`, `toast`, `toast_error`;
    `menu`: right-click menus; `chart`; `fmt`: numbers, money, times and dates in the app's language; `pictures`.
  - `hub::Hub::global(cx)`: the engine's state, the chats list, the live log. Subscribe to `HubEvent`.
  - `online::Online::global(cx)`: the server's line: `state` (link, name, tag, XP…), `OnlineEvent::Live(json)`; `online::ask(cx, |client| …)`
    runs a call on a thread and gives a `Task` with its answer.
  - `pages`: a screen is an entity that implements `Render`, `Focusable` and `Page`. `pages::show(key, window, cx, make)`
    opens it as a tab or brings its tab forward. `pages::frame(cx)` asks the main window: open a chat, a terminal, a file.
- Text fields: `gpui_base::input::{Input, InputState, InputEvent}` (one line, or `.multi_line`), see `chats.rs`.
- A screen is a crate of its own, `crates/orbiterm-ui-<area>`, that depends on `orbiterm-ui` and on the logic crate of its
  area. It exports `pub fn open(window, cx)` for each of its pages and `pub fn init(cx)` if it needs one. The app crate
  (`crates/orbiterm`) puts it into the bar of icons (`activity.rs`), the menus and the keys: list in your report what has
  to be added there. Don't edit the app crate, nor another area's.
- Missing something in the kit that others need too? Add it to `orbiterm-ui` (small, general, in the same style) and say so.
  Only add; don't change what is there: others are building on it at the same time.

## How it has to be
- The page of today's app is the specification: read its HTML, CSS and JS (`mac/Resources/web`) and the Swift behind it, and
  draw the same screen: the same parts, order, texts, sizes, colours, states (loading, empty, error, offline, signed out),
  menus, keys and confirmations. Where today's screen differs between Mac and Windows, keep the difference.
- Every text by its key: `t("area.key")`, `tp("area.key", &[("name", &value)])`. English and Turkish are there already.
- Nothing blocks the window: files, git and the network go through `cx.background_spawn(…)`, then `this.update(cx, …)`.
- Nothing runs while it isn't seen: no timer, no polling, no animation in a page that isn't in front. A page that is closed is
  gone: no strong reference to it in a task, a global or a subscription.
- Long lists are `uniform_list` or `list` (virtual); what isn't on the screen isn't built. No clone of a long list in `render`.
- Movement: only where today's app has it and it tells something; short (120–250 ms, ease-out); never one that runs without end.
- Every button has a name for VoiceOver (`aria_label`, the kit's controls do it) and can be reached and pressed with the keyboard.
- GPUI: an element takes one `.hover(…)`, a second one panics. `.tooltip`, `.on_click`, `overflow_y_scroll` need `.id(…)`; ids
  are unique among siblings. `overflow_hidden` with `min_w_0` for text that is cut. Wrap overlays in `deferred(…)`.

## Looking at it
Never open a window: the user works on this Mac. Draw offscreen, as `crates/orbiterm/examples/shot.rs` does: a window with
`show: false, focus: false` in an application with `ActivationPolicy::Prohibited`, then `render_to_image()`. Write yours as
`examples/shot.rs` in your crate, with made-up data and `ORBITERM_DATA_DIR` in the scratchpad (add `HOME` when the logic
writes elsewhere). `init` for such a program: `gpui_base::init(cx)`, `orbiterm_term::settings::load_fonts(cx)`,
`orbiterm_ui::init(cx)`, `Hub::init(true, cx)` when you need the engine. Look at each picture yourself (the Read tool shows it) beside
the CSS, in at least two themes and both languages, at 1240×780 and at 1720×1000. Click through what matters with
`window.dispatch_event`/`simulate_click`-like events or by calling the handlers, and look again.
Copy the built program into the scratchpad before running it, and end it after 60 s at most.

## Working beside the others
- Several agents build in this workspace at once and the user is working on the same Mac: `export CARGO_BUILD_JOBS=4` and
  start cargo with `nice -n 15`. Build only your own crate (`-p`), never the whole workspace. When another crate is broken for a
  moment by its author's half edit, wait a minute and try again; don't repair it.
- A folder in `crates/` without a `Cargo.toml` or a `src/lib.rs` stops every build here: a new crate gets both in the same step, before anything else. Take dependencies from the workspace (`x.workspace = true`).
- The logic crates are being reviewed right now: read the current source of a function before you call it, and check again at
  the end. If the logic you need is missing or wrong, say it in the report; don't write a second copy of it.
- No network git (`fetch`, `push`, `pull`, `clone`, `ls-remote` against https), no `gh`, no `/usr/bin/security`: each opens a
  password window on the user's screen.
- `python3 -I` for scripted edits, never perl or sed on text that isn't plain ASCII.
- The report at the end: what is drawn and works (and how you saw it), what is missing against today's screen, what the app
  crate has to add (functions, keys, events), what you added to the kit, missing text keys. Short, no code.
