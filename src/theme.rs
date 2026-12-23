use std::ops::Deref;

use hobel::{color::srgb_decode, Color, Cx};
use hobel_kit::{DialogMetrics, InputPartStyle, Kit, PaletteSeed};
use openterm_core::{AppSettings, AppearanceMode};

/// Every colour the app paints. Depth comes from the steps `bg` < `surface` < `surface_elevated`
/// < `surface_pressed`; the `term_*` colours belong to the terminal's own dark chrome.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color,
    pub surface: Color,
    pub surface_elevated: Color,
    pub surface_pressed: Color,
    /// Buttons that are not the main action; visible on the page and on cards.
    pub control: Color,
    /// Laid over a surface under the pointer.
    pub hover: Color,
    pub scrim: Color,
    pub border: Color,
    pub border_subtle: Color,
    pub text: Color,
    pub text_muted: Color,
    pub text_subtle: Color,
    /// Accent for text and icons on a surface.
    pub accent: Color,
    /// Accent behind `accent_text`.
    pub accent_fill: Color,
    pub accent_soft: Color,
    pub accent_text: Color,
    pub term_accent: Color,
    pub term_tab_bg: Color,
    pub term_addon_bg: Color,
    pub term_key_bg: Color,
    pub term_strip_bg: Color,
    pub term_text: Color,
    pub term_text_muted: Color,
    pub term_warning: Color,
    pub term_danger: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub danger_fill: Color,
    pub success_soft: Color,
    pub warning_soft: Color,
    pub danger_soft: Color,
    pub badge_ssh: Color,
    pub badge_sftp: Color,
    pub badge_zellij: Color,
    pub nav_bg: Color,
    pub nav_pill: Color,
    pub fab_bg: Color,
    pub fab_fg: Color,
    pub key_bg: Color,
    pub key_active_bg: Color,
}

impl Palette {
    /// `fill` moved towards the text colour by the share `t`, evenly to the eye.
    pub fn shaded(&self, fill: Color, t: f32) -> Color {
        let (from, to) = (fill.to_oklab(), self.text.to_oklab());
        let mix = |i: usize| from[i] + (to[i] - from[i]) * t;
        Color::from_oklab([mix(0), mix(1), mix(2), fill.a])
    }
}

pub fn hex(rgb: u32) -> Color {
    Color {
        r: srgb_decode(((rgb >> 16) & 0xFF) as f32 / 255.0),
        g: srgb_decode(((rgb >> 8) & 0xFF) as f32 / 255.0),
        b: srgb_decode((rgb & 0xFF) as f32 / 255.0),
        a: 1.0,
    }
}

pub fn hexa(rgb: u32, alpha: u8) -> Color {
    hex(rgb).alpha(f32::from(alpha) / 255.0)
}

pub fn palette(mode: AppearanceMode, cx_dark: bool) -> Palette {
    let dark = match mode {
        AppearanceMode::Dark => true,
        AppearanceMode::Light => false,
        AppearanceMode::System => cx_dark,
    };
    if dark {
        Palette {
            dark: true,
            bg: hex(0x151727),
            surface: hex(0x1A2030),
            surface_elevated: hex(0x23293E),
            surface_pressed: hex(0x2E3650),
            control: hex(0x262D43),
            hover: hexa(0xFFFFFF, 0x0A),
            scrim: hexa(0x05070D, 0xA6),
            border: hex(0x3A435E),
            border_subtle: hex(0x232A40),
            text: hex(0xF1F5F9),
            text_muted: hex(0x94A3B8),
            text_subtle: hex(0x8794AC),
            accent: hex(0x4DABF5),
            accent_fill: hex(0x1976D2),
            accent_soft: hex(0x1E3A5F),
            accent_text: hex(0xFFFFFF),
            term_accent: hex(0x25B478),
            term_tab_bg: hex(0x143B38),
            term_addon_bg: hex(0x1A2030),
            term_key_bg: hex(0x292F42),
            term_strip_bg: hex(0x101420),
            term_text: hex(0xE2E8F0),
            term_text_muted: hex(0x94A3B8),
            term_warning: hex(0xFBBF24),
            term_danger: hex(0xF87171),
            success: hex(0x25B478),
            warning: hex(0xFBBF24),
            danger: hex(0xF87171),
            danger_fill: hex(0xC93A3A),
            success_soft: hex(0x143B38),
            warning_soft: hex(0x3A3020),
            danger_soft: hex(0x3D2230),
            badge_ssh: hex(0x4DABF5),
            badge_sftp: hex(0x818CF8),
            badge_zellij: hex(0x25B478),
            nav_bg: hex(0x121625),
            nav_pill: hex(0x1E3A5F),
            fab_bg: hex(0x1E3A5F),
            fab_fg: hex(0xBEE0F8),
            key_bg: hex(0x292F42),
            key_active_bg: hex(0x25B478),
        }
    } else {
        Palette {
            dark: false,
            bg: hex(0xEDF2F2),
            surface: hex(0xFFFFFF),
            surface_elevated: hex(0xEFF3F6),
            surface_pressed: hex(0xDCE4E8),
            control: hex(0xDFE6EA),
            hover: hexa(0x0B1530, 0x0A),
            scrim: hexa(0x0B1020, 0x73),
            border: hex(0xC5D0D4),
            border_subtle: hex(0xE2E8EA),
            text: hex(0x151727),
            text_muted: hex(0x4F5D63),
            text_subtle: hex(0x5E6D72),
            accent: hex(0x1565C0),
            accent_fill: hex(0x1976D2),
            accent_soft: hex(0xCFE6FA),
            accent_text: hex(0xFFFFFF),
            term_accent: hex(0x25B478),
            term_tab_bg: hex(0x143B38),
            term_addon_bg: hex(0x1A2030),
            term_key_bg: hex(0x292F42),
            term_strip_bg: hex(0x101420),
            term_text: hex(0xE2E8F0),
            term_text_muted: hex(0x94A3B8),
            term_warning: hex(0xFBBF24),
            term_danger: hex(0xF87171),
            success: hex(0x157347),
            warning: hex(0x9A5B00),
            danger: hex(0xC62828),
            danger_fill: hex(0xC93A3A),
            success_soft: hex(0xD5F2E3),
            warning_soft: hex(0xFCEBCB),
            danger_soft: hex(0xFBE0E0),
            badge_ssh: hex(0x1565C0),
            badge_sftp: hex(0x4F46E5),
            badge_zellij: hex(0x157347),
            nav_bg: hex(0xF8F9FC),
            nav_pill: hex(0xCFE6FA),
            fab_bg: hex(0xBEE0F8),
            fab_fg: hex(0x151727),
            key_bg: hex(0x292F42),
            key_active_bg: hex(0x25B478),
        }
    }
}

