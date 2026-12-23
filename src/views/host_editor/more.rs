//! The host editor's sections that start folded: connection, terminal, files, variables, notes.

use hobel::{row, text, El};
use hobel_icons as icons;
use openterm_core::find_theme;

use super::parts::{bare_input, foldable, theme_cards};
use crate::state::hosts_ui::{FormSection, HostFormErrors, StartUp, ZellijMode};
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{
    form_area, form_field, icon_button, icon_text_button, pick_field, switch_row, ts, Tone,
};

pub fn connection(s: &State, errors: &HostFormErrors, ui: &Ui) -> El {
    let form = &s.hosts_ui.host;
    let (i, v) = (&form.inputs, &form.values);
    let jump = v
        .jump_host_id
        .and_then(|id| s.vault.hosts.iter().find(|h| h.id == id))
        .map(|h| h.label.clone());
    let snippet = v
        .startup_snippet_id
        .and_then(|id| s.vault.snippets.iter().find(|x| x.id == id))
        .map(|x| x.label.clone());

    let mut summary = Vec::new();
    if let Some(j) = &jump {
        summary.push(format!("Via {j}"));
    } else if !i.proxy_jump.text.trim().is_empty() {
        summary.push(format!("Via {}", i.proxy_jump.text.trim()));
    }
    if !i.socks5.text.trim().is_empty() {
        summary.push(format!("SOCKS5 {}", i.socks5.text.trim()));
    }
    summary.push(format!("Keepalive {} s", v.keepalive));
    if v.forward_agent {
        summary.push("Agent forwarding".to_owned());
    }
    match v.startup {
        StartUp::Nothing => {}
        StartUp::Snippet => summary.extend(snippet.as_ref().map(|n| format!("Runs {n}"))),
        StartUp::Command => summary.push("Runs a command".to_owned()),
    }

    let mut body = vec![
        pick_field(
            "he-jump",
            "Jump host",
            jump.unwrap_or_else(|| "No jump host".to_owned()),
            Some(&icons::SERVER),
            ui,
        )
        .on_press(|s: &mut State| s.pick_jump_host()),
        form_field("he-proxy", "Jump chain", &i.proxy_jump, ui, |s| &mut s.hosts_ui.host.inputs.proxy_jump)
            .mono()
            .placeholder("user@bastion.example.com:22")
            .help("Hops to go through, separated by commas. Used when no jump host is picked above.")
            .error(errors.proxy_jump.as_deref())
            .build(),
        form_field("he-socks", "SOCKS5 proxy", &i.socks5, ui, |s| &mut s.hosts_ui.host.inputs.socks5)
            .mono()
            .placeholder("127.0.0.1:1080")
            .help("Reach the server through this proxy.")
            .error(errors.socks5.as_deref())
            .build(),
        pick_field(
            "he-keepalive",
            "Keepalive",
            format!("Every {} seconds", v.keepalive),
            Some(&icons::TIMER),
            ui,
        )
        .on_press(|s: &mut State| s.pick_keepalive()),
        pick_field(
            "he-startup",
            "Run on connect",
            match v.startup {
                StartUp::Nothing => "Nothing",
                StartUp::Snippet => "A snippet",
                StartUp::Command => "A command",
            },
            Some(&icons::PLAY),
            ui,
        )
        .on_press(|s: &mut State| s.pick_startup()),
    ];
    match v.startup {
        StartUp::Nothing => {}
        StartUp::Snippet => body.push(
            pick_field(
                "he-snippet",
                "Snippet",
                snippet.unwrap_or_else(|| "Choose a snippet".to_owned()),
                Some(&icons::CODE),
                ui,
            )
            .on_press(|s: &mut State| s.pick_snippet()),
        ),
        StartUp::Command => body.push(
            form_field("he-command", "Command", &i.startup_command, ui, |s| {
                &mut s.hosts_ui.host.inputs.startup_command
            })
            .mono()
            .placeholder("tmux attach || tmux new")
            .help("Typed into the shell right after it opens.")
            .build(),
        ),
    }
    let mut rows = Vec::new();
    if cfg!(not(target_os = "android")) {
        rows.push(switch_row(
            "he-agent",
            "Forward the SSH agent",
            Some("Lets the server use the keys of your local ssh-agent. Only for servers you trust."),
            v.forward_agent,
            ui,
            |s: &mut State, _| s.hosts_ui.host.values.forward_agent = !s.hosts_ui.host.values.forward_agent,
        ));
    }
    foldable(
        FormSection::Connection,
        "Connection",
        summary.join(" · "),
        form.is_open(FormSection::Connection),
        body,
        rows,
        ui,
    )
}

