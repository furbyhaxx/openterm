use chrono::Utc;
use hobel::{FileDialogOptions, TextEdit, Tx};
use hobel_icons as icons;
use openterm_core::{KeyKind, SshKeyRecord};
use openterm_ssh::{generate_keypair, import_key_pem, KeyImportError};
use uuid::Uuid;

use super::join_names;
use crate::state::library_ui::{KeyDetail, KeyEditor, KeyMode, KEY_KINDS};
use crate::state::overlays::{ActionSheet, Confirm, PickItem, Picker};
use crate::state::pages::Page;
use crate::state::State;

/// Who signs in with a key.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct KeyUsers {
    pub hosts: Vec<(Uuid, String)>,
    pub logins: Vec<(Uuid, String)>,
}

/// Why a key could not be made or opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyFailure {
    PassphraseNeeded,
    WrongPassphrase,
    Other(String),
}

/// A new key or an opened one, ready to run on a worker thread.
pub struct KeyJob {
    mode: KeyMode,
    label: String,
    kind: KeyKind,
    pem: String,
    passphrase: Option<String>,
}

impl KeyJob {
    pub fn run(self) -> Result<SshKeyRecord, KeyFailure> {
        match self.mode {
            KeyMode::Generate => {
                generate_keypair(&self.label, self.kind)
                    .map(|generated| generated.record)
                    .map_err(|e| KeyFailure::Other(e.to_string()))
            }
            KeyMode::Import => {
                import_key_pem(&self.label, &self.pem, self.passphrase.as_deref()).map_err(|e| match e {
                    KeyImportError::PassphraseNeeded => KeyFailure::PassphraseNeeded,
                    KeyImportError::WrongPassphrase => KeyFailure::WrongPassphrase,
                    KeyImportError::Unsupported(why) => KeyFailure::Other(why),
                })
            }
        }
    }
}

fn looks_public(text: &str) -> bool {
    let text = text.trim_start();
    !text.contains("PRIVATE KEY")
        && ["ssh-", "ecdsa-", "sk-ssh-", "sk-ecdsa-"].iter().any(|p| text.starts_with(p))
}

fn suggested_file_name(kind: KeyKind) -> &'static str {
    match kind {
        KeyKind::Rsa => "id_rsa",
        KeyKind::EcdsaP256 | KeyKind::EcdsaP384 => "id_ecdsa",
        _ => "id_ed25519",
    }
}

impl State {
    pub fn key_users(&self, id: Uuid) -> KeyUsers {
        let via_login = |login: Option<Uuid>| {
            login.is_some_and(|l| self.vault.identities.iter().any(|i| i.id == l && i.key_id == Some(id)))
        };
        KeyUsers {
            hosts: self
                .vault
                .hosts
                .iter()
                .filter(|h| h.key_id == Some(id) || (h.key_id.is_none() && via_login(h.identity_id)))
                .map(|h| (h.id, h.label.clone()))
                .collect(),
            logins: self
                .vault
                .identities
                .iter()
                .filter(|i| i.key_id == Some(id))
                .map(|i| (i.id, i.label.clone()))
                .collect(),
        }
    }

    pub fn open_key_detail(&mut self, id: Uuid) {
        let Some(key) = self.vault.keys.iter().find(|k| k.id == id) else {
            return;
        };
        self.library.keys.detail = KeyDetail::open(key);
        self.open_page(Page::KeyDetail(id));
    }

    pub fn open_key_editor(&mut self, mode: KeyMode) {
        self.library.keys.editor = KeyEditor::new(mode);
        self.open_page(Page::KeyEditor);
    }

    /// Asks which type the new key has.
    pub fn pick_key_kind(&mut self) {
        let items = KEY_KINDS
            .iter()
            .map(|(kind, note)| PickItem::new(kind.label(), kind.label()).detail(*note).icon(&icons::KEY))
            .collect();
        let picker = Picker::new("Key type", items, |s, id, _| {
            if let Some((kind, _)) = KEY_KINDS.iter().find(|(k, _)| k.label() == id) {
                s.library.keys.editor.kind = *kind;
            }
        })
        .selected(self.library.keys.editor.kind.label());
        self.open_picker(picker);
    }

