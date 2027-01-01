# Drawing Orbiterm's screens

Read `AGENTS.md` first: its rules hold here too. The screens are drawn with GPUI (`vendor/gpui-pre`), without web pages.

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
    `menu`: `Menu::open`; `chart`; `fmt`: numbers, money, times and dates in the app's language; `pictures`.
  - Menus and questions come in two kinds, and the old app says which one a place has: its pages' own are drawn (`Menu::open`,
    `ask::ask`…), the system's are the system's (`Menu::system`, `Menu::mac_system` where only the Mac has one,
    `ask::system(Look::…).ask`…). A run with `ORBITERM_HIDDEN` draws all of them.
  - `hub::Hub::global(cx)`: the engine's state, the chats list, the live log. Subscribe to `HubEvent`.
  - `online::Online::global(cx)`: the server's line: `state` (link, name, tag, XP…), `OnlineEvent::Live(json)`; `online::ask(cx, |client| …)`
    runs a call on a thread and gives a `Task` with its answer.
  - `pages`: a screen is an entity that implements `Render`, `Focusable` and `Page`. `pages::show(key, window, cx, make)`
    opens it as a tab or brings its tab forward. `pages::frame(cx)` asks the main window: open a chat, a terminal, a file.
- Text fields: `gpui_base::input::{Input, InputState, InputEvent}` (one line, or `.multi_line`), see `chats.rs`.
- A screen is a crate of its own, `crates/orbiterm-ui-<area>`, that depends on `orbiterm-ui` and on the logic crate of its
  area. It exports `pub fn open(window, cx)` for each of its pages and `pub fn init(cx)` if it needs one. The app crate
  (`crates/orbiterm`) puts it into the bar of icons (`activity.rs`), the menus and the keys.
- Missing something in the kit that others need too? Add it to `orbiterm-ui`: small, general, in the same style.

## How it has to be
- As long as the Swift and the Electron app are the ones people use, their page is the specification: read its HTML, CSS and JS (`mac/Resources/web`) and the Swift behind it, and
  draw the same screen: the same parts, order, texts, sizes, colours, states (loading, empty, error, offline, signed out),
  menus, keys and confirmations. Where today's screen differs between Mac and Windows, keep the difference.
- Shadows take main's css numbers as they are: `.shadow(vec![BoxShadow { … }])` is `box-shadow` (blur, spread, inset; nothing
  shows inside the box), `ui::glow::glow` is `text-shadow`. The last one lies on top, in css the first. A css `filter:
  drop-shadow` blurs twice as wide: write twice its number.
- No text can be selected with the mouse unless its element says `.text_selectable(true)`. Say it only for what somebody would copy
  (what people wrote, errors, links, codes, versions), never for labels, headers, lists and buttons.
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
Look at what you drew before you say it is done: the ordinary, the empty and the failed state, two themes, both languages, a small
and a large window, 125 % text.

- By hand: `cargo run -p orbiterm`, a trial with its own data beside the installed app.
- Without a window (an AI does it this way, somebody is working on that computer): a throwaway program in
  `crates/orbiterm/examples/`, never committed. `ActivationPolicy::Prohibited`, a window with `show: false, focus: false`,
  `ORBITERM_HIDDEN=1`, `ORBITERM_DATA_DIR` in a folder of its own, made-up data, then `window.render_to_image()`. For such a program:
  `orbiterm_app::init(true, cx)`. Clicks and keys go in as events of the window.
- Beside the old page: on the Mac it was drawn by WebKit, on Windows by Chromium; they put text up to a pixel apart. Line heights and
  baselines here follow the one of the system (`vendor/PATCHES-ORBITERM.md`).
