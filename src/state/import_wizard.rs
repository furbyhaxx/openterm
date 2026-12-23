//! The import wizard: connect to a server (or read this device), look for SSH material, let the
//! user pick, preview, and import. Nothing reaches the vault before the final confirmation.

use std::sync::Arc;

use hobel::TextEdit;
use openterm_core::{
    apply_import, decrypt_vault, preview_import, Host, ImportChoice, ImportKey, ImportSource,
    ImportSummary, ImportVault, SshKeyRecord, Vault,
};
use openterm_ssh::{
    connect_and_discover, discover, import_key_pem, load_ssh_key, DiscoverOptions, LocalFs,
    RemoteDiscovery, SshAuthMethod, SshConnectSpec, SshError, SshEvent,
};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use uuid::Uuid;

use super::pages::Page;
use super::types::PendingHostKeyPrompt;
use super::{MainTab, State, VaultSection};

/// `PendingHostKeyPrompt::session_id` of host key prompts raised by the wizard's connection.
pub const WIZARD_PROMPT_ID: Uuid = Uuid::nil();

const DEFAULT_PORT: &str = "22";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WizardStep {
    /// Where to look: server address and sign-in, or this device.
    #[default]
    Connect,
    /// What was found; the user ticks keys and vault bundles.
    Select,
    /// What the import will add; last chance to untick.
    Review,
    Done,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WizardSource {
    #[default]
    Server,
    ThisDevice,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WizardAuth {
    #[default]
    Password,
    Key,
    /// The keys in this device's own `~/.ssh` (desktop only).
    LocalKeys,
}

/// How the wizard signed in, kept so the server can be saved as a host afterwards.
#[derive(Clone, Debug)]
pub struct ServerLogin {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth: LoginAuth,
}

#[derive(Clone)]
pub enum LoginAuth {
    Password(String),
    Key {
        pem: String,
        passphrase: Option<String>,
    },
    LocalKeys,
}

impl std::fmt::Debug for LoginAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Password(_) => "LoginAuth::Password(..)",
            Self::Key { .. } => "LoginAuth::Key { .. }",
            Self::LocalKeys => "LoginAuth::LocalKeys",
        })
    }
}

/// A private key found on the machine, with the user's tick and passphrase.
#[derive(Clone, Debug, Default)]
pub struct KeyChoice {
    pub ticked: bool,
    pub passphrase: TextEdit,
    pub error: Option<String>,
}

/// A vault bundle found on the machine, with the user's tick.
#[derive(Clone, Debug, Default)]
pub struct VaultChoice {
    pub ticked: bool,
    pub error: Option<String>,
}

/// The review step: what the import would do and the last toggles.
#[derive(Clone, Debug)]
pub struct Review {
    pub source: ImportSource,
    pub summary: ImportSummary,
    pub choice: ImportChoice,
    /// Items the import adds with the current `choice`.
    pub selected_total: usize,
    pub save_server: bool,
    pub use_as_sync: bool,
    /// The key the wizard signed in with, parsed, to link to the saved server host.
    pub login_key: Option<SshKeyRecord>,
    /// Where the imported vault bundle lives relative to the account home, for the sync target.
    pub sync_path: Option<String>,
}

/// The slow part of the review step: key derivation and bundle decryption, ready to run on a
/// worker thread.
pub struct ReviewJobs {
    attempt: u64,
    /// `(index in the discovery, label, key text, passphrase)` per ticked key.
    keys: Vec<(usize, String, String, Option<String>)>,
    /// `(index in the discovery, bundle bytes)` per ticked vault bundle.
    vaults: Vec<(usize, Vec<u8>)>,
    vault_pass: String,
    /// The key the wizard signed in with: label, key text, passphrase.
    login_key: Option<(String, String, Option<String>)>,
}

/// What [`ReviewJobs::run`] found out.
pub struct Checked {
    keys: Vec<(usize, Result<SshKeyRecord, String>)>,
    vaults: Vec<(usize, Result<Vault, String>)>,
    login_key: Option<SshKeyRecord>,
}

