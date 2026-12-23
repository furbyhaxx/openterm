//! Terminal: colours, text, cursor, bell, history and gestures.

use hobel::{col, row, text, El};
use hobel_icons as icons;
use openterm_core::{find_theme, BellMode, CursorStyle};

use crate::state::overlays::{PickItem, Picker};
use crate::state::pages::{Page, SettingsPage};
use crate::state::State;
use crate::terminal_view::{MAX_FONT_SIZE, MIN_FONT_SIZE};
use crate::theme::Ui;
use crate::views::settings::themes::{dots, sample_block};
use crate::views::settings::{block, choice};
use crate::views::ui::{enabled, icon_button, list_row, switch_row, ts, GUTTER};

const SCROLLBACK: [u32; 5] = [1_000, 5_000, 10_000, 25_000, 50_000];
const IMAGE_MEMORY: [u16; 6] = [16, 32, 64, 128, 256, 512];
/// What one line of scrollback costs at 80 columns, in KiB.
const KIB_PER_LINE: u32 = 2;

pub fn body(s: &State, ui: &Ui) -> Vec<El> {
    let set = &s.vault.settings;
    let theme = find_theme(&set.terminal_theme_id);
    let size = set.terminal_font_size;

    let look = block(
        "Theme and text",
        vec![
            list_row("set-theme", "Colour theme", ui)
                .leading(dots(theme))
                .value(theme.name)
                .chevron()
                .build()
                .on_press(|s: &mut State| s.open_page(Page::Settings(SettingsPage::TerminalThemes))),
            font_row(size, ui),
            col()
                .key("set-font-preview")
                .w_full()
                .px(GUTTER)
                .pb(12.0)
                .child(sample_block(theme, f32::from(size))),
        ],
        ui,
    );

    let (bell_labels, bell_modes): (&[&str], &[BellMode]) = if ui.touch {
        (&["Vibrate", "Flash", "Off"], &[BellMode::Haptic, BellMode::Visual, BellMode::Silent])
    } else {
        (&["Flash", "Off"], &[BellMode::Visual, BellMode::Silent])
    };
    // Vibration does nothing without a touch screen, so there it counts as off.
    let bell_now = bell_modes
        .iter()
        .position(|m| *m == set.bell_mode)
        .unwrap_or(bell_modes.len() - 1);
    let touch = ui.touch;
    let cursor = vec![
        choice(
            "set-cursor",
            "Cursor shape",
            Some("A program's own cursor shape, such as in vim, wins."),
            &["Block", "Bar", "Underline"],
            match set.cursor_style {
                CursorStyle::Block => 0,
                CursorStyle::Bar => 1,
                CursorStyle::Underline => 2,
            },
            ui,
            |s: &mut State, i, _| {
                let style = [CursorStyle::Block, CursorStyle::Bar, CursorStyle::Underline][i];
                s.edit_settings(|a| a.cursor_style = style);
            },
        ),
        switch_row(
            "set-cursor-blink",
            "Blinking cursor",
            Some("Stops blinking after 10 seconds without input."),
            set.cursor_blink,
            ui,
            |s: &mut State, _| s.edit_settings(|a| a.cursor_blink = !a.cursor_blink),
        ),
        choice(
            "set-bell",
            "Bell",
            Some("What happens when a program rings the terminal bell."),
            bell_labels,
            bell_now,
            ui,
            move |s: &mut State, i, _| {
                let mode = if touch {
                    [BellMode::Haptic, BellMode::Visual, BellMode::Silent][i]
                } else {
                    [BellMode::Visual, BellMode::Silent][i]
                };
                s.edit_settings(|a| a.bell_mode = mode);
            },
        ),
    ];

    let mut memory = vec![
        list_row("set-scrollback", "Scrollback", ui)
            .value(format!("{} lines", thousands(set.scrollback_lines)))
            .chevron()
            .build()
            .on_press(open_scrollback),
        switch_row(
            "set-images",
            "Inline images",
            Some("Shows pictures that programs draw in the terminal: Kitty, Sixel and iTerm2."),
            set.image_protocols_enabled,
            ui,
            |s: &mut State, _| {
                let on = !s.vault.settings.image_protocols_enabled;
                s.set_image_protocols(on);
            },
        ),
    ];
    if set.image_protocols_enabled {
        memory.push(
            list_row("set-image-cache", "Image memory", ui)
                .value(format!("{} MB", set.image_cache_max_mib))
                .chevron()
                .build()
                .on_press(open_image_memory),
        );
    }
    memory.push(switch_row(
        "set-zellij-bar",
        "Zellij bar",
        Some("Shows session, tab and pane controls above the terminal when the server runs Zellij."),
        set.zellij_bar_enabled,
        ui,
        |s: &mut State, _| s.edit_settings(|a| a.zellij_bar_enabled = !a.zellij_bar_enabled),
    ));

    let mut gestures = vec![switch_row(
        "set-pinch",
        "Pinch to resize text",
        Some("Two fingers on the screen or the trackpad change the font size."),
        set.pinch_zoom,
        ui,
        |s: &mut State, _| s.edit_settings(|a| a.pinch_zoom = !a.pinch_zoom),
    )];
    if ui.touch {
        gestures.push(switch_row(
            "set-double-tap",
            "Double tap sends Tab",
            Some("Tap the terminal twice to press Tab, for completion."),
            set.double_tap_tab,
            ui,
            |s: &mut State, _| s.edit_settings(|a| a.double_tap_tab = !a.double_tap_tab),
        ));
    }

    vec![
        look,
        block("Cursor and bell", cursor, ui),
        block("History and images", memory, ui),
        block("Gestures", gestures, ui),
    ]
}

