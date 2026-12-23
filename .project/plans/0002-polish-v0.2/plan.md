---
document:
  type: "plan"
  id: "PLAN-0002"
  title: "OpenTerm v0.2.0 polish pass"
  description: "Shared UI foundation plus feature slices that turn the MVP into a daily-driver SSH client, and the release checklist for v0.2.0"
  status: "published"
  revision: 1
  created_at: "2026-12-23T18:04:37+01:00"
  updated_at: "2026-12-23T18:04:37+01:00"
  created_by: "orchestrator"
  updated_by: "orchestrator"
  changelog:
    - revision: 1
      reason: "Initial plan after live audit and divergent ideation"
      changes: ["UI contract", "Slices S0-S7", "Verification and release"]
---

# PLAN-0002: v0.2.0 polish pass

Outcome: every screen looks finished on phone, tablet and Linux desktop, nothing in the UI is fake or a dead end, sessions survive a pocketed phone, secrets are encrypted at rest, and destructive taps can be undone or are confirmed.

## Ideas taken from divergence

- **No replay after reconnect.** Input only goes to a connected transport. Keys typed while a session is down are dropped and the user sees why. Nothing is queued into the next shell.
- **Destination-bound sends.** A snippet, shared text or confirmed paste is bound to one session id when the user picks it. If that session is gone, nothing is sent.
- **Reading mode.** Scrolling up freezes the view on its lines while output keeps arriving. A pill shows "N new lines" and jumps back to the live end.
- **Links are targets.** OSC 8 links and plain URLs in output open or copy with one tap (touch) or Ctrl+click (pointer).
- **Transfers live in the folder.** An upload shows up at once as a pending row in the target folder with progress and Cancel. It is written to a temporary name and renamed when complete.
- **Undo local, confirm remote.** Vault deletes are immediate with an Undo toast. Remote deletes, key deletes and killing remote sessions ask first.
- **Toasts expire.** No notice stays until dismissed.

Rejected: biometric-bound vault keys that break sync, tombstone replay for remote operations, notification buttons that send commands to a locked phone, adaptive SSH window control.

## UI contract

- Palette: `crate::theme::Palette` only. No hex literals in views (terminal theme colours excepted). Dark and light must both work.
- Depth by surface steps (`bg` < `surface` < `surface_elevated` < `surface_pressed`). Borders only on text fields and selected choices.
- Icons: `hobel_icons` (Lucide) through `ui::icon_el`. No text glyphs as icons, no emojis.
- Type scale: page title 24/700, section title 13/600 muted, row title 15/600, row detail 13/400 muted, caption 12/400. Mono only for addresses, fingerprints, commands, paths.
- Touch targets are at least 44x44. One primary action per screen.
- One fact per row. State is glyph + colour + word.
- Phone: list screens are full width rows in grouped surfaces. Editors and details are full-screen pages with a back arrow and Save in the top bar. Tablet and desktop: the same page renders in the content pane, max width 720, centred.
- Known value sets use `Picker`. Row menus use `ActionSheet` (opened by long press / right click and by a visible "more" button). Confirmation uses `Confirm`. Never build your own modal.
- Everything has a `.key(..)`, a `.label(..)`, a hover and a pressed state. Keyboard focus is visible.
- Copy is plain English, sentence case, says what happens. Errors say what failed and what to do.

## Slices

| Slice | Owner files | Outcome |
|---|---|---|
| S0 foundation | `src/lib.rs`, `src/state.rs`, `src/state/{types,notify,overlays,pages}.rs`, `src/storage.rs`, `src/platform.rs`, `src/theme.rs`, `src/views/{ui,shell,overlays,lock}.rs`, `openterm-core` crypto and model | components, pages, overlays, toasts, encrypted storage, app lock |
| S1 terminal | `crates/openterm-term/**`, `src/terminal_view/**`, `src/views/{terminal_screen,key_bar,joystick,zellij_ui}.rs`, `src/state/{terminal_actions,zellij_actions}.rs` | search, links, reading mode, input gating, paste guard, session chrome |
| S2 platform | `android/**`, `AndroidManifest.xml`, `Hobel.toml`, `crates/openterm-pty/**`, `src/session_service*.rs`, `src/local_shell.rs` | Android foreground service, app shortcuts, local shell on Linux |
| S3 files | `crates/openterm-ssh/src/{sftp,auth,deploy}.rs`, `src/state/sftp_actions.rs`, `src/views/sftp.rs` | SFTP browser and transfers, encrypted key import, key deployment |
| S4 hosts | `src/views/{vault,connections,host_editor}.rs`, `src/state/{hosts_ui,host_actions}.rs` | search + quick connect field, groups, host editor page, LAN discovery |
| S5 library | `src/views/{keychain,snippets,forwarding,logs}.rs`, `src/state/{library_ui,library_actions}.rs` | key detail, snippet editor, forward editor, log viewer |
| S6 settings | `src/views/{settings,sync,keyboard_settings}.rs`, `src/state/{settings_ui,updater_actions}.rs` | complete settings, security, sync, export and import, about |
| S7 desktop | `src/views/palette.rs`, `src/state/shortcuts.rs` | command palette, window shortcuts, session switching |

A slice needs a change in a file it does not own: ask the orchestrator, or keep the change to one line and name it in the report.

## Verification

- Slice: targeted tests for its behaviour, then snapshots of every changed screen at phone 420x860, tablet 1000x760 in dark and light, looked at by the author.
- Merged: `just check-artifacts check-pins audit test`, clippy, live SSH and SFTP against a local sshd on Linux, Android emulator phone and tablet (keyboard, Back, background session, share, biometrics), one independent UI review.

## Release

Version 0.2.0 in `Cargo.toml`, `Hobel.toml` (`build_number`), `AndroidManifest.xml`. README, README.llm.md, AGENTS.md and SPEC-0001 match the product. Tag `v0.2.0`, assets `openterm-arm64-v8a.apk`, `openterm-x86_64.apk`, `openterm-linux-x86_64` with SHA-256 lines in the notes. PLAN-0001 and this plan are deleted with trailers in the release commit.