impl ReviewJobs {
    /// Parses the ticked keys and decrypts the ticked bundles. Slow: call off the UI thread.
    pub fn run(self) -> (u64, Checked) {
        let keys = self
            .keys
            .into_iter()
            .map(|(i, label, pem, pass)| {
                let record = import_key_pem(label, &pem, pass.as_deref()).map_err(|e| {
                    if pass.is_some() {
                        "That passphrase does not unlock this key.".to_owned()
                    } else {
                        e.to_string()
                    }
                });
                (i, record)
            })
            .collect();
        let vaults = self
            .vaults
            .into_iter()
            .map(|(i, bytes)| {
                let vault = decrypt_vault(&bytes, &self.vault_pass)
                    .map_err(|_| "Wrong passphrase, or the bundle is damaged.".to_owned());
                (i, vault)
            })
            .collect();
        let login_key = self
            .login_key
            .and_then(|(label, pem, pass)| import_key_pem(label, &pem, pass.as_deref()).ok());
        (
            self.attempt,
            Checked {
                keys,
                vaults,
                login_key,
            },
        )
    }
}

#[derive(Debug, Default)]
pub struct ImportWizard {
    /// This device has a `~/.ssh` worth offering as a source.
    pub local_source: bool,
    pub step: WizardStep,
    pub source: WizardSource,
    pub auth: WizardAuth,
    pub host: TextEdit,
    pub port: TextEdit,
    pub user: TextEdit,
    pub password: TextEdit,
    pub key_text: TextEdit,
    pub key_passphrase: TextEdit,
    /// Name of the key file picked through the file dialog.
    pub key_file: Option<String>,
    /// Progress text while a connection or check is running.
    pub busy: Option<String>,
    pub error: Option<String>,
    pub found: Option<Arc<RemoteDiscovery>>,
    pub use_config: bool,
    pub use_known_hosts: bool,
    pub keys: Vec<KeyChoice>,
    pub vaults: Vec<VaultChoice>,
    pub vault_pass: TextEdit,
    pub vault_error: Option<String>,
    pub review: Option<Review>,
    pub done: Option<ImportSummary>,
    /// Plain-language lines about what else the import did, shown on the last step.
    pub done_notes: Vec<String>,
    /// What the machine is called in key labels and headers.
    pub server_label: String,
    pub login: Option<ServerLogin>,
    attempt: u64,
    task: Option<AbortHandle>,
}

impl ImportWizard {
    /// True when the Select step has something to review.
    pub fn has_selection(&self) -> bool {
        self.use_config
            || self.use_known_hosts
            || self.keys.iter().any(|k| k.ticked)
            || self.vaults.iter().any(|v| v.ticked)
    }

    fn reset(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        *self = Self {
            local_source: self.local_source,
            attempt: self.attempt + 1,
            port: TextEdit::new(DEFAULT_PORT),
            ..Self::default()
        };
    }
}

/// Turns a connection failure into a sentence a person can act on.
pub fn friendly_error(err: &SshError, host: &str, port: u16) -> String {
    match err {
        SshError::AuthFailed { user, host } => format!(
            "Sign-in failed for {user}@{host}. Check the username and the password or key."
        ),
        SshError::HostKeyRejected { .. } | SshError::HostKeyChanged { .. } => {
            "The server's host key was not trusted, so OpenTerm did not connect.".into()
        }
        SshError::Sftp(msg) => format!(
            "The server did not open an SFTP session ({msg}). OpenTerm reads files over SFTP, so SFTP must be enabled for this account."
        ),
        SshError::Ssh(msg) => {
            let low = msg.to_ascii_lowercase();
            if low.contains("unknown server key") {
                "The server's host key was not trusted, so OpenTerm did not connect.".into()
            } else if low.contains("timed out") {
                format!("{host}:{port} did not answer in time. Check the address and that the server is online.")
            } else if low.contains("refused") {
                format!("{host}:{port} refused the connection. Is SSH running on that port?")
            } else if low.contains("lookup")
                || low.contains("resolve")
                || low.contains("name or service")
                || low.contains("no address")
            {
                format!("Could not find a server named {host}.")
            } else if low.contains("unreachable") || low.contains("no route") {
                format!("{host} is not reachable from this device's network.")
            } else {
                msg.clone()
            }
        }
        other => other.to_string(),
    }
}

