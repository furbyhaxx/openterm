//! Finding SSH servers on the local network.

use hobel::{col, row, text, El};
use hobel_icons as icons;
use openterm_ssh::LanHost;

use crate::state::host_actions::found_label;

use crate::state::hosts_ui::ScanPhase;
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{
    badge, button, callout, group, icon_button, icon_text_button, icon_tile, list_row, mono, page, page_header,
    section_label, spinner, ts, BadgeTone, Tone,
};

pub fn discovery_page(s: &State, ui: &Ui) -> El {
    let scan = &s.hosts_ui.scan;
    let detail = (!scan.nets.is_empty()).then(|| scan.nets_label());
    let header = page_header("Find hosts", detail, Vec::new(), ui);
    let mut body = vec![status(s, ui)];
    if !scan.found.is_empty() {
        body.push(
            col()
                .w_full()
                .gap(8.0)
                .child(section_label(format!("Found · {}", scan.found.len()), ui))
                .child(group(scan.found.iter().map(|f| found_row(s, f, ui)), ui)),
        );
    }
    body.push(
        text("Only servers that answer on port 22 are listed. They may not accept your login.")
            .font(crate::views::ui::ts(13.0, 400.0))
            .color(ui.text_subtle)
            .wrap(),
    );
    page("discovery", header, body, ui)
}

/// What the scan is doing, with the button for what can be done next.
fn status(s: &State, ui: &Ui) -> El {
    let scan = &s.hosts_ui.scan;
    let found = scan.found.len();
    let count = match found {
        0 => "No SSH servers found".to_owned(),
        1 => "1 SSH server found".to_owned(),
        n => format!("{n} SSH servers found"),
    };
    let again = || {
        button("scan-again", "Scan again", Tone::Neutral, ui)
            .w_full()
            .on_press(|s: &mut State| s.start_scan())
    };
    match &scan.phase {
        ScanPhase::Idle => crate::views::ui::card(ui)
            .child(text("Look for SSH servers on the networks this device is on.").font(crate::views::ui::ts(14.0, 400.0)).color(ui.text_muted).wrap())
            .child(button("scan-start", "Scan", Tone::Primary, ui).w_full().on_press(|s: &mut State| s.start_scan())),
        ScanPhase::Scanning => crate::views::ui::card(ui)
            .key("scan-running")
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .items_center()
                    .child(spinner(22.0, ui))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(format!("Scanning {}", scan.nets_label())).font(crate::views::ui::ts(15.0, 600.0)).color(ui.text).wrap())
                            .child(text(count).font(crate::views::ui::ts(13.0, 400.0)).color(ui.text_muted)),
                    ),
            )
            .child(button("scan-cancel", "Stop", Tone::Neutral, ui).w_full().on_press(|s: &mut State| s.cancel_scan())),
        ScanPhase::Done { stopped } => crate::views::ui::card(ui)
            .key("scan-done")
            .child(
                col()
                    .gap(2.0)
                    .child(text(count).font(crate::views::ui::ts(15.0, 600.0)).color(ui.text))
                    .child(
                        text(if *stopped {
                            format!("Stopped early on {}.", scan.nets_label())
                        } else {
                            format!("Looked at {}.", scan.nets_label())
                        })
                        .font(crate::views::ui::ts(13.0, 400.0))
                        .color(ui.text_muted)
                        .wrap(),
                    ),
            )
            .child(again()),
        ScanPhase::NoNetwork => col()
            .key("scan-no-network")
            .w_full()
            .gap(12.0)
            .child(callout(
                &icons::WIFI_OFF,
                "This device is not on a private network. Join your Wi-Fi or connect a cable, then scan again.",
                BadgeTone::Warning,
                ui,
            ))
            .child(again()),
        ScanPhase::Failed(message) => col()
            .key("scan-failed")
            .w_full()
            .gap(12.0)
            .child(callout(&icons::ALERT_TRIANGLE, message.clone(), BadgeTone::Danger, ui))
            .child(again()),
    }
}

fn found_row(s: &State, found: &LanHost, ui: &Ui) -> El {
    let addr = found.addr;
    let saved = s.saved_host_for(found).is_some();
    let mut detail = col().w_full().gap(2.0).child(
        text(addr.to_string())
            .font(mono(12.5, 400.0))
            .color(ui.text_muted)
            .truncate(),
    );
    if let Some(software) = found.banner.as_deref().and_then(software) {
        detail = detail.child(text(software).font(ts(12.0, 400.0)).color(ui.text_subtle).truncate());
    }
    let mut r = list_row(format!("found/{addr}"), found_label(found), ui)
        .leading(icon_tile(&icons::SERVER, ui.accent, ui))
        .detail_el(detail);
    r = if saved {
        r.trailing(badge(Some(&icons::CHECK), "Saved", BadgeTone::Success, ui))
    } else {
        r.trailing(
            icon_text_button(format!("found-add/{addr}"), &icons::PLUS, "Add", Tone::Neutral, ui)
                .on_press(move |s: &mut State| s.add_found_host(addr)),
        )
    };
    r.trailing(
        icon_button(format!("found-connect/{addr}"), &icons::TERMINAL, format!("Connect to {addr}"), ui)
            .on_press_tx(move |s: &mut State, tx| s.connect_found_host(addr, tx)),
    )
    .build_static()
}

/// `OpenSSH_9.9 Ubuntu-3` out of `SSH-2.0-OpenSSH_9.9 Ubuntu-3`.
fn software(banner: &str) -> Option<String> {
    let rest = banner.trim().strip_prefix("SSH-")?;
    let (_, software) = rest.split_once('-')?;
    let software = software.trim();
    (!software.is_empty()).then(|| software.to_owned())
}
