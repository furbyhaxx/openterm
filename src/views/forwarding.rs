//! The Forwards section: port forwards, whether they run, and the page that edits one.

mod editor;

use hobel::{col, row, text, El, Icon};
use hobel_icons as icons;
use openterm_core::{ForwardKind, PortForwardRule};

use super::library_parts::more_button;
use super::ui::{
    badge, button, empty_state, enabled, group, icon_button_colored, list_row, ts, BadgeTone, Tone,
};
use crate::state::library_ui::{ForwardState, ForwardWords};
use crate::state::pages::Page;
use crate::state::State;
use crate::theme::Ui;

pub fn forwarding_screen(s: &State, ui: &Ui) -> El {
    let add = super::ui::icon_button("forward-add", &icons::PLUS, "New forward", ui)
        .on_press(|s: &mut State| s.open_forward_editor(None));
    let rules = &s.vault.port_forwards;
    let running = rules
        .iter()
        .filter(|r| s.forward_state(r.id) == ForwardState::Running)
        .count();
    let detail = match (rules.len(), running) {
        (0, _) => None,
        (n, 0) => Some(format!("{n} {}", if n == 1 { "forward" } else { "forwards" })),
        (n, r) => Some(format!("{n} {}, {r} running", if n == 1 { "forward" } else { "forwards" })),
    };
    super::vault::section_screen(s, detail, vec![add], forwarding_body(s, ui), ui)
}

fn forwarding_body(s: &State, ui: &Ui) -> Vec<El> {
    let rules = &s.vault.port_forwards;
    if rules.is_empty() {
        let (body, actions) = if s.vault.hosts.is_empty() {
            ("A forward goes through one of your hosts. Add a host first.", Vec::new())
        } else {
            (
                "Make a service on a server reachable from this device, or the other way round.",
                vec![button("forward-empty-new", "New forward", Tone::Primary, ui)
                    .on_press(|s: &mut State| s.open_forward_editor(None))],
            )
        };
        return vec![empty_state(
            "forwards-empty",
            &icons::ARROW_UP_DOWN,
            "No port forwards",
            body,
            actions,
            ui,
        )];
    }
    vec![group(rules.iter().map(|r| forward_row(s, r, ui)), ui)]
}

fn kind_glyph(kind: ForwardKind) -> &'static Icon {
    match kind {
        ForwardKind::Local => &icons::ARROW_RIGHT,
        ForwardKind::Remote => &icons::ARROW_LEFT,
        ForwardKind::DynamicSocks5 => &icons::GLOBE,
    }
}

fn forward_row(s: &State, rule: &PortForwardRule, ui: &Ui) -> El {
    let id = rule.id;
    let host = s.vault.hosts.iter().find(|h| h.id == rule.host_id);
    let server = host.map_or("a removed host", |h| h.label.as_str());
    let state = s.forward_state(id);
    let (glyph, word, tone, why) = match &state {
        ForwardState::Running => (&icons::CHECK_CIRCLE_2, "Running", BadgeTone::Success, None),
        ForwardState::Starting => (&icons::REFRESH_CW, "Starting", BadgeTone::Accent, None),
        ForwardState::Stopped => (&icons::SQUARE, "Stopped", BadgeTone::Neutral, None),
        ForwardState::Failed(reason) => (&icons::ALERT_TRIANGLE, "Failed", BadgeTone::Danger, Some(reason.clone())),
    };
    let mut detail = col()
        .w_full()
        .gap(5.0)
        .child(text(ForwardWords::of(rule, server).line()).font(ts(13.0, 400.0)).color(ui.text_muted).wrap())
        .child(row().w_full().child(badge(Some(glyph), word, tone, ui)));
    if let Some(reason) = why {
        detail = detail.child(text(reason).font(ts(12.5, 400.0)).color(ui.text_muted).wrap());
    }
    let on = matches!(state, ForwardState::Running | ForwardState::Starting);
    let toggle = enabled(
        icon_button_colored(
            format!("forward-toggle/{id}"),
            if on { &icons::SQUARE } else { &icons::PLAY },
            format!("{} {}", if on { "Stop" } else { "Start" }, rule.label),
            if on { ui.danger } else { ui.success },
            ui,
        )
        .on_press(move |s: &mut State| s.toggle_forward(id)),
        host.is_some() || on,
    );
    list_row(format!("fwd/{id}"), rule.label.clone(), ui)
        .leading(super::ui::icon_tile(
            kind_glyph(rule.kind),
            if state == ForwardState::Running { ui.success } else { ui.accent },
            ui,
        ))
        .detail_el(detail)
        .trailing(toggle)
        .trailing(
            more_button(format!("forward-more/{id}"), format!("More for {}", rule.label), ui)
                .on_press(move |s: &mut State| s.forward_actions(id)),
        )
        .build()
        .on_press(move |s: &mut State| s.open_forward_editor(Some(id)))
        .on_secondary_press(move |s: &mut State, _, _| s.forward_actions(id))
}

/// The pages of this feature.
pub fn page(s: &State, _page: Page, ui: &Ui) -> El {
    editor::forward_editor_page(s, ui)
}
