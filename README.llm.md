# OpenTerm (agent quick reference)

SSH client and terminal for Android and Linux: Rust 2024 on the Hobel UI framework, local encrypted vault, no server side.

- Stack: Hobel `0.0.29` (`b303fb00bda96b6d9b5d9e706bab6894236d3969`), `russh 0.66`, `russh-sftp 4.0`, `alacritty_terminal 0.26`, `icy_sixel 0.7`, `image 0.25`, Tokio.
- Entry points: `openterm::build_app()` (`src/lib.rs`), `hobel::android_main!(build_app)`, desktop `src/main.rs`. All UI state is `State` (`src/state.rs`); views in `src/views/` are pure functions of it.
- Structure, contracts and traps: `AGENTS.md` (root and per module), product contract: `.project/specs/0001-openterm-architecture.md`.
- Behaviour a user sees: `docs/` (hosts-and-keys, terminal, files, snippets-and-forwards, sync-and-security, shortcuts).
- Build, scenes, checks: `docs/development.md`. Every screen state has a scene: `--list-scenes`, picture with `--scene NAME --settle --snap FILE`.
- Updater: `src/updater.rs`, `src/updater/endpoint.rs` (`DEFAULT_GITHUB_REPO = "furbyhaxx/openterm"`). Release assets must be named `openterm-arm64-v8a.apk`, `openterm-x86_64.apk`, `openterm-linux-x86_64`.
- Remotes: `origin` `https://git.viitrium.io/furbyhaxx/openterm.git`, `public` `https://github.com/furbyhaxx/openterm.git`.