    /// What the plus button of the Keychain offers.
    pub fn open_keychain_add_sheet(&mut self) {
        self.open_actions(
            ActionSheet::new("Add to keychain")
                .item(&icons::KEY, "Generate key", |s, _| s.open_key_editor(KeyMode::Generate))
                .item(&icons::FILE_PLUS, "Import key file", |s, tx| s.pick_key_file(tx))
                .item(&icons::CLIPBOARD, "Paste key", |s, tx| s.paste_key(tx))
                .item(&icons::USER, "New login", |s, _| s.open_login_editor(None)),
        );
    }

    pub fn key_actions(&mut self, id: Uuid) {
        let Some(key) = self.vault.keys.iter().find(|k| k.id == id) else {
            return;
        };
        let public_key = key.public_key_openssh.clone();
        let sheet = ActionSheet::new(key.label.clone())
            .detail(key.kind.label())
            .item(&icons::PENCIL, "Open", move |s, _| s.open_key_detail(id))
            .item(&icons::COPY, "Copy public key", move |s, tx| {
                s.copy_text(public_key.clone(), "Public key copied.", tx);
            })
            .item(&icons::UPLOAD, "Install on a server…", move |s, _| s.ask_install_key(id))
            .danger_item(&icons::TRASH_2, "Delete key", move |s, _| s.ask_delete_key(id));
        self.open_actions(sheet);
    }

    pub fn pick_key_file(&mut self, tx: &mut Tx) {
        let _ = self;
        tx.pick_file(FileDialogOptions::default(), |s: &mut State, res, _| match res {
            Ok(Some(file)) => {
                let text = file.read_bytes().ok().and_then(|b| String::from_utf8(b).ok());
                match text {
                    Some(text) => s.fill_key_import(file.name(), text),
                    None => s.notify_error("That file is not text. Choose a private key file."),
                }
            }
            Ok(None) => {}
            Err(e) => s.notify_error(format!("The file could not be opened: {e}")),
        });
    }

    pub fn paste_key(&mut self, tx: &mut Tx) {
        self.open_key_editor(KeyMode::Import);
        self.read_key_from_clipboard(tx);
    }

    pub fn read_key_from_clipboard(&mut self, tx: &mut Tx) {
        let _ = self;
        tx.read_clipboard(|s: &mut State, content, _| {
            let text = content.text();
            if text.trim().is_empty() {
                s.notify("The clipboard has no text.");
            } else {
                s.library.keys.editor.pem = TextEdit::new(text);
            }
        });
    }

    /// Opens the new-key page on a private key that was read from a file.
    pub fn fill_key_import(&mut self, file_name: &str, text: String) {
        let mut editor = KeyEditor::new(KeyMode::Import);
        let stem = file_name.strip_suffix(".pem").or_else(|| file_name.strip_suffix(".key")).unwrap_or(file_name);
        editor.label = TextEdit::new(stem);
        editor.pem = TextEdit::new(text);
        self.library.keys.editor = editor;
        self.open_page(Page::KeyEditor);
    }

    /// Checks the new-key page and hands back the work, or says what is missing.
    pub fn start_key_job(&mut self) -> Option<KeyJob> {
        let editor = &mut self.library.keys.editor;
        if editor.busy {
            return None;
        }
        editor.error = None;
        editor.passphrase_error = None;
        let mut label = editor.label.text.trim().to_owned();
        let mut passphrase = None;
        if editor.mode == KeyMode::Import {
            let text = editor.pem.text.trim();
            if text.is_empty() {
                editor.error = Some("Paste a private key or choose a file.".into());
                return None;
            }
            if looks_public(text) {
                editor.error = Some("That is a public key. Import the private key instead.".into());
                return None;
            }
            if editor.asks_passphrase() {
                if editor.passphrase.text.is_empty() {
                    editor.needs_passphrase = true;
                    editor.passphrase_error = Some("Enter the passphrase this key is protected with.".into());
                    return None;
                }
                passphrase = Some(editor.passphrase.text.clone());
            }
            if label.is_empty() {
                label = "Imported key".into();
            }
        } else if label.is_empty() {
            label = format!("OpenTerm {}", editor.kind.label());
        }
        editor.busy = true;
        Some(KeyJob {
            mode: editor.mode,
            label,
            kind: editor.kind,
            pem: editor.pem.text.clone(),
            passphrase,
        })
    }

