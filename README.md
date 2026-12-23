# OpenTerm

OpenTerm is a native Rust/Hobel SSH client and terminal for Android and Linux. It brings a Termius-style mobile workspace without any cloud account, adds encrypted SSH/SFTP vault sync, decodes inline terminal images natively on the GPU (Kitty, Sixel, iTerm2), and integrates directly with Zellij 0.46+.

## Quick Start

```sh
# Preview phone UI with realistic demo data
cargo run -- --scene vault

# Preview active terminal with Zellij bar + inline image
cargo run -- --scene terminal

# Run workspace tests
just test

# Build Android APK (x86_64 emulator)
just apk-emu
```

## Features

- **Vault & Hosts**: One search field that filters hosts and turns `user@host:port` into a connection, nested groups whose login, terminal theme and Zellij setting their hosts follow, tags, pinned hosts, OS badges, **Find hosts** (scans the private networks of the device for SSH servers and adds what it finds), host chains (`ProxyJump` ID or string spec), a SOCKS5 proxy per host, agent forwarding on desktop, startup snippets, and per-host themes. Deleting a host or group can be undone.
- **Keychain**: Generate Ed25519 / ECDSA P-256 / P-384 keys, import OpenSSH/PEM key files via Android SAF or desktop picker, pick keys directly in the Host Editor, and verify SHA-256 `known_hosts` with MITM warnings (`Reject`, `Trust Once`, `Trust & Save`).
- **Terminal**: `alacritty_terminal` VT/xterm emulation rendered on Hobel's GPU grid with a bundled JetBrains Mono Nerd Font (box drawing and Powerline glyphs drawn cell-exact, CJK and emoji from the system), tap-for-keyboard, pinch to zoom, touch scrolling, long-press word selection with Copy/Paste, double-tap Tab, 12 built-in themes, scrollback search, a touch-sized extra-key bar you can rearrange (presets, custom macro keys, sticky ctrl/alt/shift), a floating joystick for arrow keys, keyboard add-on (function keys, snippets, history, theme switcher, Zellij controls), OSC 52/7/133, and automatic reconnect with capped exponential backoff (`1s` to `30s`) plus keepalive (`15s` interval, `TCP_NODELAY`) and resume checks.
- **Terminal Images**: Native Kitty Graphics Protocol (direct/chunked, RGB/RGBA/PNG/zlib), Sixel (`icy_sixel`), and iTerm2 OSC 1337 inline images rendered through cached zero-copy GPU pixel overlays that scroll into history and hide cleanly on alternate-screen apps (Zellij, vim, htop).
- **Zellij Integration**: Automatic detection, session picker, live `zellij events` JSONL stream (aborted cleanly on session switch/disconnect), touch-friendly session/tab/mode/pane overlay bar.
- **Files & Port Forwarding**: A file browser with one tab per host, a breadcrumb path, starred and recent folders, filter, sort by name, size or date and a hidden-files switch. Pick several rows to download, move, copy or delete them (deleting a folder says how much is inside first), change permissions, rename, and make folders. Upload files or whole folders from the picker or by drop; a name that is taken asks Replace, Keep both or Skip. Uploads and downloads stream through a queue with progress, speed, cancel and retry, and the folder shows uploads on their way as rows. Text files up to 2 MB open in an editor that refuses to overwrite a file somebody changed on the server meanwhile; larger text opens read-only, and pictures up to 16 MB are shown. Connections drop and come back once without losing your place. Plus Local (`-L`), Remote (`-R`), and Dynamic SOCKS5 (`-D`) tunnels.
- **Import, Export & SSH Sync**: **Import from a server** asks for a host and sign-in (password or key), connects through the normal host-key prompt, then finds `~/.ssh/config` (with `Include` files), `known_hosts`, private keys and OpenTerm vault bundles over SFTP. You tick what to bring over (keys and bundles are never imported silently), review the result, and can save the server as a host and as the vault sync target. Desktop builds can also read the local `~/.ssh`. Settings > Backup saves the vault as an encrypted `OTV1` file (`ChaCha20-Poly1305` + `scrypt`) and merges one back after a preview of what changes; Settings > Sync keeps one encrypted file on any SSH host you control in step across your devices.
- **Auto-Updater**: Same GitHub Releases strategy as OpenAudible (`furbyhaxx/openterm`). Debug builds only talk to loopback/emulator endpoints (`OPENTERM_UPDATE_API_URL`). Android opens the package installer only when you tap **Update**.

## Git Remotes

- `origin`: `https://git.viitrium.io/furbyhaxx/openterm.git`
- `public`: `https://github.com/furbyhaxx/openterm.git`
