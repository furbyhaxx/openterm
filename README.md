<p align="center"><img src="assets/icon.svg" width="96" alt="OpenTerm"></p>

# OpenTerm

An SSH terminal for Android and Linux. It keeps your servers, keys and snippets in an encrypted vault on your own device, and syncs that vault through a server you own. No account, no cloud.

![Hosts, a terminal inside Zellij, and the file browser on a phone](docs/images/phone.png)

## Install

| Device | File from the [latest release](https://github.com/furbyhaxx/openterm/releases/latest) |
|---|---|
| Android phone or tablet, Android 8 or newer | `openterm-arm64-v8a.apk` |
| Android emulator on a PC | `openterm-x86_64.apk` |
| Linux desktop | `openterm-linux-x86_64`, then `chmod +x openterm-linux-x86_64` |

OpenTerm looks for new versions by itself. You can switch that off in **Settings > About**.

## Connect

Type `user@host` into the search field on the first screen and press Enter. OpenTerm shows the server's fingerprint, asks for a password if no key fits, and opens the terminal.

Already have servers in `~/.ssh/config` somewhere? Tap **Import from a server**, sign in there once, and pick what to bring over.

## What it does

- **Terminal**: tap to type, pinch to zoom, long press to select. A key bar for ctrl, esc and arrows, a joystick for your thumb, search, tappable links, and pictures in the terminal (Kitty, Sixel, iTerm2).
- **Stays connected**: sessions keep running with the phone in your pocket. A dropped connection comes back by itself.
- **Zellij**: see and switch sessions, tabs and panes with buttons.
- **Files**: browse, upload, download, edit and move files on the server.
- **Snippets, port forwards, session logs**: run saved commands with one tap, reach a service behind a server, read an old session later.
- **Tablet and desktop**: tabs on top, sections on the side, a shortcut for everything.

![The hosts list on a desktop](docs/images/desktop.png)

## Read on

- [Add servers and sign in](docs/hosts-and-keys.md)
- [Use the terminal](docs/terminal.md)
- [Move and edit files](docs/files.md)
- [Snippets, port forwards and logs](docs/snippets-and-forwards.md)
- [Sync, backup and security](docs/sync-and-security.md)
- [Keyboard shortcuts](docs/shortcuts.md)
- [Build it yourself](docs/development.md)

MIT licence. The bundled fonts have their own, see [assets/fonts](assets/fonts/README.md).
