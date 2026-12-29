# Orbiterm

- `rust/`: the one program for the Mac and Windows, in Rust. **Read `rust/AGENTS.md` before you change anything there**: it has
  the architecture (which layer a piece of code belongs to) and the rules every change follows.
- `mac/` (Swift) and `windows/` (Electron): the apps it replaces. Their texts, themes, pictures and sounds in
  `mac/Resources/web` are used by all three.
- `CHANGELOG.md`: what changed for the users, newest first.
