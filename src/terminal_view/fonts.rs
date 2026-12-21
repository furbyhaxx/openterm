//! The bundled terminal font: JetBrains Mono with the Nerd Font symbols (see
//! `assets/fonts/README.md`). CJK and emoji come from the system's fallback fonts.

use hobel::Tx;

const REGULAR: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMonoNerdFontMono-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMonoNerdFontMono-Bold.ttf");
const UI_SANS: &str = "Inter";
const SYSTEM_MONO: &str = "ui-monospace";

/// Registers the bundled faces and makes them the mono family, behind the system's mono and
/// fallback fonts. Run once the window is up.
pub fn register_fonts(tx: &mut Tx) {
    let families = tx.add_font(REGULAR);
    tx.add_font(BOLD);
    if let Some(family) = families.first() {
        tx.set_font_families(UI_SANS, format!("{family}, {SYSTEM_MONO}"));
    }
}
