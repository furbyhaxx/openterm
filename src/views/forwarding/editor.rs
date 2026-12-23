use hobel::{col, row, text, El};
use hobel_icons as icons;
use openterm_core::ForwardKind;

use crate::state::library_ui::{kind_note, ForwardEditor, ForwardIssues, ForwardWords};
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{
    button, callout, card, choice_row, form_field, group, icon_el, icon_text_button, mono, page, page_header,
    pick_field, switch_row, ts, BadgeTone, Tone,
};

const KINDS: [ForwardKind; 3] = [ForwardKind::Local, ForwardKind::Remote, ForwardKind::DynamicSocks5];

pub fn forward_editor_page(s: &State, ui: &Ui) -> El {
    let ed = &s.library.forwards.editor;
    let existing = ed.existing;
    let issues = if ed.tried {
        ed.check(&s.vault.port_forwards, &s.vault.hosts).err().unwrap_or_default()
    } else {
        ForwardIssues::default()
    };
    let save = button("forward-save", "Save", Tone::Primary, ui).on_press(|s: &mut State| s.save_forward());
    let header = page_header(if existing.is_some() { "Edit forward" } else { "New forward" }, None, vec![save], ui);

    let mut body = Vec::new();
    if s.vault.hosts.is_empty() {
        body.push(callout(
            &icons::ALERT_TRIANGLE,
            "A forward goes through one of your hosts. Add a host first.",
            BadgeTone::Warning,
            ui,
        ));
    }
    let labels: Vec<&str> = KINDS.iter().map(|k| crate::state::library_ui::kind_name(*k)).collect();
    body.push(group(
        [choice_row(
            "Type",
            Some(kind_note(ed.kind)),
            &labels,
            KINDS.iter().position(|k| *k == ed.kind).unwrap_or(0),
            ui,
            |s, i, _| {
                if let Some(kind) = KINDS.get(i) {
                    s.library.forwards.editor.kind = *kind;
                }
            },
        )],
        ui,
    ));
    body.push(diagram(s, ed, ui));

    let server = ed
        .host_id
        .and_then(|id| s.vault.hosts.iter().find(|h| h.id == id))
        .map_or_else(|| "Choose a server".to_owned(), |h| h.label.clone());
    let mut route = card(ui)
        .child(
            form_field("fwd-label", "Name", &ed.label, ui, |s| &mut s.library.forwards.editor.label)
                .placeholder("Optional, such as Grafana")
                .build(),
        )
        .child(
            pick_field("fwd-host", "Server", server, Some(&icons::SERVER), ui)
                .on_press(|s: &mut State| s.pick_forward_host()),
        );
    if let Some(why) = &issues.host {
        route = route.child(text(why.clone()).font(ts(12.5, 400.0)).color(ui.danger).wrap());
    }
    body.push(route);

    let (bind_title, bind_help) = match ed.kind {
        ForwardKind::Remote => (
            "Opens on the server",
            "127.0.0.1 keeps the port private to the server. 0.0.0.0 opens it to the server's network.",
        ),
        _ => (
            "Opens on this device",
            "127.0.0.1 keeps the port private to this device. 0.0.0.0 shares it with your network.",
        ),
    };
    let mut ends = card(ui)
        .child(text(bind_title).font(ts(14.0, 600.0)).color(ui.text))
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_start()
                .child(
                    form_field("fwd-bind-host", "Address", &ed.bind_host, ui, |s| {
                        &mut s.library.forwards.editor.bind_host
                    })
                    .mono()
                    .error(issues.bind_host.clone())
                    .build()
                    .grow(1.0)
                    .min_w(0.0),
                )
                .child(
                    form_field("fwd-bind-port", "Port", &ed.bind_port, ui, |s| &mut s.library.forwards.editor.bind_port)
                        .mono()
                        .placeholder("8080")
                        .error(issues.bind_port.clone())
                        .build()
                        .w(120.0),
                ),
        )
        .child(text(bind_help).font(ts(12.5, 400.0)).color(ui.text_subtle).wrap());
    if ed.kind != ForwardKind::DynamicSocks5 {
        let target_title = match ed.kind {
            ForwardKind::Remote => "Leads to, as seen from this device",
            _ => "Leads to, as seen from the server",
        };
        ends = ends
            .child(text(target_title).font(ts(14.0, 600.0)).color(ui.text).mt(4.0))
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .items_start()
                    .child(
                        form_field("fwd-target-host", "Address", &ed.target_host, ui, |s| {
                            &mut s.library.forwards.editor.target_host
                        })
                        .mono()
                        .placeholder("localhost")
                        .error(issues.target_host.clone())
                        .build()
                        .grow(1.0)
                        .min_w(0.0),
                    )
                    .child(
                        form_field("fwd-target-port", "Port", &ed.target_port, ui, |s| {
                            &mut s.library.forwards.editor.target_port
                        })
                        .mono()
                        .placeholder("3000")
                        .error(issues.target_port.clone())
                        .build()
                        .w(120.0),
                    ),
            );
    }
    body.push(ends);
    body.push(group(
        [switch_row(
            "fwd-auto",
            "Start automatically",
            Some("Starts this forward each time OpenTerm opens."),
            ed.auto_start,
            ui,
            |s, _| s.library.forwards.editor.auto_start = !s.library.forwards.editor.auto_start,
        )],
        ui,
    ));
    if let Some(id) = existing {
        body.push(
            icon_text_button("forward-delete", &icons::TRASH_2, "Delete forward", Tone::Danger, ui)
                .on_press(move |s: &mut State| s.delete_forward(id)),
        );
    }
    page("forward-editor", header, body, ui)
}

/// The path a connection takes, as three stops.
fn diagram(s: &State, ed: &ForwardEditor, ui: &Ui) -> El {
    let server = ed
        .host_id
        .and_then(|id| s.vault.hosts.iter().find(|h| h.id == id))
        .map_or("the server", |h| h.label.as_str());
    let or = |edit: &str, fallback: &str| {
        if edit.trim().is_empty() { fallback.to_owned() } else { edit.trim().to_owned() }
    };
    let words = ForwardWords {
        kind: ed.kind,
        bind_host: ed.bind_host.text.trim(),
        bind_port: or(&ed.bind_port.text, "port"),
        server,
        target_host: ed.target_host.text.trim(),
        target_port: or(&ed.target_port.text, "port"),
    };
    let [from, via, to] = words.nodes();
    let node = |text_: String| {
        row()
            .min_w(0.0)
            .px(10.0)
            .py(8.0)
            .radius(10.0)
            .fill(ui.surface_elevated)
            .center()
            .child(text(text_).font(mono(12.0, 500.0)).color(ui.text).truncate())
    };
    let path = if ui.wide {
        let arrow = || icon_el(&icons::ARROW_RIGHT, 16.0, ui.text_subtle);
        row()
            .w_full()
            .gap(6.0)
            .items_center()
            .child(node(from).grow(1.0))
            .child(arrow())
            .child(node(via).grow(1.0))
            .child(arrow())
            .child(node(to).grow(1.0))
    } else {
        let arrow = || row().w_full().center().child(icon_el(&icons::ARROW_DOWN, 16.0, ui.text_subtle));
        col()
            .w_full()
            .gap(4.0)
            .child(node(from).w_full())
            .child(arrow())
            .child(node(via).w_full())
            .child(arrow())
            .child(node(to).w_full())
    };
    card(ui).key("forward-diagram").child(path)
}
