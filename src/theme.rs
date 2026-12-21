use hobel::{color::srgb_decode, Color, Cx};
use hobel_kit::Kit;
use openterm_core::AppearanceMode;

/// Termius 8.1.0 color tokens calibrated from live emulator screenshots.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color,
    pub surface: Color,
    pub surface_elevated: Color,
    pub surface_pressed: Color,
    pub border: Color,
    pub border_subtle: Color,
    pub text: Color,
    pub text_muted: Color,
    pub text_subtle: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub accent_text: Color,
    pub term_accent: Color,
    pub term_tab_bg: Color,
    pub term_addon_bg: Color,
    pub term_key_bg: Color,
    pub term_strip_bg: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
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
            surface_pressed: hex(0x292F42),
            border: hex(0x323A52),
            border_subtle: hex(0x232A40),
            text: hex(0xF1F5F9),
            text_muted: hex(0x94A3B8),
            text_subtle: hex(0x6C7A93),
            accent: hex(0x2196F3),
            accent_soft: hex(0x1E3A5F),
            accent_text: hex(0xFFFFFF),
            term_accent: hex(0x25B478),
            term_tab_bg: hex(0x143B38),
            term_addon_bg: hex(0x1A2030),
            term_key_bg: hex(0x292F42),
            term_strip_bg: hex(0x101420),
            success: hex(0x25B478),
            warning: hex(0xFBBF24),
            danger: hex(0xF87171),
            badge_ssh: hex(0x2196F3),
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
            surface_elevated: hex(0xF8F9FC),
            surface_pressed: hex(0xE1E8EA),
            border: hex(0xD3DCDE),
            border_subtle: hex(0xE2E8EA),
            text: hex(0x151727),
            text_muted: hex(0x617074),
            text_subtle: hex(0x819091),
            accent: hex(0x2196F3),
            accent_soft: hex(0xBEE0F8),
            accent_text: hex(0xFFFFFF),
            term_accent: hex(0x25B478),
            term_tab_bg: hex(0x143B38),
            term_addon_bg: hex(0x1A2030),
            term_key_bg: hex(0x292F42),
            term_strip_bg: hex(0x101420),
            success: hex(0x1F9D68),
            warning: hex(0xD97706),
            danger: hex(0xDC2626),
            badge_ssh: hex(0x2196F3),
            badge_sftp: hex(0x4F46E5),
            badge_zellij: hex(0x1F9D68),
            nav_bg: hex(0xF8F9FC),
            nav_pill: hex(0xBEE0F8),
            fab_bg: hex(0xBEE0F8),
            fab_fg: hex(0x151727),
            key_bg: hex(0x292F42),
            key_active_bg: hex(0x25B478),
        }
    }
}

pub fn kit_for<S: 'static>(mode: AppearanceMode, dynamic_color: bool, cx: &Cx<S>) -> Kit {
    let dark = match mode {
        AppearanceMode::Dark => true,
        AppearanceMode::Light => false,
        AppearanceMode::System => cx.system_dark(),
    };
    if dynamic_color {
        Kit::dynamic_for_cx(dark, cx)
    } else {
        Kit::for_cx(dark, cx)
    }
}
