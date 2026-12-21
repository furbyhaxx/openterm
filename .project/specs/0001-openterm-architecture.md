---
document:
  type: "specification"
  id: "SPEC-0001"
  title: "OpenTerm Architecture and Product Contract"
  description: "Architecture, crate boundaries, Termius feature parity scope, terminal graphics protocols, Zellij integration, SSH sync, and open-audible updater strategy"
  status: "draft"
  revision: 1
  created_at: "2026-12-21T16:57:13+01:00"
  updated_at: "2026-12-21T16:57:13+01:00"
  created_by: "orchestrator"
  updated_by: "orchestrator"
  changelog:
    - revision: 1
      reason: "Initial architecture contract"
      changes: ["Defined crate layout, Termius parity scope, graphics protocols, Zellij integration, SSH sync, and GitHub Releases updater"]
---

# OpenTerm Architecture

## 1. Product Goal

OpenTerm is a native Rust/Hobel Android (and desktop Linux preview) SSH client and terminal inspired by the Termius 8.x mobile app:

- **Feature parity (offline/local, zero cloud account):**
  - Vault with Hosts, nested Groups, Tags, OS/icon metadata, search, Quick Connect (`ssh user@host -p port`), and LAN discovery.
  - Host editor: hostname, port, user, password/identity/key auth, host chains (`ProxyJump`), SOCKS5 proxy, agent forwarding, keepalive, startup snippet, environment variables, default SFTP path, terminal theme/font overrides, Zellij auto-attach policy.
  - Keychain: Identities (username + password + key), SSH key import/generation (Ed25519, ECDSA P-256/P-384, RSA, ML-DSA hybrid where supported), SSH certificates, known_hosts SHA-256 fingerprint store with TOFU / mismatch warning.
  - Multi-tab Connections screen tracking active SSH, SFTP, and Port Forwarding sessions.
  - Terminal screen: tabs + swipe/switch, GPU grid rendering, Termius-style extra-key bar, keyboard add-on (extra keyboard, snippets, shell history, appearance/theme, file upload paperclip), touch gestures (long-press arrow drag with 3 speed gears, double-tap Tab, pinch zoom, selection handles, copy/paste, three-finger paste, share-to-upload), OSC 52 clipboard, OSC 7 cwd, OSC 8 hyperlinks, OSC 133 shell marks, auth banners.
  - Multi-tab SFTP browser: directory listing, sorting, file preview, built-in text editor, upload/download via Android SAF, recursive copy/move/rename/delete/chmod, Transfers queue with progress/cancel/retry, one-tap jump between Terminal and SFTP.
  - Snippets: folders/tags, `{{variable}}` templates, run in active session or multiple hosts, startup snippets.
  - Port Forwarding: Local (`-L`), Remote (`-R`), Dynamic SOCKS5 (`-D`) rules tied to hosts with live status and byte counters.
  - Session Logs: per-host rolling capture, save/bookmark selected logs, comments, search/export.
  - Local terminal fallback (on desktop via PTY; on Android restricted to app sandbox shell when available).
  - Settings: Appearance (theme, Material You option, terminal color schemes, font size, cursor style, ligatures), Terminal & Gestures (bell/haptic, scrollback, arrow-key gesture speed, volume buttons, OSC 52 policy), Security (biometric lock, encrypted vault passphrase, clipboard sensitivity), Updates (open-audible strategy).
  - Import, Export, and SSH Sync (replacing Termius cloud):
    - Import `~/.ssh/config` (with `Include`, `Host`, `HostName`, `User`, `Port`, `IdentityFile`, `ProxyJump`, `ForwardAgent`, `ServerAliveInterval`, `LocalForward`, `RemoteForward`, `DynamicForward`).
    - Export/Import portable encrypted OpenTerm vault bundle (`.openterm.enc`, ChaCha20-Poly1305 + scrypt) or plaintext JSON when explicitly chosen.
    - SSH Sync: push/pull/3-way merge the encrypted vault bundle over SFTP to any user-configured SSH host & path (e.g. `~/.config/openterm/vault.openterm.enc`), with conflict preview and automatic backup.

