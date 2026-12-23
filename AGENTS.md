# OpenTerm

Rust/Hobel SSH client and terminal for Android and Linux with Termius-style UI/UX, local encrypted vault, SSH/SFTP sync, native Kitty/Sixel/iTerm2 terminal images, and Zellij integration.

## Workspace Layout

- `crates/openterm-core`: Vault domain model, encrypted `OTV1` bundle (`ChaCha20-Poly1305` + `scrypt`), 3-way/LWW merge, OpenSSH config (with `Include`) and `known_hosts` parsers, import preview/apply (IdentityFile and ProxyJump linking), snippet templates, and terminal themes.
- `crates/openterm-zellij`: Zellij 0.46+ CLI/JSON/JSONL protocol parsers (`list-sessions`, `list-tabs`, `list-panes`, `events`), state reducer, and shell-quoted command builders.
- `crates/openterm-term`: `alacritty_terminal` VT/xterm wrapper, streaming escape demuxer (Kitty Graphics, Sixel, iTerm2 OSC 1337, OSC 7/52/133), bounded RGBA image store, and key/mouse/paste encoders.
- `crates/openterm-ssh`: `russh` + `russh-sftp` async engine (PTY, `ProxyJump`, SOCKS5 proxy, agent forwarding, keygen, SFTP browser (listing, preview/edit with change detection, streamed uploads and downloads, file operations), key deployment, port forwarding `-L`/`-R`/`-D`, Zellij exec/events, SSH vault sync, LAN discovery, remote import discovery of `~/.ssh` material).
- `src/`: Hobel app, Termius-inspired adaptive UI (phone bottom bar / tablet top tabs), GPU terminal grid + zero-copy `El::pixels` image overlays, and GitHub Releases auto-updater (`furbyhaxx/openterm`).

## Development Artifacts

- `.project/` — development artifacts; never in `docs/`; committed. Load skill `dot-project` before writing, revising or deleting one. Only what currently applies or is planned stays; superseded artifacts are deleted with `Artifact-*` commit trailers, never archived. Do not read deleted artifacts from git history unless asked. Live claims: project-scope `tasks`. Never put drift/TODOs in AGENTS.md.

## Checks

- `just check-artifacts`
- `just check-pins`
- `just audit`
- `just test`
- `just apk-emu` (x86_64 debug APK) / `just apk-release` (arm64-v8a + x86_64 release APK)