pub fn terminal(s: &State, ui: &Ui) -> El {
    let form = &s.hosts_ui.host;
    let (i, v) = (&form.inputs, &form.values);
    let theme = v.theme_id.as_deref().map(|id| find_theme(id).name);
    let mut summary = vec![theme.map_or_else(|| "App theme".to_owned(), str::to_owned)];
    if let Some(n) = v.font_size {
        summary.push(format!("{n} pt"));
    }
    if v.zellij != ZellijMode::Default {
        summary.push(format!("Zellij {}", zellij_word(v.zellij).to_lowercase()));
    }
    let mut body = vec![
        text("Theme").font(ts(13.0, 600.0)).color(ui.text_muted).wrap(),
        theme_cards(
            "he-theme",
            v.theme_id.as_deref(),
            |s, id| s.hosts_ui.host.values.theme_id = id,
            ui,
        ),
        pick_field(
            "he-font",
            "Font size",
            v.font_size.map_or_else(|| "App default".to_owned(), |n| format!("{n} pt")),
            Some(&icons::TYPE),
            ui,
        )
        .on_press(|s: &mut State| s.pick_font_size()),
        pick_field(
            "he-zellij",
            "Zellij",
            zellij_word(v.zellij),
            Some(&icons::LAYOUT_GRID),
            ui,
        )
        .on_press(|s: &mut State| s.pick_host_zellij()),
    ];
    if v.zellij == ZellijMode::Attach {
        body.push(
            form_field("he-zellij-session", "Session name", &i.zellij_session, ui, |s| {
                &mut s.hosts_ui.host.inputs.zellij_session
            })
            .placeholder("main")
            .help("Attaches to this session when connecting, or creates it.")
            .build(),
        );
    }
    foldable(
        FormSection::Terminal,
        "Terminal",
        summary.join(" · "),
        form.is_open(FormSection::Terminal),
        body,
        Vec::new(),
        ui,
    )
}

fn zellij_word(mode: ZellijMode) -> &'static str {
    match mode {
        ZellijMode::Default => "Default",
        ZellijMode::Off => "Off",
        ZellijMode::Attach => "Attach to a session",
        ZellijMode::Picker => "Ask each time",
    }
}

pub fn files(s: &State, ui: &Ui) -> El {
    let form = &s.hosts_ui.host;
    let path = form.inputs.sftp_path.text.trim();
    foldable(
        FormSection::Files,
        "Files",
        if path.is_empty() { "Starts in the home folder".to_owned() } else { format!("Starts in {path}") },
        form.is_open(FormSection::Files),
        vec![form_field("he-sftp", "Start folder", &form.inputs.sftp_path, ui, |s| {
            &mut s.hosts_ui.host.inputs.sftp_path
        })
        .mono()
        .placeholder("/home/user")
        .help("The file browser opens here. Leave empty for the home folder.")
        .build()],
        Vec::new(),
        ui,
    )
}

pub fn environment(s: &State, errors: &HostFormErrors, ui: &Ui) -> El {
    let form = &s.hosts_ui.host;
    let named = form.env.iter().filter(|r| !r.name.text.trim().is_empty()).count();
    let summary = match named {
        0 => "None".to_owned(),
        1 => "1 variable".to_owned(),
        n => format!("{n} variables"),
    };
    let mut body = Vec::new();
    for (at, var) in form.env.iter().enumerate() {
        let mut line = row().w_full().gap(8.0).items_center();
        line = line
            .child(
                bare_input(format!("he-env-name/{at}"), "Variable name", "NAME", &var.name, true, ui, move |s| {
                    &mut s.hosts_ui.host.env[at].name
                })
                .grow(1.0)
                .min_w(0.0),
            )
            .child(
                bare_input(format!("he-env-value/{at}"), "Value", "value", &var.value, true, ui, move |s| {
                    &mut s.hosts_ui.host.env[at].value
                })
                .grow(1.0)
                .min_w(0.0),
            )
            .child(
                icon_button(format!("he-env-remove/{at}"), &icons::X, "Remove variable", ui)
                    .on_press(move |s: &mut State| s.remove_env_row(at)),
            );
        body.push(line);
        if let Some(Some(message)) = errors.env.get(at) {
            body.push(text(message.clone()).font(ts(12.5, 400.0)).color(ui.danger).wrap());
        }
    }
    body.push(
        icon_text_button("he-env-add", &icons::PLUS, "Add variable", Tone::Neutral, ui)
            .on_press(|s: &mut State| s.hosts_ui.host.add_env_row()),
    );
    body.push(
        text("Sent when the shell opens. A server only accepts the names its AcceptEnv setting allows.")
            .font(ts(13.0, 400.0))
            .color(ui.text_muted)
            .wrap(),
    );
    foldable(
        FormSection::Environment,
        "Environment variables",
        summary,
        form.is_open(FormSection::Environment),
        body,
        Vec::new(),
        ui,
    )
}

pub fn notes(s: &State, ui: &Ui) -> El {
    let form = &s.hosts_ui.host;
    let first = form.inputs.notes.text.lines().next().unwrap_or_default().trim();
    foldable(
        FormSection::Notes,
        "Notes",
        if first.is_empty() { "None".to_owned() } else { first.to_owned() },
        form.is_open(FormSection::Notes),
        vec![form_area(
            "he-notes",
            "Notes",
            "Anything worth remembering about this host",
            &form.inputs.notes,
            4,
            ui,
            |s| &mut s.hosts_ui.host.inputs.notes,
        )],
        Vec::new(),
        ui,
    )
}
