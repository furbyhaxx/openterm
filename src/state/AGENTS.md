# AGENTS.md — state

`State` (`../state.rs`) holds everything the app knows; each file here adds the fields and `impl State` actions of one feature. Views read it and never change it while drawing.

- `lifecycle.rs` start, lock, visibility, close · `pages.rs` page stack, Back, "Discard changes?" · `overlays.rs` the four questions: `ask_confirm`, `ask_text`, `open_picker`, `open_actions` · `notify.rs` notices, Undo, `copy_secret` · `shortcuts.rs` the one command table behind shortcuts, palette and settings list.
- `ssh_actions.rs` connect, events, reconnect · `terminal_actions.rs` input, paste guard, links · `terminal_menu.rs` · `zellij_actions.rs`.
- `host_actions*`, `hosts_ui*` hosts, groups, discovery · `library_actions*`, `library_ui*` keys, logins, snippets, forwards, logs · `sftp_*` files · `sync_actions.rs`, `backup_actions.rs`, `import_wizard.rs`, `incoming.rs` (links and shares from other apps) · `updater_actions.rs`.
- `demo*.rs`, `*_demo.rs`: scenes with sample data.

## Rules

- Background work reports back through `handle.update_if`; return `false` when nothing visible changed.
- Vault change -> `persist_vault()`. Device-only facts go to `LocalState` (`../storage.rs`), never secrets.
- Local delete: do it at once and offer Undo. Remote delete, key delete, ending something that runs: `ask_confirm` first.
- Leaving a page that may hold typed text goes through `leaving()`; new editor page -> arm in `page_dirty`.
- A send (snippet, paste, shared text) is bound to the session id the user picked. Session gone or not connected -> say so, send nothing, queue nothing.
- Secrets on the clipboard: `copy_secret`, never `tx.copy`.
- New timer: chain a `poll` in `../lib.rs`. Time away while the phone sleeps: `SystemTime`; `Instant` stands still.
- Session, forward or transfer that must outlive the visible app -> register it in `../session_service.rs`.