impl State {
    /// Opens the wizard on its first step, prefilled with the sync host when there is one.
    pub fn open_import_wizard(&mut self, source: WizardSource) {
        let sync_host = self
            .vault
            .sync
            .remote_host_id
            .and_then(|id| self.vault.hosts.iter().find(|h| h.id == id))
            .cloned();
        let w = &mut self.import_wizard;
        w.reset();
        w.source = source;
        if let Some(h) = sync_host {
            w.host = TextEdit::new(&h.hostname);
            w.port = TextEdit::new(h.port.to_string());
            w.user = TextEdit::new(&h.username);
        }
        self.open_page(Page::ImportWizard);
        if source == WizardSource::ThisDevice {
            self.wizard_scan_local();
        }
    }

    /// Opens the wizard on the Select step, as if a connection to `login` had just found `found`.
    pub(crate) fn open_wizard_with(&mut self, login: ServerLogin, found: RemoteDiscovery) {
        self.import_wizard.reset();
        self.import_wizard.server_label = format!("{}@{}", login.user, login.host);
        self.import_wizard.login = Some(login);
        self.open_page(Page::ImportWizard);
        let attempt = self.import_wizard.attempt;
        self.wizard_discovered(attempt, Ok(found));
    }

    pub fn import_wizard_open(&self) -> bool {
        self.pages.contains(&Page::ImportWizard)
    }

    pub fn close_import_wizard(&mut self) {
        if self
            .host_key_prompt
            .as_ref()
            .is_some_and(|p| p.session_id == WIZARD_PROMPT_ID)
        {
            self.host_key_prompt = None;
        }
        self.import_wizard.reset();
        self.pages.retain(|p| *p != Page::ImportWizard);
    }

    /// One step back; from the first step it closes the wizard.
    pub fn wizard_back(&mut self) {
        let w = &mut self.import_wizard;
        match w.step {
            WizardStep::Connect => self.close_import_wizard(),
            WizardStep::Select => {
                w.step = WizardStep::Connect;
                w.error = None;
            }
            WizardStep::Review => {
                w.step = WizardStep::Select;
                w.review = None;
            }
            WizardStep::Done => self.close_import_wizard(),
        }
    }

    pub fn wizard_set_source(&mut self, source: WizardSource) {
        let w = &mut self.import_wizard;
        w.source = source;
        w.error = None;
    }

    /// Stops a running connection or check.
    pub fn wizard_cancel_busy(&mut self) {
        let w = &mut self.import_wizard;
        w.attempt += 1;
        if let Some(task) = w.task.take() {
            task.abort();
        }
        w.busy = None;
        if self
            .host_key_prompt
            .as_ref()
            .is_some_and(|p| p.session_id == WIZARD_PROMPT_ID)
        {
            self.host_key_prompt = None;
        }
    }

    /// The file dialog returned a private key file.
    pub fn wizard_key_file_picked(&mut self, name: String, bytes: Vec<u8>) {
        let w = &mut self.import_wizard;
        match String::from_utf8(bytes) {
            Ok(text) if text.contains("PRIVATE KEY") => {
                w.key_text = TextEdit::new(text.trim());
                w.key_file = Some(name);
                w.error = None;
            }
            _ => {
                w.error = Some(format!("{name} is not a private key file."));
            }
        }
    }

    /// Connects to the server typed into the form and looks for importable material.
    pub fn wizard_connect(&mut self) {
        if self.import_wizard.busy.is_some() {
            return;
        }
        let login = match self.wizard_login_from_form() {
            Ok(login) => login,
            Err(msg) => {
                self.import_wizard.error = Some(msg);
                return;
            }
        };
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            self.import_wizard.error = Some("OpenTerm is still starting. Try again in a moment.".into());
            return;
        };

