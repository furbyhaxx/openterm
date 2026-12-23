# AGENTS.md — openterm-ssh

Async SSH engine on `russh` and `russh-sftp`. No UI types: it takes a `SshConnectSpec`, reports `SshEvent`s and takes `SshCommand`s.

- `src/session.rs` — connection, jump hosts, PTY, prompts. `src/auth.rs` — order of keys and passwords. `src/forward.rs`, `src/socks5.rs` — port forwards.
- `src/sftp.rs`, `src/sftp/` — pooled SFTP connection per host, browse, transfer, edit. Uploads go to a temporary name and are renamed when complete; keep that.
- `src/deploy.rs` — installs a public key. `src/sync.rs` — the vault file on a server. `src/remote_import.rs` — finds `~/.ssh` material. `src/discover.rs` — LAN scan. `src/zellij.rs` — runs the scripts of `openterm-zellij`.
- Remote commands go through `exec_script`: the login shell may be fish.
- Never put passwords, passphrases or key material into errors, events or logs.
- Unit tests: `cargo test -p openterm-ssh`. Changed auth, SFTP, sync, forwards or deploy -> also the ignored live tests, which start their own `sshd`: `cargo test -p openterm-ssh --lib -- --ignored sftp_live sync_live deploy_live proxy_live` (scratch: `OPENTERM_TEST_SCRATCH`).
