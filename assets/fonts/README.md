# Bundled terminal fonts

| File | Source | Version | License |
|---|---|---|---|
| `JetBrainsMonoNerdFontMono-Regular.ttf` | [Nerd Fonts](https://github.com/ryanoasis/nerd-fonts) `JetBrainsMono.tar.xz` release asset | v3.5.1 | SIL Open Font License 1.1 (`OFL.txt`) |
| `JetBrainsMonoNerdFontMono-Bold.ttf` | same archive | v3.5.1 | SIL Open Font License 1.1 (`OFL.txt`) |

JetBrains Mono (© 2020 The JetBrains Mono Project Authors) patched with the Nerd Fonts symbol
sets (Powerline, Font Awesome, Devicons, Octicons, Material Design and others) in the `Mono`
variant, where every glyph fits one terminal cell. The two faces add about 5 MB to the app.

The terminal registers them in `src/terminal_view/fonts.rs` as the mono family. CJK and emoji
are not in these fonts: they come from the system's fallback fonts. Box drawing, block
elements, braille and the Powerline separators U+E0B0..E0B7 are drawn as vectors by
`src/terminal_view/box_drawing.rs`, not from the font.
