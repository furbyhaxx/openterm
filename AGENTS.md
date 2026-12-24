# OpenTerm

Rust/Hobel SSH client and terminal for Android and Linux with Termius-style UI/UX, local encrypted vault, SSH/SFTP sync, native Kitty/Sixel/iTerm2 terminal images, and Zellij integration.

## Workspace Layout

- `crates/openterm-core`: Vault domain model, encrypted `OTV1` bundle (`ChaCha20-Poly1305` + `scrypt`), 3-way/LWW merge, OpenSSH config (with `Include`) and `known_hosts` parsers, import preview/apply (IdentityFile and ProxyJump linking), snippet templates, and terminal themes.
- `crates/openterm-zellij`: Zellij 0.46+ CLI/JSON/JSONL protocol parsers (`list-sessions`, `list-tabs`, `list-panes`, `events`), state reducer, and shell-quoted command builders.
- `crates/openterm-term`: `alacritty_terminal` VT/xterm wrapper, streaming escape demuxer (Kitty Graphics, Sixel, iTerm2 OSC 1337, OSC 7/52/133), bounded RGBA image store, and key/mouse/paste encoders.
- `crates/openterm-ssh`: `russh` + `russh-sftp` async engine (PTY, `ProxyJump`, SOCKS5 proxy, agent forwarding, keygen, SFTP browser (listing, preview/edit with change detection, streamed uploads and downloads, file operations), key deployment, port forwarding `-L`/`-R`/`-D`, Zellij exec/events, SSH vault sync, LAN discovery, remote import discovery of `~/.ssh` material).
- `crates/openterm-pty`: local shell on Linux.
- `src/`: Hobel app. `src/state/` = all state and actions, `src/views/` = screens, `src/terminal_view/` = the terminal grid (each with its own AGENTS.md), `src/storage.rs` = sealed vault on disk, `src/session_service*.rs` = keeps Android alive while work runs, `src/updater.rs` = GitHub Releases updater (`furbyhaxx/openterm`).
- `android/`, `AndroidManifest.xml`, `res/`: foreground service, permissions, icons.
- `docs/`: user guide, one page per question. Change what a user sees -> change the page that describes it.

## Development Artifacts

- `.project/` — development artifacts; never in `docs/`; committed. Load skill `dot-project` before writing, revising or deleting one. Only what currently applies or is planned stays; superseded artifacts are deleted with `Artifact-*` commit trailers, never archived. Do not read deleted artifacts from git history unless asked. Live claims: project-scope `tasks`. Never put drift/TODOs in AGENTS.md.

## Rules

- Product and UI contract: `.project/specs/0001-openterm-architecture.md`. Read it before adding a screen or a setting.
- Don't run `cargo fmt` on the tree: it is not rustfmt-formatted, a run rewrites every file. Match the lines around you.
- Demo and test data uses neutral names (`atlas`, `storage`, `10.0.0.x`), never real hosts of the owner: scenes end up in public pictures.
- Every screen state gets a scene in `src/state/demo.rs`; pictures: `--scene NAME --mobile phone --theme light --settle --snap out.png`.
- New version: bump `Cargo.toml` (workspace), `Hobel.toml` (`version`, `build_number`) and `AndroidManifest.xml` (`versionName`, `versionCode`) together. Build with `just apk-release` and `cargo build --release -p openterm`, then `strip` the Linux binary. Release assets: `openterm-arm64-v8a.apk`, `openterm-x86_64.apk`, `openterm-linux-x86_64`; the updater finds them by these names and reads `<sha256>  <asset>` lines from the notes. Open the notes with 320 characters of plain text: 0.2.1 and older show Markdown marks as they are typed.

## Checks

- `just check-artifacts`
- `just check-pins`
- `just audit`
- `just test`
- `just apk-emu` (x86_64 debug APK) / `just apk-release` (release APKs, one for arm64-v8a and one for x86_64)