    pub fn save_key_editor(&mut self) {
        let Some(job) = self.start_key_job() else {
            return;
        };
        let Some(handle) = self.handle.clone() else {
            let result = job.run();
            self.finish_key_job(result);
            return;
        };
        let started = hobel::task::spawn("key-editor", move || {
            let result = job.run();
            handle.update_if(move |s, tx| {
                s.finish_key_job(result);
                if s.library.keys.editor.passphrase_error.is_some() {
                    tx.focus("key-pass", true);
                }
                tx.instant();
                true
            });
        });
        if started.is_err() {
            self.library.keys.editor.busy = false;
            self.library.keys.editor.error = Some("The work could not be started. Try again.".into());
        }
    }

    pub fn finish_key_job(&mut self, result: Result<SshKeyRecord, KeyFailure>) {
        let editor = &mut self.library.keys.editor;
        editor.busy = false;
        let importing = editor.mode == KeyMode::Import;
        match result {
            Ok(record) => {
                let id = record.id;
                self.vault.keys.push(record);
                self.persist_vault();
                self.library.keys.editor = KeyEditor::default();
                if self.page() == Some(Page::KeyEditor) {
                    self.close_page();
                }
                self.open_key_detail(id);
                self.notify_success(if importing { "Key imported." } else { "Key generated." });
            }
            Err(KeyFailure::PassphraseNeeded) => {
                editor.needs_passphrase = true;
                editor.passphrase_error = Some("This key is protected. Enter its passphrase.".into());
            }
            Err(KeyFailure::WrongPassphrase) => {
                editor.needs_passphrase = true;
                editor.passphrase_error = Some("That passphrase does not open the key.".into());
            }
            Err(KeyFailure::Other(why)) => {
                editor.error = Some(format!(
                    "The key could not be {}: {why}",
                    if importing { "imported" } else { "generated" }
                ));
            }
        }
    }

    /// Saves the name typed on the key page.
    pub fn rename_key(&mut self) {
        let detail = &self.library.keys.detail;
        let id = detail.id;
        let Some(label) = detail.renamed().map(str::to_owned) else {
            return;
        };
        let Some(key) = self.vault.keys.iter_mut().find(|k| k.id == id) else {
            return;
        };
        key.label = label;
        key.updated_at = Utc::now();
        self.library.keys.detail.mark_saved();
        self.persist_vault();
        self.notify_success("Name saved.");
    }

    pub fn ask_delete_key(&mut self, id: Uuid) {
        let Some(key) = self.vault.keys.iter().find(|k| k.id == id) else {
            return;
        };
        let users = self.key_users(id);
        let names: Vec<String> = users.hosts.iter().chain(&users.logins).map(|(_, n)| n.clone()).collect();
        let mut body = if names.is_empty() {
            "No host or login uses this key.".to_owned()
        } else {
            format!("{} will lose it and can no longer sign in with it.", join_names(&names))
        };
        if key.private_key_pem.is_some() {
            body.push_str(" The private key is removed from this vault and cannot be recovered, unless you exported it.");
        }
        let title = format!("Delete “{}”?", key.label);
        self.ask_confirm(Confirm::new(title, body, "Delete key", move |s, _| s.delete_key(id)).danger());
    }

    fn delete_key(&mut self, id: Uuid) {
        let Some(pos) = self.vault.keys.iter().position(|k| k.id == id) else {
            return;
        };
        let key = self.vault.keys.remove(pos);
        let now = Utc::now();
        for host in self.vault.hosts.iter_mut().filter(|h| h.key_id == Some(id)) {
            host.key_id = None;
            host.updated_at = now;
        }
        for login in self.vault.identities.iter_mut().filter(|i| i.key_id == Some(id)) {
            login.key_id = None;
            login.updated_at = now;
        }
        self.vault.mark_deleted("key", id);
        self.persist_vault();
        self.pages.retain(|p| *p != Page::KeyDetail(id));
        self.notify(format!("Deleted “{}”.", key.label));
    }