/// Font size with its two buttons; the line under it shows the result.
fn font_row(size: u8, ui: &Ui) -> El {
    let step = |key: &'static str, glyph, label: &'static str, on: bool, delta: i16| {
        enabled(
            icon_button(key, glyph, label, ui)
                .fill(ui.surface_elevated)
                .on_press(move |s: &mut State| {
                    let next = (i16::from(s.vault.settings.terminal_font_size) + delta)
                        .clamp(i16::from(MIN_FONT_SIZE), i16::from(MAX_FONT_SIZE));
                    s.edit_settings(|a| a.terminal_font_size = next as u8);
                }),
            on,
        )
    };
    row()
        .key("set-font")
        .w_full()
        .min_h(60.0)
        .px(GUTTER)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(text("Font size").font(ts(15.0, 600.0)).color(ui.text))
                .child(text(format!("{size} pt")).font(ts(13.0, 400.0)).color(ui.text_muted)),
        )
        .child(step("set-font-minus", &icons::MINUS, "Smaller text", size > MIN_FONT_SIZE, -1))
        .child(step("set-font-plus", &icons::PLUS, "Larger text", size < MAX_FONT_SIZE, 1))
}

fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn open_scrollback(s: &mut State) {
    let items = SCROLLBACK
        .iter()
        .map(|&n| {
            PickItem::new(n.to_string(), format!("{} lines", thousands(n)))
                .detail(format!("About {} MB for each terminal", n * KIB_PER_LINE / 1000))
        })
        .collect();
    let picker = Picker::new("Scrollback", items, |s, id, _| {
        if let Ok(n) = id.parse() {
            s.edit_settings(|a| a.scrollback_lines = n);
        }
    })
    .selected(s.vault.settings.scrollback_lines.to_string());
    s.open_picker(picker);
}

fn open_image_memory(s: &mut State) {
    let items = IMAGE_MEMORY
        .iter()
        .map(|&n| PickItem::new(n.to_string(), format!("{n} MB")))
        .collect();
    let picker = Picker::new("Image memory", items, |s, id, _| {
        if let Ok(n) = id.parse() {
            s.edit_settings(|a| a.image_cache_max_mib = n);
        }
    })
    .selected(s.vault.settings.image_cache_max_mib.to_string());
    s.open_picker(picker);
}
