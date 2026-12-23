---
document:
  type: "specification"
  id: "SPEC-0001"
  title: "OpenTerm Architecture and Product Contract"
  description: "What OpenTerm is, crate boundaries, behaviour that must hold, the UI contract, storage, sync and updates"
  status: "published"
  revision: 2
  created_at: "2026-12-21T16:57:13+01:00"
  updated_at: "2026-12-23T21:16:19+01:00"
  created_by: "orchestrator"
  updated_by: "orchestrator"
  changelog:
    - revision: 2
      reason: "v0.2.0: the contract now describes the shipped product"
      changes: ["UI contract added", "Behaviour rules for sending, reconnecting, deleting and locking", "Local storage sealed with a device key", "Android background service", "Scope matches what is built"]
---

# OpenTerm Architecture

## 1. Product

SSH client and terminal for Android (phone, tablet) and Linux desktop with the structure of the Termius mobile app. Everything is local: no account, no server side. Devices share one encrypted file on an SSH host of the user.

What each feature does for the user is described in `docs/`; this file holds what must stay true underneath.

In scope: hosts with nested groups, tags and inherited defaults; quick connect; LAN discovery; keychain (keys, logins, known hosts, key deployment); terminal with search, links, inline images and Zellij control; SFTP browser with transfers and editing; snippets; port forwards (`-L`, `-R`, `-D`); session logs; import from `~/.ssh`; sync, backup; app lock; self-update; local shell on Linux.

Not built: Mosh, Telnet, serial, SSH certificates, teams, a cloud service.

## 2. Crates

| Crate | Purpose |
|---|---|
| `crates/openterm-core` | Domain model, vault encryption, merge, `~/.ssh` parsing, snippets, themes. No I/O |
| `crates/openterm-term` | Terminal emulation on `alacritty_terminal`, image protocols, input encoding. No I/O |
| `crates/openterm-zellij` | Zellij 0.46+ parsers, state and scripts. No I/O |
| `crates/openterm-ssh` | `russh` and `russh-sftp` on Tokio: sessions, files, forwards, sync, discovery |
| `crates/openterm-pty` | Local shell on Linux |
| `.` (`openterm`) | The Hobel app |

Libraries know nothing of the app. The app talks to a session only through `SshCommand` and `SshEvent`.

## 3. Behaviour that must hold

- **Nothing typed blind.** Input goes only to a connected session. While it is down, keys are dropped and the user sees why. Nothing is queued into the next shell.
- **A send has one target.** A snippet, a shared text or a confirmed paste is bound to the session the user picked. If that is gone, nothing is sent.
- **Pastes of several lines are shown first.**
- **Reading stays put.** Scrolled up, the view stays on its lines while output arrives.
- **Reconnect** tries 8 times with growing pauses, with the app in front or in the background, and never after the user disconnected.
- **Local deletes can be undone, remote ones ask first.** So does everything that ends a running program.
- **Uploads** appear in the folder at once, go to a temporary name and are renamed when complete. A taken name is asked about. A file changed on the server meanwhile is never overwritten silently.
- **Host keys** are checked against the vault. A changed key blocks until the user decides.
- **Typed text is not lost.** Leaving an editor with changes asks.

## 4. UI contract

- Structure: phone has three bottom tabs (Vaults, Connections, Settings). Wide windows have terminals as tabs on top and sections in a rail. Editors and details are full pages, not dialogs.
- Depth comes from surface steps (`bg` < `surface` < `surface_elevated` < `surface_pressed`). Borders only on text fields and selected choices. Colours only from the palette; dark and light both work.
- Type: page title 24/700, section title 13/600 muted, row title 15/600, row detail 13/400 muted, caption 12/400. Monospace only for addresses, fingerprints, commands and paths.
- One fact per row. State is glyph, colour and word together. One main action per screen.
- Touch targets are at least 44 by 44. Every action works by touch, by mouse with a hover state, and by keyboard with visible focus.
- A known set of values is a searchable picker. Row menus open by long press, right click and a visible button.
- Notices disappear by themselves. Errors say what failed and what to do.
- Wording: plain English, sentence case, no jargon beyond SSH's own.
- Icons from `hobel_icons`. No emojis.

## 5. Storage and security

- Local vault `vault.otv`, its previous save and the session logs are sealed with a random device key (ChaCha20-Poly1305). The key lives in Android's key store or the Linux Secret Service, else in a file only the user can read. A vault that cannot be read is never overwritten without asking.
- Sync file and backups are `OTV1` bundles: scrypt and ChaCha20-Poly1305 with a passphrase of the user. The passphrase is kept on the device, sealed with the device key.
- Merge: later change wins, deletes travel as tombstones. Settings and logs never leave the device.
- App lock (Android) covers the whole app after the chosen time away, measured on the wall clock; sessions keep running.
- Copied secrets are marked sensitive and cleared after 30 seconds. Programs on a server may write the clipboard, not read it, unless the user allows it.

## 6. Android

- Sessions, forwards and transfers hold a foreground service with a notification and **Disconnect all**. A connection waiting for its next try counts as work.
- Links `ssh://`, `sftp://` and shared text, pictures and files are accepted, and always confirmed before anything connects or is sent.

## 7. Updates

- Release builds ask GitHub Releases of `furbyhaxx/openterm`. Debug builds only talk to loopback (`OPENTERM_UPDATE_API_URL`).
- The asset must match the platform and its SHA-256 from the notes or the API. Android installs only after a tap. Linux swaps the binary when the app closes.

## 8. Verification

Unit tests per crate, headless UI tests with Hobel's `TestApp`, live SSH tests against a throwaway `sshd`, pictures of every scene, and a pass on an Android emulator for phone and tablet before a release.
