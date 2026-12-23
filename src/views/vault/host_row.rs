//! One host as a row: used by the Hosts list and the Connections tab.

use hobel::{col, row, text, Color, El, Icon};
use hobel_icons as icons;
use openterm_core::{Host, HostOsIcon, ZellijPolicy};

use crate::state::hosts_ui::QuickConnect;
use crate::state::{ConnectionStatus, State};
use crate::theme::Ui;
use crate::views::shell::status_mark;
use crate::views::ui::{badge, icon_button, icon_el, icon_tile, list_row, mono, pressable, ts, BadgeTone, GUTTER};

/// The glyph of a system family. Distributions share one; the picker tells them apart by name.
pub fn os_glyph(os: HostOsIcon) -> &'static Icon {
    match os {
        HostOsIcon::Linux
        | HostOsIcon::Arch
        | HostOsIcon::Debian
        | HostOsIcon::Ubuntu
        | HostOsIcon::Alpine
        | HostOsIcon::Rocky
        | HostOsIcon::Alma
        | HostOsIcon::Fedora => &icons::TERMINAL,
        HostOsIcon::Amazon => &icons::CLOUD,
        HostOsIcon::Freebsd => &icons::SERVER,
        HostOsIcon::Macos => &icons::MONITOR,
        HostOsIcon::Windows => &icons::LAYOUT_GRID,
        HostOsIcon::Router => &icons::WIFI,
        HostOsIcon::Docker => &icons::ARCHIVE,
    }
}

/// The colour of a connection's state word.
pub fn status_color(status: ConnectionStatus, ui: &Ui) -> Color {
    match status {
        ConnectionStatus::Connected => ui.success,
        ConnectionStatus::Connecting => ui.warning,
        ConnectionStatus::Closed => ui.text_muted,
        ConnectionStatus::Error => ui.danger,
    }
}

/// Glyph and word of a connection's state.
pub fn status_label(status: ConnectionStatus, ui: &Ui) -> El {
    row()
        .shrink()
        .gap(5.0)
        .items_center()
        .child(status_mark(status, 14.0, ui))
        .child(
            text(status.word())
                .font(ts(12.5, 600.0))
                .color(status_color(status, ui)),
        )
}

/// A host in the list. Tap connects or shows the open terminal; the more button, a long press
/// and a right click open the host's menu.
pub fn host_row(s: &State, host: &Host, ui: &Ui) -> El {
    let id = host.id;
    let mut r = list_row(format!("host/{id}"), host.label.clone(), ui)
        .leading(icon_tile(os_glyph(host.os_icon), ui.accent, ui));
    if let ZellijPolicy::AutoAttach { session } = s.effective_zellij(host) {
        r = r.badge(badge(Some(&icons::LAYOUT_GRID), session, BadgeTone::Neutral, ui));
    }
    let address = text(s.host_address(host))
        .font(mono(12.5, 400.0))
        .color(ui.text_muted)
        .truncate();
    let open = s
        .open_session_for(id)
        .and_then(|sid| s.sessions.iter().find(|x| x.id == sid));
    r = match open {
        Some(sess) => r.detail_el(
            col()
                .w_full()
                .gap(3.0)
                .child(address)
                .child(status_label(sess.status, ui)),
        ),
        None => r.detail_el(address),
    };
    r.trailing(
        icon_button(
            format!("host-more/{id}"),
            &icons::MORE_VERTICAL,
            format!("More for {}", host.label),
            ui,
        )
        .on_press(move |s: &mut State| s.open_host_menu(id)),
    )
    .build()
    .on_press_tx(move |s: &mut State, tx| s.connect_or_show(id, tx))
    .on_secondary_press(move |s: &mut State, _, _| s.open_host_menu(id))
}

/// "Connect to user@host:port" for an address typed in the search field.
pub fn quick_row(quick: &QuickConnect, ui: &Ui) -> El {
    let target = quick.target.clone();
    pressable(
        row()
            .key("quick-connect")
            .w_full()
            .min_h(60.0)
            .px(GUTTER)
            .py(10.0)
            .gap(12.0)
            .items_center()
            .label(quick.title.clone()),
        ui,
    )
    .on_press_tx(move |s: &mut State, tx| s.connect_quick_target(target.clone(), tx))
    .child(icon_tile(&icons::ZAP, ui.accent, ui))
    .child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(3.0)
            .child(text(quick.action).font(ts(15.0, 600.0)).color(ui.text))
            .child(
                text(quick.address.clone())
                    .font(mono(13.0, 400.0))
                    .color(ui.text)
                    .wrap_anywhere(),
            )
            .child(
                text("Saved to your hosts when you connect")
                    .font(ts(13.0, 400.0))
                    .color(ui.text_muted)
                    .wrap(),
            ),
    )
    .child(icon_el(&icons::CHEVRON_RIGHT, 18.0, ui.text_subtle))
}