        let auth = match &login.auth {
            LoginAuth::Password(pw) => SshAuthMethod::Password(pw.clone()),
            LoginAuth::Key { pem, passphrase } => SshAuthMethod::KeyPem {
                pem: pem.clone(),
                passphrase: passphrase.clone(),
            },
            LoginAuth::LocalKeys => SshAuthMethod::AutoLocalKeys,
        };
        let key_check = match &login.auth {
            LoginAuth::Key { pem, passphrase } => Some((pem.clone(), passphrase.clone())),
            _ => None,
        };
        let spec = SshConnectSpec {
            host: login.host.clone(),
            port: login.port,
            user: login.user.clone(),
            auth: vec![auth],
            known_hosts: self.vault.known_hosts.clone(),
            auto_trust_unknown: false,
            ..SshConnectSpec::default()
        };
        let options = self.discover_options();
        let (host, port) = (login.host.clone(), login.port);

        let w = &mut self.import_wizard;
        w.attempt += 1;
        let attempt = w.attempt;
        w.error = None;
        w.busy = Some(format!("Connecting to {host}:{port}..."));
        w.server_label = format!("{}@{host}", login.user);
        w.login = Some(login);

        let (ev_tx, mut ev_rx) = mpsc::channel::<SshEvent>(16);
        let prompts = handle.clone();
        rt.spawn(async move {
            while let Some(ev) = ev_rx.recv().await {
                if let SshEvent::HostKeyPrompt { info, reply } = ev {
                    prompts.update_if(move |state, _| {
                        state.host_key_prompt = Some(PendingHostKeyPrompt {
                            session_id: WIZARD_PROMPT_ID,
                            info,
                            reply: Some(reply),
                        });
                        true
                    });
                }
            }
        });
        let task = rt.spawn(async move {
            let result = async {
                if let Some((pem, passphrase)) = key_check {
                    load_ssh_key(&pem, passphrase.as_deref(), false).map_err(|e| {
                        format!("That private key can't be read ({e}). If it has a passphrase, enter it.")
                    })?;
                }
                connect_and_discover(&spec, Some(&ev_tx), &options)
                    .await
                    .map_err(|e| friendly_error(&e, &host, port))
            }
            .await;
            handle.update_if(move |state, tx| {
                state.wizard_discovered(attempt, result);
                tx.instant();
                true
            });
        });
        self.import_wizard.task = Some(task.abort_handle());
    }

    /// Reads this device's own `~/.ssh` instead of connecting anywhere.
    pub fn wizard_scan_local(&mut self) {
        let Some(fs) = LocalFs::from_env() else {
            self.import_wizard.error = Some("This device has no ~/.ssh directory to read.".into());
            return;
        };
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            self.import_wizard.error = Some("OpenTerm is still starting. Try again in a moment.".into());
            return;
        };
        let options = self.discover_options();
        let w = &mut self.import_wizard;
        w.attempt += 1;
        let attempt = w.attempt;
        w.error = None;
        w.login = None;
        w.busy = Some("Reading ~/.ssh on this device...".into());
        w.server_label = "this device".into();
        let task = rt.spawn(async move {
            let result = discover(&fs, &options)
                .await
                .map_err(|e| friendly_error(&e, "localhost", 0));
            handle.update_if(move |state, tx| {
                state.wizard_discovered(attempt, result);
                tx.instant();
                true
            });
        });
        self.import_wizard.task = Some(task.abort_handle());
    }

    /// Looks again with the form as it was, on the first step where progress shows.
    pub fn wizard_retry(&mut self) {
        self.import_wizard.step = WizardStep::Connect;
        match self.import_wizard.source {
            WizardSource::ThisDevice => self.wizard_scan_local(),
            WizardSource::Server => self.wizard_connect(),
        }
    }

    fn discover_options(&self) -> DiscoverOptions {
        DiscoverOptions {
            extra_vault_paths: vec![self.vault.sync.remote_path.clone()],
        }
    }

    fn wizard_login_from_form(&self) -> Result<ServerLogin, String> {
        let w = &self.import_wizard;
        let host = w.host.text.trim().to_owned();
        if host.is_empty() {
            return Err("Enter the server's address.".into());
        }
        let port = w
            .port
            .text
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0)
            .ok_or("The port must be a number from 1 to 65535.")?;
        let user = w.user.text.trim().to_owned();
        if user.is_empty() {
            return Err("Enter the username to sign in with.".into());
        }
        let auth = match w.auth {
            WizardAuth::Password => {
                if w.password.text.is_empty() {
                    return Err("Enter the password, or choose a private key.".into());
                }
                LoginAuth::Password(w.password.text.clone())
            }
            WizardAuth::Key => {
                let pem = w.key_text.text.trim();
                if pem.is_empty() {
                    return Err("Choose a private key file or paste the key.".into());
                }
                let passphrase = Some(w.key_passphrase.text.clone()).filter(|p| !p.is_empty());
                LoginAuth::Key {
                    pem: format!("{pem}\n"),
                    passphrase,
                }
            }
            WizardAuth::LocalKeys => LoginAuth::LocalKeys,
        };
        Ok(ServerLogin { host, port, user, auth })
    }

    /// Discovery finished (or failed) for the connection started as `attempt`.
    pub fn wizard_discovered(&mut self, attempt: u64, result: Result<RemoteDiscovery, String>) {
        let saved_pass = self.settings_ui.sync.applied_passphrase.clone();
        if attempt != self.import_wizard.attempt || !self.import_wizard_open() {
            return;
        }
        let w = &mut self.import_wizard;
        w.busy = None;
        w.task = None;
        match result {
            Err(msg) => {
                w.error = Some(msg);
                w.step = WizardStep::Connect;
            }
            Ok(found) => {
                w.use_config = found.config.is_some();
                w.use_known_hosts = found.known_hosts.is_some();
                w.keys = found.keys.iter().map(|_| KeyChoice::default()).collect();
                w.vaults = found
                    .vaults
                    .iter()
                    .map(|_| VaultChoice {
                        ticked: true,
                        error: None,
                    })
                    .collect();
                w.vault_pass = TextEdit::new(&saved_pass);
                w.vault_error = None;
                w.found = Some(Arc::new(found));
                w.error = None;
                w.step = WizardStep::Select;
            }
        }
    }

    /// Checks the ticked keys and vault bundles (passphrases, decryption) and moves to the
    /// review. The slow key derivation runs off the UI thread.
    pub fn wizard_review(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(jobs) = self.wizard_review_jobs() else {
            return;
        };
        hobel::task::spawn("import-review", move || {
            let (attempt, checked) = jobs.run();
            handle.update_if(move |state, tx| {
                state.wizard_review_ready(attempt, checked);
                tx.instant();
                true
            });
        })
        .ok();
    }

    /// Validates the picks and gathers the slow checks; `None` when something needs fixing first.
    pub fn wizard_review_jobs(&mut self) -> Option<ReviewJobs> {
        let w = &mut self.import_wizard;
        let found = w.found.clone()?;
        if w.busy.is_some() {
            return None;
        }

        let mut blocked = false;
        for (i, choice) in w.keys.iter_mut().enumerate() {
            choice.error = None;
            if choice.ticked && found.keys[i].encrypted && choice.passphrase.text.is_empty() {
                choice.error = Some("Enter this key's passphrase to import it.".into());
                blocked = true;
            }
        }
        let any_vault = w.vaults.iter().any(|v| v.ticked);
        w.vault_error = None;
        if any_vault && w.vault_pass.text.is_empty() {
            w.vault_error = Some("Enter the passphrase the vault bundle was saved with.".into());
            blocked = true;
        }
        if blocked {
            return None;
        }

        let server = w.server_label.clone();
        let key_jobs: Vec<(usize, String, String, Option<String>)> = w
            .keys
            .iter()
            .enumerate()
            .filter(|(_, c)| c.ticked)
            .map(|(i, c)| {
                let k = &found.keys[i];
                let pass = Some(c.passphrase.text.clone()).filter(|p| !p.is_empty());
                (i, format!("{} ({server})", k.name), k.pem.clone(), pass)
            })
            .collect();
        let vault_jobs: Vec<(usize, Vec<u8>)> = w
            .vaults
            .iter()
            .enumerate()
            .filter(|(_, v)| v.ticked)
            .map(|(i, _)| (i, found.vaults[i].bytes.clone()))
            .collect();
        let vault_pass = w.vault_pass.text.clone();
        let login_key = match &w.login {
            Some(ServerLogin {
                host,
                auth: LoginAuth::Key { pem, passphrase },
                ..
            }) => Some((format!("{host} login key"), pem.clone(), passphrase.clone())),
            _ => None,
        };

        w.attempt += 1;
        w.busy = Some("Checking your selection...".into());
        Some(ReviewJobs {
            attempt: w.attempt,
            keys: key_jobs,
            vaults: vault_jobs,
            vault_pass,
            login_key,
        })
    }

    /// The checks of [`State::wizard_review`] are done.
    pub fn wizard_review_ready(&mut self, attempt: u64, checked: Checked) {
        let Checked {
            keys,
            vaults,
            login_key,
        } = checked;
        if attempt != self.import_wizard.attempt || !self.import_wizard_open() {
            return;
        }
        let w = &mut self.import_wizard;
        w.busy = None;
        let Some(found) = w.found.clone() else {
            return;
        };

        let mut failed = false;
        let mut import_keys = Vec::new();
        for (i, res) in keys {
            match res {
                Ok(record) => import_keys.push(ImportKey {
                    remote_path: found.keys[i].path.clone(),
                    record,
                }),
                Err(msg) => {
                    w.keys[i].error = Some(msg);
                    failed = true;
                }
            }
        }
        let mut import_vaults = Vec::new();
        let mut sync_path = None;
        for (i, res) in vaults {
            match res {
                Ok(vault) => {
                    let bundle = &found.vaults[i];
                    sync_path.get_or_insert_with(|| home_relative(&bundle.path, &found.home));
                    import_vaults.push(ImportVault {
                        label: bundle.name.clone(),
                        vault,
                    });
                }
                Err(msg) => {
                    w.vaults[i].error = Some(msg.clone());
                    w.vault_error = Some(msg);
                    failed = true;
                }
            }
        }
        if failed {
            return;
        }

        let other_keys = found
            .keys
            .iter()
            .enumerate()
            .filter(|(i, _)| !w.keys[*i].ticked)
            .filter_map(|(_, k)| Some((k.path.clone(), k.fingerprint.clone()?)))
            .collect();
        let source = ImportSource {
            home: found.home.clone(),
            other_keys,
            config: w
                .use_config
                .then(|| found.config.as_ref().map(|c| c.text.clone()))
                .flatten(),
            known_hosts: w
                .use_known_hosts
                .then(|| found.known_hosts.as_ref().map(|k| k.text.clone()))
                .flatten(),
            keys: import_keys,
            vaults: import_vaults,
            keep_identity_paths: w.source == WizardSource::ThisDevice,
        };
        let summary = preview_import(&self.vault, &source);
        let choice = ImportChoice::all(&source);
        let from_server = self.import_wizard.login.is_some();
        self.import_wizard.review = Some(Review {
            source,
            selected_total: summary.total(),
            summary,
            choice,
            save_server: from_server,
            use_as_sync: from_server,
            login_key,
            sync_path,
        });
        self.import_wizard.step = WizardStep::Review;
    }

    /// Changes a toggle on the review step and recounts what the import would add.
    pub fn wizard_review_edit(&mut self, edit: impl FnOnce(&mut Review)) {
        if let Some(review) = &mut self.import_wizard.review {
            edit(review);
            let mut scratch = self.vault.clone();
            review.selected_total = apply_import(&mut scratch, &review.source, &review.choice).total();
        }
    }

    /// Applies the review: the chosen parts of the import, the server as a host, the sync target.
    pub fn wizard_commit(&mut self) {
        let Some(review) = self.import_wizard.review.take() else {
            return;
        };
        let summary = apply_import(&mut self.vault, &review.source, &review.choice);
        let mut notes = Vec::new();

        let mut server_host: Option<Uuid> = None;
        if review.save_server
            && let Some(login) = self.import_wizard.login.clone()
        {
            let (id, created) = self.save_login_as_host(&login, review.login_key.clone());
            server_host = Some(id);
            notes.push(if created {
                format!("Saved {} as a host.", self.import_wizard.server_label)
            } else {
                format!("{} was already a host; left as it was.", self.import_wizard.server_label)
            });
        }

        if review.use_as_sync
            && let Some(id) = server_host
        {
            self.vault.sync.remote_host_id = Some(id);
            self.vault.sync.enabled = true;
            if let Some(path) = &review.sync_path {
                self.vault.sync.remote_path = path.clone();
            }
            self.settings_ui.sync.path = TextEdit::new(&self.vault.sync.remote_path);
            let pass = self.import_wizard.vault_pass.text.clone();
            if !review.source.vaults.is_empty() && !pass.is_empty() {
                self.settings_ui.sync.load_passphrase(pass.clone());
                if !self.demo_scene {
                    crate::platform::store_sync_passphrase_in_background(pass);
                }
            }
            notes.push("Set as the vault sync target in Settings.".into());
        }

        self.persist_vault();
        let w = &mut self.import_wizard;
        w.done = Some(summary);
        w.done_notes = notes;
        w.step = WizardStep::Done;
        w.password = TextEdit::default();
        w.key_text = TextEdit::default();
        w.key_passphrase = TextEdit::default();
        w.vault_pass = TextEdit::default();
        w.login = None;
    }

    /// Adds the server the wizard signed in to as a host, reusing a matching one if present.
    /// Returns the host id and whether it was created.
    fn save_login_as_host(&mut self, login: &ServerLogin, key: Option<SshKeyRecord>) -> (Uuid, bool) {
        if let Some(existing) = self.vault.hosts.iter().find(|h| {
            h.hostname.eq_ignore_ascii_case(&login.host)
                && h.port == login.port
                && h.username == login.user
        }) {
            return (existing.id, false);
        }
        let mut host = Host::new(login.host.clone(), login.host.clone());
        host.port = login.port;
        host.username = login.user.clone();
        match &login.auth {
            LoginAuth::Password(pw) => host.password = Some(pw.clone()),
            LoginAuth::Key { .. } => {
                if let Some(record) = key {
                    host.key_id = Some(self.keychain_id_for(record));
                }
            }
            LoginAuth::LocalKeys => {}
        }
        let id = host.id;
        self.vault.hosts.push(host);
        (id, true)
    }

    /// Id of the keychain key with `record`'s fingerprint, adding the record when it is new.
    fn keychain_id_for(&mut self, record: SshKeyRecord) -> Uuid {
        if let Some(held) = self
            .vault
            .keys
            .iter()
            .find(|k| k.fingerprint_sha256 == record.fingerprint_sha256)
        {
            return held.id;
        }
        let id = record.id;
        self.vault.keys.push(record);
        id
    }

    /// Leaves the wizard on the host list, where the new hosts are.
    pub fn wizard_finish(&mut self) {
        self.close_import_wizard();
        self.main_tab = MainTab::Vault;
        self.vault_section = VaultSection::Hosts;
    }
}

fn home_relative(path: &str, home: &str) -> String {
    let home = home.trim_end_matches('/');
    path.strip_prefix(&format!("{home}/"))
        .map_or_else(|| path.to_owned(), str::to_owned)
}

#[cfg(test)]
#[path = "import_wizard_tests.rs"]
pub(crate) mod tests;
