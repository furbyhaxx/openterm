# AGENTS.md — openterm-zellij

Zellij 0.46+ integration without I/O: parsers for CLI output, the live state reducer, shell script builders, and the probe scripts that find which session a PTY is attached to.

- Users: `crates/openterm-ssh/src/zellij.rs` (runs the scripts on exec channels, parses output), `src/state/zellij_actions.rs` and `src/views/zellij_ui.rs` (app state and touch UI).
- `src/model.rs` — data types; `src/parse.rs` — `list-sessions`/`list-tabs`/`list-panes`/`events` parsers; `src/state.rs` — `ZellijState` reducer; `src/commands.rs` — `ZellijAction` and scripts; `src/probe.rs` — attach/sessions probe scripts and parsers; `src/altscreen.rs` — alt-screen scanner.
- `tests/fixtures/` — output recorded from a real Zellij 0.46.1 server. Truth for every parser.

## Facts that decide the design

- Focus and input mode are per client; `zellij action` goes to the client that last had input, none if no client ever did. `ZellijState` therefore mirrors one *viewed* client (own client, else latest active).
- `list-tabs --json` `active` is the last-active client's focus; events carry `client_id`.
- `(current)` in `list-sessions` reflects the caller's environment, never the PTY's session. Ignore it.
- A missing session gives exit status 0 and `Session 'x' not found` on stderr; `action_failure` reads the text.
- Pane ids in `list-panes` are bare numbers plus `is_plugin`; events use `terminal_<n>`/`plugin_<n>`. Plugin panes (`tab-bar`, `status-bar`, suppressed helpers) are not user panes: use `ZellijPane::is_user_pane`.
- The PTY's client is found via `/proc`: environment `SSH_CONNECTION` + `SSH_TTY`, its server socket name = session id, `~/.cache/zellij/contract_version_1/session_info/<id>/session-metadata.kdl` line 1 = current name. The command line is stale after a session switch; fallback only. The metadata file appears about 1.5 s after a session starts.
- SIGHUP to the client process detaches only that client. `zellij action detach`/`switch-session` can hit another device; don't use them for this PTY.

## Rules

- Don't hand-write fixtures; record from `zellij` (use own uniquely named sessions, never the user's) and sanitize paths/names.
- New event type or field → parser branch + reducer arm + fixture-based test in `src/tests.rs`.
- Scripts run through `exec_script` (POSIX `sh -c` with a widened `PATH`): sshd runs exec commands in the user's login shell, which may be fish.
- Probe script change → re-run the ignored live tests: `cargo test -p openterm-ssh -- --ignored zellij_live --test-threads=1` (needs `furbyhaxx@localhost` sshd and zellij).
