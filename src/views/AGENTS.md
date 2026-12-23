# AGENTS.md — views

Screens as functions of `&State`. `shell.rs` picks phone (bottom tabs) or wide (top tabs + rail, from `WIDE_FROM`); every page is one function used by both.

- `ui.rs` — the component set: `page`, `page_header`, `editor_header` (solid Save), `screen_header`, `button`, `icon_button`, `form_field`, `pick_field`, `pressable`, `callout`, `badge`, `empty_state`, `vscroll`. Look here before drawing anything.
- `overlays.rs` — draws `State::overlay` and notices. `modals/` — password, host key, update; they build on `modals/frame.rs`.
- `terminal_screen.rs`, `terminal_header.rs`, `key_bar.rs`, `joystick.rs`, `terminal_tools.rs`, `zellij_ui.rs`, `zellij_panel.rs` — everything around the grid.
- UI contract (type scale, surfaces, touch targets, wording): `.project/specs/0001-openterm-architecture.md`, section "UI contract".

## Traps

- Colours come from `Ui`/`Palette` (`../theme.rs`). No hex here except terminal themes.
- Don't build a new dialog; use the overlays of `../state/overlays.rs`.
- Every element that can change between frames gets a `.key`; scroll position and focus hang on the path. `overlays::mount` keeps `overlay-anchor` mounted because Hobel otherwise re-roots the view and every list jumps to the top.
- Hobel elements do not shrink by default; `.shrink()` turns shrinking on.
- A modal takes input only inside its own card: what scrolls must be inside `modals::frame::card`.
- A focused text field opens the soft keyboard. On touch give the first focus to something else (`ui.touch`).
- Low screens: a phone held sideways is about 390 points high. `Ui::tight` drops bars around the terminal there.
- Changed what a screen shows -> look at it in both themes, phone and wide, before calling it done.