- **Native Terminal Images:**
  - Kitty Graphics Protocol (`ESC _ G ... ESC \`): direct and chunked transmission, PNG/RGB/RGBA/zlib payloads, virtual/direct placements, z-index (below/above text), delete commands, cursor advancement.
  - Sixel (`ESC P ... q ... ESC \`): decoded via `icy_sixel`.
  - iTerm2 Inline Images (`ESC ] 1337 ; File=...`): base64 PNG/JPEG/GIF/WebP/BMP with `inline=1`, width/height cell/px/% hints, `preserveAspectRatio`.
  - Bounded RGBA cache (max entry count and max decoded pixel bytes) uploaded as `hobel::pixels::Pixels` overlays aligned to terminal cell coordinates and scrolling with scrollback.

- **Native Zellij Integration (0.46+):**
  - Per-host Zellij mode: `Off`, `Detect`, `AutoAttach { session }`, `PromptPicker`.
  - Session picker sheet populated via `zellij list-sessions -n`.
  - Remote event listener (`zellij events`) parsing structured JSONL events (`initial_state`, `tab_created`, `tab_closed`, `tab_renamed`, `tab_focused`, `pane_opened`, `pane_closed`, `pane_focused`, `pane_renamed`, `mode_changed`) over a dedicated SSH exec channel.
  - Touch-friendly Zellij overlay bar above the extra-key bar: session chip, scrollable tab chips (tap to switch, `+` new tab, long-press rename/close), active mode pill (`NORMAL`/`LOCKED`/`PANE`/`TAB`/`RESIZE`/`MOVE`/`SEARCH`/`SESSION`), quick pane buttons (split right/down, float, fullscreen, zoom, detach), and resize sync.
  - Works over raw SSH PTY without requiring server-side custom plugins.

## 2. Crate Boundaries

| Crate | Purpose |
|---|---|
| `crates/openterm-core` | Pure domain model, encrypted vault (`ChaCha20-Poly1305` + `scrypt`), `~/.ssh/config` parser, import/export, 3-way vault merge, snippet template engine, themes, known_hosts parsing |
| `crates/openterm-zellij` | Pure Zellij protocol parsers (`list-sessions`, `list-tabs --json`, `list-panes --json`, `events` JSONL), command builders, mode/state model |
| `crates/openterm-term` | `alacritty_terminal`-backed VT/xterm engine + zero-copy escape demuxer (Kitty/Sixel/iTerm2, OSC 7/8/52/133), bounded RGBA image store, selection, search, input encoder (keys, chords, mouse SGR 1006, bracketed paste) |
| `crates/openterm-ssh` | `russh` + `russh-sftp` async engine on Tokio: connections, `ProxyJump`, SOCKS5, auth (key, cert, password, keyboard-interactive), keygen, agent forwarding, SFTP + transfer queue, port forwarding (`-L`/`-R`/`-D`), Zellij exec/events channels, SSH vault sync, LAN scanner |
| `.` (`openterm`) | Hobel app: `android_main!`, Termius-inspired adaptive UI (phone bottom bar / tablet top tabs / foldable), GPU terminal view with image overlays & gestures, Keystore/SAF bridges, GitHub Releases auto-updater |

## 3. Git Remotes and Auto-Updater Strategy

Matching `open-audible`:
- `origin`: `https://git.viitrium.io/furbyhaxx/openterm.git`
- `public`: `https://github.com/furbyhaxx/openterm.git`
- Auto-updater (`src/updater.rs` + `src/updater/endpoint.rs`):
  - Release builds query `https://api.github.com/repos/furbyhaxx/openterm/releases/latest`.
  - Debug builds never contact GitHub; they require `OPENTERM_UPDATE_API_URL` or `update-endpoint.txt` pointing to loopback / `10.0.2.2`.
  - Exact-ABI APK selection on Android (`arm64-v8a.apk`, `x86_64.apk`, or `universal`), SHA-256 verification, ZIP/ELF magic check, persisted `staged.json`.
  - Android opens `hobel::android::install_apk` only when the user taps **Update**; never installs on close. Desktop supports atomic swap on close or manual apply.

## 4. Security and Verification

- Passwords, private keys, and vault passphrases use `zeroize` and stay out of logs.
- On Android, vault master key and secrets use `hobel::credentials::Credentials::system()` (Android Keystore AES-256-GCM) off the UI thread.
- Host keys verify against `known_hosts` with SHA-256 fingerprints; changed keys hard-block pending explicit user confirmation.
- Verification uses workspace unit tests, `hobel check --pins-only`, `hobel audit --strict`, headless desktop/mobile snapshots (`--snap`), and real Android emulator APK testing (including live SSH to configured test hosts with inline images and Zellij).
