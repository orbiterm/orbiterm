<p align="center">
  <img src="https://raw.githubusercontent.com/orbiterm/orbiterm-releases/main/assets/icon.png" width="140" alt="Orbiterm">
</p>

<h1 align="center">Orbiterm</h1>

<p align="center">
  A HUD for running many AI coding sessions (Claude Code, the Codex CLI, the Antigravity CLI) on a Mac or on Windows: every session on a
  live orbit map, each chat in its own window that keeps running in the background, terminals as flying cars, and
  friends with messages and levels.
</p>

<p align="center">
  <a href="https://orbiterm.dev/"><b>orbiterm.dev</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/orbiterm/orbiterm-releases/releases/latest/download/Orbiterm.dmg"><b>⬇&nbsp; Download for macOS</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/orbiterm/orbiterm-releases/releases/download/windows/Orbiterm-Setup.exe"><b>⬇&nbsp; Download for Windows</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/orbiterm/orbiterm-releases">Install notes and screenshots</a>
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/orbiterm/orbiterm-releases/main/assets/preview.gif" width="900" alt="Claude Code sessions orbiting live, with their subagents, tool calls, files, web research and spend">
</p>

## What it does

- **Every Claude Code session on one screen.** Busy, waiting for you and asking for approval each have their colour;
  subagents, tool calls, the files they touch, web research, tokens and spend (at API list prices) update live.
- **Codex and Antigravity too.** Their command-line tools (`codex` and the `agy` Antigravity CLI) run in a terminal;
  Codex Desktop's tasks and the Antigravity IDE's sessions aren't supported yet. Their sessions are planets of their
  own, read from their own logs: working, waiting for your approval or your turn, what you asked and the command they
  run; Antigravity's subagents show as workers, as Claude's do. Gemini, OpenCode, Aider, Cursor's agent, Copilot and
  other AI coding tools in a terminal are planets too.
- **Each chat in its own window.** Closing the window only hides it; the chat keeps running. On the Mac, chats end when
  you quit the app, and after an update's restart or a crash their windows come back and Claude, Codex or Antigravity
  picks up the same conversation. On Windows they run in a session host apart from the app, so they keep working after
  you quit and come back at the next launch.
- **Usage limits** across the top: what's left of each AI's 5-hour and weekly limit, a column for Claude, Codex and
  each group of Antigravity models, and when it fills again. Claude's are your account's, so use on claude.ai counts
  too; they come from Claude Code's status line, which Orbiterm points at a small script (a status line you had still
  runs).
- **Terminals** for dev servers and tests fly around the orbit as cars and park when they're idle.
- **Source Control** as in VS Code, for every repo your sessions work in: changes, commit, the history graph and diffs.
- **Themes**: twelve colour themes (Dracula, Tokyo Night, Catppuccin, Nord…) for the whole app, terminals included.
- **Friends**: add people by `name#tag`, message them, see who's online.
- **Levels**: the time you actively work earns XP, ranks go from Academy Student to Kage, and a leaderboard shows the
  week.

macOS 13 or later, Apple Silicon and Intel; Windows 10 or 11, 64-bit (the Windows app is in [`windows/`](windows/)).
Works with Claude Code, Codex's CLI and the Antigravity CLI; not affiliated with Anthropic, OpenAI or Google.

## Privacy

The full Privacy Notice and the Terms of Use are at https://orbiterm.dev/privacy/ and https://orbiterm.dev/terms/ (Turkish: https://orbiterm.dev/tr/gizlilik/ and https://orbiterm.dev/tr/kosullar/). In short:

- The dashboard reads Claude Code's own files on your computer (`~/.claude`: the session list and transcripts; on Windows
  `%USERPROFILE%\.claude`, its session list in `%USERPROFILE%\.claude\sessions`), and Codex's
  and Antigravity's own logs (`~/.codex/sessions`, `~/.gemini/antigravity-cli`), read only.
  None of it leaves your computer: no prompts, no code, no transcripts, no file names. The one exception is your token
  counts, for the Tokens leaderboard: for each day, AI tool, model (its name as the tool records it, a custom one's
  too) and effort level, the input, output, cache-read, cache-write and reasoning tokens and how many replies, never
  what was in them. They're sent at most every five minutes with a random ID for this computer's counts, and the
  first time the app also sends the past days the AI tools still have on record.
  Turn off "Share my token counts for the Tokens board" in Settings · Privacy and none are sent at all, past days
  included; what was already sent stays on the board. Turned back on, only the days after that day are sent: the
  days it was off, the day it's turned back on and anything not sent before stay on your computer. To keep your name
  off that board, turn off "Show my name on the Tokens board" (you then show as Anonymous; your total still counts).
