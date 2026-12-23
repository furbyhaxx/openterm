# AGENTS.md — openterm-core

Domain model without I/O or async: vault, encryption, merge, imports, snippets, themes.

- `src/model.rs` — `Vault` and everything in it, `AppSettings`. New field: `#[serde(default)]`, old vaults must open.
- `src/vault_crypto.rs` — `OTV1` bundle (passphrase: scrypt + ChaCha20-Poly1305) for sync and backup, sealing with the device key (`OTD1`) for local files, and `merge_vaults`. Format change -> new magic, keep reading the old one.
- Merge: the later `updated_at` wins, tombstones carry deletes. Changing or deleting an item must set `updated_at` or a tombstone, else the other device brings it back.
- `src/import.rs` — what an import would add or change, and applying it.
- `src/ssh_config.rs`, `src/ssh_include.rs` — `~/.ssh/config`, `known_hosts`, quick-connect addresses.
- `src/snippets.rs` — `{{variable}}` templates; dotted names like `{{.Names}}` stay as they are.
- `src/keyboard.rs` — key bar layout and presets. `src/themes.rs` — terminal colour themes.
