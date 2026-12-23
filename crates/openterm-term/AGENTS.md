# AGENTS.md — openterm-term

Terminal emulation without I/O or UI: bytes in, cells, images and answers out. `alacritty_terminal` does VT/xterm.

- `src/terminal.rs`, `src/terminal/` — `Terminal`: grid, scrollback, resize, selection, search, links, reading position. Positions are absolute line numbers, so they survive new output.
- `src/demux.rs` — splits image and OSC sequences out of the stream before alacritty sees them. Sequences arrive in arbitrary chunks: test every new one split at each byte.
- `src/graphics/` — Kitty, Sixel, iTerm2 decoding into a bounded image store. Sizes come from the server: check limits before allocating.
- `src/input.rs` — keys, mouse and paste to bytes. `src/urls.rs` — plain links in text.
- User: `src/terminal_view/` of the app.
