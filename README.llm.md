# OpenTerm (Agent Quick Reference)

- Stack: Rust 2024, Hobel `0.0.29` (`b303fb00bda96b6d9b5d9e706bab6894236d3969`), `russh 0.66`, `russh-sftp 4.0`, `alacritty_terminal 0.26`, `icy_sixel 0.7`, `image 0.25`.
- Crates: `crates/openterm-core`, `crates/openterm-zellij`, `crates/openterm-term`, `crates/openterm-ssh`, root `src/`.
- Entry points: `openterm::build_app()` (`src/lib.rs`), `hobel::android_main!(build_app)`, desktop `src/main.rs`.
- Preview scenes: `--scene vault|terminal|connections|sftp|settings|keychain|snippets|forwards`.
- Updater: `src/updater.rs` + `src/updater/endpoint.rs` (`DEFAULT_GITHUB_REPO = "furbyhaxx/openterm"`).
- Checks: `just check-artifacts`, `just check-pins`, `just audit`, `just test`, `just apk-emu`.