- The app talks to its server only for the social parts, feedback and updates: your hacker name and tag, the app and
  macOS version, whether you're working each minute (for XP) and your time zone, your friends, requests, messages and
  status, the notes you share, the leaderboard, your token counts (above, unless you turn them off), and the feedback you send (kept with
  your name#tag and the time, no e-mail).
- Your Mac is known to the server by a salted hash of its hardware UUID (never the UUID itself) and a random token
  kept on the Mac.
- On Windows the same goes for your PC: Claude Code's files are in `%USERPROFILE%\.claude`, the server gets the
  Windows version, and the PC is known by a salted hash of Windows' MachineGuid.
- Messages are stored on the server so they reach your friends; they aren't end-to-end encrypted.
- Notes stay on your computer, encrypted, unless you share one. A shared note is stored on the server so the friends you invite can edit it with you: encrypted at rest like messages (the server can read it; it isn't end-to-end encrypted), sent only to those friends, and deleted from the server when the owner stops sharing it or deletes it. A shared note shows on every Mac of your account (Windows later); your other notes don't.
- Settings can hide your active time from friends and your name on the leaderboard and the Tokens board, keep which
  AI and model you use from friends, and stop sending your token counts.
- Once you sign in (GitHub or e-mail) you have a public page at `orbiterm.dev/u/<name>/<tag>`: your level, rank and XP,
  leaderboard places, a year of daily active time and your flame, the AI tools and models you use with their token
  counts, your badges, your links, and your GitHub calendar if you turned it on. It's on by default, except for accounts
  already Anonymous on the leaderboard. The part that shows when you work (hours of the day, days of the week) is off
  until you turn it on. Each part has its own switch in Settings · Privacy, under "your profile". The page asks search
  engines not to index it and never shows your e-mail, friends, messages or whether you're online.
- Discord presence (on unless Settings · DISCORD turns it off) tells the Discord app on your computer how many
  sessions run and the AI tools at work, for your Discord profile, with your level; the project folders' names and
  today's active time each have their own switch. Never prompts, code or file names.
- No analytics or tracking libraries. Updates come from this project's GitHub releases; on the Mac they're signed and
  the app checks the signature before installing, on Windows (not code-signed yet) it checks each download against
  the checksum published with it.

## How it works

- `mac/` is the Mac app: Swift (SwiftPM), AppKit and [SwiftTerm](https://github.com/migueldeicaza/SwiftTerm). Every
  chat and terminal runs in a pty the app opens itself (`PtySession.swift`) and ends with the app. The open sessions are
  kept in a file, so after an update's restart or a crash each one starts again and its AI resumes (`claude --resume`,
  `codex resume`, `agy --conversation`). `/usr/bin/screen` is only used for sessions an older build left running,
  until they end.
- `windows/` is the Windows app (Electron). Its chats and terminals run in pseudo consoles (ConPTY) inside a session
  host (`windows/src/host.cs`) that keeps going when the app quits, restarts or updates.
- The dashboard is a web page in a `WKWebView` (`mac/Resources/web`); the app feeds it and answers its requests. The
  orbit map is three.js (`mac/orbit`, built into `mac/Resources/web/orbit.js`).
- Source Control looks like VS Code because it's made from it: `mac/tools/vscode-assets.py` takes VS Code's icon font,
  its syntax highlighter and grammars, and the user's colour and file icon themes from the VS Code on the Mac into
  `mac/Resources/web` (their licences are kept with them).
- Themes: `mac/Resources/web/themes/themes.json` holds each theme's terminal palette and accent, and
  `mac/Sources/AtalayTerminal/Themes.swift` makes every colour of the app from them: the page's CSS variables
  (`style.css`), the terminals' and the native views'. The orbit map keeps the default theme's colours. A theme can
  also follow what the app is doing in its own CSS, and bring its own sounds and terminal cursor
  ([docs/theme-hooks.md](docs/theme-hooks.md)).
- The server behind friends, messages and levels (Fastify and Postgres) is hosted and isn't part of this repository.

## Build from source

Needs Xcode or the Command Line Tools (Swift 5.9+).

```sh
cd mac
./build-app.sh --open      # builds "build/Orbiterm.app" and opens it
```

A build from source has everything that runs on your Mac. Friends, messages and levels need the released app: its
calls to the server are signed with a key that isn't in this repository.

After a change to the orbit map:

```sh
cd mac/orbit
npm install
npm run build              # → mac/Resources/web/orbit.js
```

## License

Proprietary, all rights reserved by Atalay Karahan. See [LICENSE](LICENSE). You can read the code here, but you may
not copy, change, distribute or sell it, or use it in another product, without written permission. Not open source.