/// The palette and the matching Hobel kit for one frame, handed to every view. It reads as its
/// [`Palette`], so `ui.text` works and helpers that take `&Palette` accept `&Ui`.
pub struct Ui {
    pub p: Palette,
    pub k: Kit,
    /// Tablet or desktop layout: navigation rail, session tabs, content in a centred column.
    pub wide: bool,
    /// Finger-sized controls; false with a mouse.
    pub touch: bool,
    /// Hardly any height left, as on a phone held sideways with its keyboard up: only what the
    /// user types into stays on screen.
    pub tight: bool,
}

impl Deref for Ui {
    type Target = Palette;

    fn deref(&self) -> &Palette {
        &self.p
    }
}

/// Window height, in points, under which the bars make way for the soft keyboard.
const TIGHT_BELOW: f32 = 280.0;

impl Ui {
    pub fn new<S: 'static>(settings: &AppSettings, wide: bool, cx: &Cx<S>) -> Self {
        let mut p = palette(settings.appearance, cx.system_dark());
        if settings.dynamic_color
            && let Some(system) = cx.dynamic_palette_for_appearance(p.dark)
        {
            let kit = PaletteSeed::from_dynamic_palette(system);
            p.accent = kit.accent;
            p.nav_pill = p.surface_elevated.mix(kit.accent, 0.25);
            p.accent_soft = p.nav_pill;
        }
        let [top, _, bottom, _] = cx.safe_area();
        let height = cx.window_size().1 - top - bottom.max(cx.keyboard_inset());
        Self {
            tight: cx.keyboard_inset() > 0.0 && height < TIGHT_BELOW,
            k: kit(&p, cx),
            p,
            wide,
            touch: cx.touch_controls(),
        }
    }
}

fn kit<S: 'static>(p: &Palette, cx: &Cx<S>) -> Kit {
    let mut k = Kit::from_palette(PaletteSeed {
        bg: p.bg,
        fg: p.text,
        accent: p.accent,
    })
    .adapt_to_cx(cx);
    k.c.layer_01 = p.surface;
    k.c.layer_02 = p.surface_elevated;
    k.c.text_muted = p.text_muted;
    k.c.scrim = p.scrim;
    k.c.border_focus = p.accent;
    k.c.border_active = p.accent;
    k.c.std_icon_invert = p.accent_text;
    k.c.knob = Color::WHITE;
    k.c.knob_on = Color::WHITE;
    k.c.layer_04 = p.text_subtle;
    k.metrics.dialog = Some(DialogMetrics {
        radius: 18.0,
        padding: 20.0,
        title: Some(crate::views::ui::ts(18.0, 700.0)),
    });
    let field = InputPartStyle::from_kit(&k)
        .rest_fill(p.surface_elevated)
        .hover_fill(p.surface_elevated)
        .focus_fill(p.surface_elevated)
        .invalid_fill(p.surface_elevated)
        .border_color(p.border)
        .border_width(1.0)
        .radius(10.0)
        .focus_ring_color(p.accent)
        .focus_ring_width(2.0)
        .ink(p.text)
        .placeholder_ink(p.text_subtle)
        .padding_x(12.0)
        .min_height(48.0);
    k.with_input_part_style(field)
}

#[cfg(test)]
mod tests {
    use super::{palette, Color};
    use openterm_core::AppearanceMode;

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (a.luminance() + 0.05, b.luminance() + 0.05);
        a.max(b) / a.min(b)
    }

    #[test]
    fn text_is_readable_on_every_surface_in_both_themes() {
        for mode in [AppearanceMode::Dark, AppearanceMode::Light] {
            let p = palette(mode, false);
            for (name, ink) in [
                ("text", p.text),
                ("muted", p.text_muted),
                ("subtle", p.text_subtle),
                ("accent", p.accent),
                ("danger", p.danger),
                ("success", p.success),
                ("warning", p.warning),
            ] {
                for (on, surface) in [("bg", p.bg), ("surface", p.surface), ("elevated", p.surface_elevated)] {
                    let ratio = contrast(ink, surface);
                    assert!(ratio >= 4.5, "{mode:?}: {name} on {on} is {ratio:.2}");
                }
            }
            for fill in [p.accent_fill, p.danger_fill] {
                assert!(contrast(p.accent_text, fill) >= 4.5, "{mode:?}: button label");
            }
        }
    }
}
