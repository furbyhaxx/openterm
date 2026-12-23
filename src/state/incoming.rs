//! Links and shares from other apps. Nothing connects, types or uploads before the user says
//! where it should go, and the answer is bound to that one session.

use std::sync::Arc;

use hobel::{SharedContent, Tx};
use openterm_core::{parse_quick_connect, QuickConnectTarget};
use openterm_ssh::SftpClient;
use uuid::Uuid;

use super::overlays::{ActionSheet, Confirm};
use super::{ConnectionStatus, State};

fn describe(target: &QuickConnectTarget) -> String {
    let user = target
        .username
        .as_ref()
        .map(|u| format!("{u}@"))
        .unwrap_or_default();
    match target.port {
        22 => format!("{user}{}", target.hostname),
        port => format!("{user}{}:{port}", target.hostname),
    }
}

/// Android may hand over the number of a file in its media store where the name belongs.
fn shared_name(name: &str, mime: Option<&str>) -> String {
    if name.chars().any(|c| !c.is_ascii_digit()) {
        return name.to_owned();
    }
    let extension = match mime.and_then(|m| m.split_once('/')) {
        Some(("text", "plain")) => "txt",
        Some((_, kind)) if kind.len() <= 4 && kind.chars().all(|c| c.is_ascii_alphanumeric()) => kind,
        _ => "bin",
    };
    format!("shared.{extension}")
}

impl State {
    pub fn handle_open_url(&mut self, url: &str, tx: &mut Tx) {
        if url.starts_with("openterm:") {
            if !crate::app_shortcuts::handle(self, url, tx) {
                self.notify_error("This OpenTerm link is invalid.");
            }
            return;
        }
        let target = match parse_quick_connect(url) {
            Ok(target) => target,
            Err(e) => {
                self.notify_error(format!("This link can't be opened: {e}"));
                return;
            }
        };
        let (verb, what) = if target.protocol == "sftp" {
            ("Browse files", "browse files on")
        } else {
            ("Connect", "open a terminal on")
        };
        self.ask_confirm(Confirm::new(
            format!("{verb}?"),
            format!("A link wants to {what} {}.", describe(&target)),
            verb,
            move |s, tx| {
                let target = target.clone();
                s.leaving(tx, move |s, tx| s.connect_target(target.clone(), tx));
            },
        ));
    }

    pub fn handle_received_share(&mut self, shared: SharedContent, _tx: &mut Tx) {
        if let Some(text) = shared.text() {
            self.offer_shared_text(text.to_owned());
        } else if let Some(file) = shared.files().first() {
            let name = shared_name(file.name(), shared.mime());
            match file.read_bytes() {
                Ok(bytes) => self.offer_shared_file(name, bytes.into()),
                Err(e) => self.notify_error(format!("The shared file can't be read: {e}")),
            }
        }
    }

    fn offer_shared_text(&mut self, text: String) {
        let preview: String = text.chars().take(80).collect();
        let text: Arc<str> = text.into();
        let mut sheet = ActionSheet::new("Shared text").detail(preview);
        for (id, title) in self.connected_sessions() {
            let text = Arc::clone(&text);
            sheet = sheet.item(
                &hobel_icons::TERMINAL,
                format!("Paste into {title}"),
                move |s, tx| {
                    let text = Arc::clone(&text);
                    s.leaving(tx, move |s, tx| {
                        s.show_session(id);
                        s.paste_into(id, &text, tx);
                    });
                },
            );
        }
        let names_a_host = text.contains('@') || text.trim_start().starts_with("ssh ");
        if names_a_host && let Ok(target) = parse_quick_connect(&text) {
            sheet = sheet.item(
                &hobel_icons::SERVER,
                format!("Connect to {}", describe(&target)),
                move |s, tx| {
                    let target = target.clone();
                    s.leaving(tx, move |s, tx| s.connect_target(target.clone(), tx));
                },
            );
        }
        if sheet.items.is_empty() {
            self.notify("Connect to a host first, then share the text again.");
            return;
        }
        self.open_actions(sheet);
    }

    fn offer_shared_file(&mut self, name: String, bytes: Arc<[u8]>) {
        let mut sheet = ActionSheet::new(name.clone());
        let key = std::str::from_utf8(&bytes).ok().filter(|t| t.contains("PRIVATE KEY-----")).map(str::to_owned);
        if let Some(pem) = key {
            let name = name.clone();
            sheet = sheet.item(&hobel_icons::KEY, "Add to the keychain", move |s, tx| {
                let (name, pem) = (name.clone(), pem.clone());
                s.leaving(tx, move |s, _| s.fill_key_import(&name, pem.clone()));
            });
        }
        let sessions = self.connected_sessions();
        if !sessions.is_empty() {
            sheet = sheet.detail("An upload goes to /tmp on the server and its path is typed into the terminal.");
        }
        for (id, title) in sessions {
            let (name, bytes) = (name.clone(), Arc::clone(&bytes));
            sheet = sheet.item(&hobel_icons::UPLOAD, format!("Upload to {title}"), move |s, tx| {
                let (name, bytes) = (name.clone(), Arc::clone(&bytes));
                s.leaving(tx, move |s, _| {
                    s.show_session(id);
                    s.upload_shared_file(id, name.clone(), Arc::clone(&bytes));
                });
            });
        }
        if sheet.items.is_empty() {
            self.notify("Connect to a host first, then share the file again.");
            return;
        }
        self.open_actions(sheet);
    }

    fn connected_sessions(&self) -> Vec<(Uuid, String)> {
        self.sessions
            .iter()
            .filter(|s| s.status == ConnectionStatus::Connected && s.host_id.is_some())
            .map(|s| (s.id, s.title.clone()))
            .collect()
    }

    fn paste_into(&mut self, id: Uuid, text: &str, _tx: &mut Tx) {
        if let Some(sess) = self.sessions.iter().find(|s| s.id == id) {
            sess.send_bytes(openterm_term::encode_paste(text, sess.term.bracketed_paste()));
        }
    }

    fn upload_shared_file(&mut self, session: Uuid, name: String, bytes: Arc<[u8]>) {
        let host = self
            .sessions
            .iter()
            .find(|s| s.id == session)
            .and_then(|s| s.host_id)
            .and_then(|id| self.vault.hosts.iter().find(|h| h.id == id))
            .cloned();
        let (Some(host), Some(rt), Some(handle)) = (host, self.rt.clone(), self.handle.clone())
        else {
            return;
        };
        let spec = self.build_connect_spec(&host, 80, 24);
        self.notify(format!("Uploading {name}"));
        rt.spawn(async move {
            let uploaded = crate::session_service::during_transfer(async {
                let client = SftpClient::connect(&spec).await?;
                client.upload_temp_file(&name, &bytes).await
            })
            .await;
            handle.update_if(move |s, _| {
                match uploaded {
                    Ok(path) => {
                        if let Some(sess) = s.sessions.iter().find(|x| x.id == session) {
                            let quoted = openterm_zellij::shell_quote(&path);
                            sess.send_bytes(format!("{quoted} ").into_bytes());
                        }
                        s.notify_success(format!("Uploaded to {path}"));
                    }
                    Err(e) => s.notify_error(format!("The upload failed: {e}")),
                }
                true
            });
        });
    }
}

#[cfg(test)]
#[path = "incoming_tests.rs"]
mod tests;
