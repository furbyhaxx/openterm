# Build it yourself

You need Rust and [just](https://just.systems). For Android you also need the Android SDK and NDK, and the `hobel` command from [Hobel](https://github.com/furbyhaxx/hobel), the UI framework.

```sh
cargo run                  # start it on Linux
just apk-emu               # APK for the emulator
just apk-release           # APKs for phones and the emulator
```

## Look at a screen without a server

Scenes open a screen with sample data:

```sh
cargo run -- --scene hosts --mobile phone
cargo run -- --scene terminal-zellij --theme light
cargo run -- --list-scenes
```

Add `--settle --snap hosts.png` to write a picture instead of opening a window.

## Check a change

```sh
just check-artifacts check-pins audit test
```

The SSH tests that need a real server start their own `sshd`:

```sh
cargo test -p openterm-ssh --lib -- --ignored
```

## Where things are

| Folder | What is in it |
|---|---|
| `crates/openterm-core` | The vault, encryption, merging, SSH config import |
| `crates/openterm-ssh` | Connections, files, forwards, sync |
| `crates/openterm-term` | Terminal emulation, pictures, key encoding |
| `crates/openterm-zellij` | Reading what Zellij reports |
| `crates/openterm-pty` | The local shell on Linux |
| `src` | The app |
| `android` | The Android service that keeps sessions alive |