    pub fn ask_export_private_key(&mut self, id: Uuid) {
        if !self.vault.keys.iter().any(|k| k.id == id && k.private_key_pem.is_some()) {
            return;
        }
        self.ask_confirm(Confirm::new(
            "Export private key?",
            "Anyone who gets this key can sign in as you to every server that trusts it. Only put it somewhere you control.",
            "Export",
            move |s, _| s.open_export_sheet(id),
        ));
    }

    fn open_export_sheet(&mut self, id: Uuid) {
        let Some(key) = self.vault.keys.iter().find(|k| k.id == id) else {
            return;
        };
        let Some(pem) = key.private_key_pem.clone() else {
            return;
        };
        let protected = key.passphrase.is_some()
            || crate::state::library_ui::key_text_is_protected(&pem);
        let file_name = suggested_file_name(key.kind);
        let copy_pem = pem.clone();
        let sheet = ActionSheet::new("Export private key")
            .detail(if protected {
                "The key is protected by its passphrase."
            } else {
                "The key has no passphrase. Anyone with the file can use it."
            })
            .item(&icons::COPY, "Copy to clipboard", move |s, tx| {
                s.copy_secret(copy_pem.clone(), "Private key", tx);
            })
            .item(&icons::DOWNLOAD, "Save to a file…", move |_, tx| {
                let pem = pem.clone();
                let options = FileDialogOptions {
                    title: "Save private key".into(),
                    file_name: Some(file_name.into()),
                    ..FileDialogOptions::default()
                };
                tx.pick_save_file(options, move |s: &mut State, res, _| match res {
                    Ok(Some(file)) => match file.write_bytes(pem.as_bytes()) {
                        Ok(()) => {
                            restrict_to_owner(&file);
                            s.notify_success("Private key saved.");
                        }
                        Err(e) => s.notify_error(format!("The key could not be saved: {e}")),
                    },
                    Ok(None) => {}
                    Err(e) => s.notify_error(format!("The file could not be created: {e}")),
                });
            });
        self.open_actions(sheet);
    }

    /// Makes `host_id` sign in with the key.
    pub fn use_key_for_host(&mut self, key_id: Uuid, host_id: Uuid) {
        let Some(host) = self.vault.hosts.iter_mut().find(|h| h.id == host_id) else {
            return;
        };
        host.key_id = Some(key_id);
        host.updated_at = Utc::now();
        let name = host.label.clone();
        self.persist_vault();
        self.notify_success(format!("{name} now signs in with this key."));
    }

    pub fn open_known_host_menu(&mut self, id: Uuid) {
        let Some(entry) = self.vault.known_hosts.iter().find(|k| k.id == id) else {
            return;
        };
        let fingerprint = entry.fingerprint_sha256.clone();
        let sheet = ActionSheet::new(entry.host_pattern.clone())
            .detail(entry.fingerprint_sha256.clone())
            .item(&icons::COPY, "Copy fingerprint", move |s, tx| {
                s.copy_text(fingerprint.clone(), "Fingerprint copied.", tx);
            })
            .danger_item(&icons::TRASH_2, "Stop trusting this key", move |s, _| s.remove_known_host(id));
        self.open_actions(sheet);
    }

    pub fn remove_known_host(&mut self, id: Uuid) {
        let Some(pos) = self.vault.known_hosts.iter().position(|k| k.id == id) else {
            return;
        };
        let entry = self.vault.known_hosts.remove(pos);
        self.vault.mark_deleted("known_host", id);
        self.persist_vault();
        let text = format!("Removed {}.", entry.host_pattern);
        self.notify_action(text, "Undo", move |s, _| {
            let at = pos.min(s.vault.known_hosts.len());
            s.vault.known_hosts.insert(at, entry.clone());
            s.vault.unmark_deleted("known_host", id);
            s.persist_vault();
        });
    }
}

#[cfg(unix)]
fn restrict_to_owner(file: &hobel::FileHandle) {
    use std::os::unix::fs::PermissionsExt;
    if let Some(path) = file.path() {
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
}

#[cfg(not(unix))]
fn restrict_to_owner(_: &hobel::FileHandle) {}
