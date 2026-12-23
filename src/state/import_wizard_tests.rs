use hobel::TextEdit;
use openterm_ssh::RemoteDiscovery;

use super::*;
use crate::state::demo::wizard::demo_login;

pub(crate) use crate::state::demo::wizard::VAULT_PASSPHRASE;

/// The passphrase of the sample server's protected key.
pub(crate) const KEY_PASSPHRASE: &str = "openterm-test";

pub(crate) fn discovery() -> RemoteDiscovery {
    crate::state::demo::wizard::discovery().expect("the demo server is built")
}

/// A state with the wizard open, signed in to `furby@10.0.2.2` by password, and `found` discovered.
pub(crate) fn state_at_select(found: RemoteDiscovery) -> State {
    let mut state = State { demo_scene: true, ..State::default() };
    state.open_wizard_with(demo_login(), found);
    state
}

fn review_of(state: &mut State) {
    let jobs = state.wizard_review_jobs().expect("selection is complete");
    let (attempt, checked) = jobs.run();
    state.wizard_review_ready(attempt, checked);
}

#[test]
fn discovery_opens_the_select_step_with_keys_unticked_and_bundles_ticked() {
    let state = state_at_select(discovery());
    let w = &state.import_wizard;
    assert_eq!(w.step, WizardStep::Select);
    assert!(w.use_config && w.use_known_hosts);
    assert!(w.keys.iter().all(|k| !k.ticked), "private keys are never imported unless ticked");
    assert!(w.vaults.iter().all(|v| v.ticked));
    assert!(w.busy.is_none() && w.error.is_none());
}

#[test]
fn full_import_links_keys_and_proxy_jump_and_saves_the_server_as_sync_target() {
    let mut state = state_at_select(discovery());
    {
        let w = &mut state.import_wizard;
        w.keys[0].ticked = true;
        w.keys[1].ticked = true;
        w.keys[1].passphrase = TextEdit::new(KEY_PASSPHRASE);
        w.vault_pass = TextEdit::new(VAULT_PASSPHRASE);
    }
    review_of(&mut state);

    assert_eq!(state.import_wizard.step, WizardStep::Review, "{:?}", state.import_wizard.error);
    let review = state.import_wizard.review.as_ref().unwrap();
    assert_eq!(review.summary.hosts.len(), 3);
    assert_eq!(review.summary.keys.len(), 2);
    assert_eq!(review.summary.known_hosts, 1);
    assert_eq!(review.summary.forwards, 1);
    assert_eq!(review.summary.vault_merges[0].1.hosts_added, 1);
    assert!(state.vault.hosts.is_empty(), "nothing is imported before the confirmation");
    assert!(review.save_server && review.use_as_sync);

    state.wizard_commit();

    assert_eq!(state.import_wizard.step, WizardStep::Done);
    let host = |label: &str| state.vault.hosts.iter().find(|h| h.label == label).unwrap();
    assert!(state.vault.hosts.iter().any(|h| h.label == "from-bundle"));
    assert_eq!(state.vault.keys.len(), 2);
    assert_eq!(state.vault.known_hosts.len(), 1);

    // IdentityFile -> imported key
    let bastion = host("bastion");
    let key = state.vault.keys.iter().find(|k| Some(k.id) == bastion.key_id).expect("bastion linked to a key");
    assert_eq!(key.passphrase.as_deref(), Some(KEY_PASSPHRASE));
    assert!(host("legacy").notes.contains("~/old/dsa_key"));

    // ProxyJump stays usable: the connection spec for web1 goes through bastion with its key.
    let spec = state.build_connect_spec(host("web1"), 80, 24);
    let jump = spec.jump_host.expect("web1 connects through bastion");
    assert_eq!(jump.host, "bastion.example.com");
    assert_eq!(jump.user, "jump");
    assert!(jump.auth.iter().any(|a| matches!(a, openterm_ssh::SshAuthMethod::KeyPem { .. })));

    // The server itself
    let server = host("10.0.2.2");
    assert_eq!((server.username.as_str(), server.password.as_deref()), ("furby", Some("hunter2")));
    assert_eq!(state.vault.sync.remote_host_id, Some(server.id));
    assert!(state.vault.sync.enabled);
    assert_eq!(state.vault.sync.remote_path, ".config/openterm/vault.openterm.enc");
    assert_eq!(state.settings_ui.sync.applied_passphrase, VAULT_PASSPHRASE);

    // Secrets are gone from the wizard once it is done.
    assert!(state.import_wizard.password.text.is_empty());
    assert!(state.import_wizard.login.is_none());
}

#[test]
fn wrong_passphrases_keep_the_user_on_the_select_step_with_errors() {
    let mut state = state_at_select(discovery());
    {
        let w = &mut state.import_wizard;
        w.keys[1].ticked = true;
        w.keys[1].passphrase = TextEdit::new("not-it");
        w.vault_pass = TextEdit::new("also-not-it");
    }
    review_of(&mut state);

    let w = &state.import_wizard;
    assert_eq!(w.step, WizardStep::Select);
    assert!(w.keys[1].error.as_deref().is_some_and(|e| e.contains("passphrase")));
    assert!(w.vault_error.as_deref().is_some_and(|e| e.contains("Wrong passphrase")));
    assert!(w.busy.is_none());
}

#[test]
fn encrypted_key_and_vault_need_their_passphrase_before_any_work_starts() {
    let mut state = state_at_select(discovery());
    state.import_wizard.keys[1].ticked = true;
    state.import_wizard.vault_pass = TextEdit::default();

    assert!(state.wizard_review_jobs().is_none());
    let w = &state.import_wizard;
    assert!(w.keys[1].error.is_some());
    assert!(w.vault_error.is_some());
    assert!(w.busy.is_none());
}

#[test]
fn unticked_categories_stay_out_of_the_vault() {
    let mut state = state_at_select(discovery());
    state.import_wizard.vaults[0].ticked = false;
    state.import_wizard.use_known_hosts = false;
    review_of(&mut state);
    state.wizard_review_edit(|r| r.choice.forwards = false);
    state.wizard_review_edit(|r| r.save_server = false);
    let total = state.import_wizard.review.as_ref().unwrap().selected_total;
    assert_eq!(total, 3, "three hosts, no forward, no known host, no bundle");

    state.wizard_commit();
    assert_eq!(state.vault.hosts.len(), 3);
    assert!(state.vault.port_forwards.is_empty() && state.vault.known_hosts.is_empty());
    assert!(state.vault.keys.is_empty());
    assert_eq!(state.vault.sync.remote_host_id, None);
}

#[test]
fn failed_connection_stays_on_the_first_step_and_stale_results_are_ignored() {
    let mut state = State::default();
    state.open_import_wizard(WizardSource::Server);
    let attempt = state.import_wizard.attempt;

    state.wizard_discovered(attempt, Err("Sign-in failed for u@h.".into()));
    assert_eq!(state.import_wizard.step, WizardStep::Connect);
    assert_eq!(state.import_wizard.error.as_deref(), Some("Sign-in failed for u@h."));

    state.import_wizard.busy = Some("Connecting...".into());
    state.wizard_cancel_busy();
    assert!(state.import_wizard.busy.is_none());
    state.wizard_discovered(attempt, Ok(discovery()));
    assert_eq!(state.import_wizard.step, WizardStep::Connect, "a cancelled attempt must not land");
    assert!(state.import_wizard.found.is_none());
}

#[test]
fn closing_the_wizard_drops_its_pending_host_key_prompt_and_secrets() {
    let mut state = State::default();
    state.open_import_wizard(WizardSource::Server);
    state.import_wizard.password = TextEdit::new("hunter2");
    let (reply, mut verdict) = tokio::sync::oneshot::channel();
    state.host_key_prompt = Some(crate::state::types::PendingHostKeyPrompt {
        session_id: WIZARD_PROMPT_ID,
        info: openterm_ssh::HostKeyPromptInfo {
            host: "h".into(),
            port: 22,
            algorithm: "ssh-ed25519".into(),
            fingerprint_sha256: "SHA256:x".into(),
            public_key_base64: String::new(),
            previous_fingerprint: None,
        },
        reply: Some(reply),
    });

    state.close_import_wizard();

    assert!(!state.import_wizard_open());
    assert!(state.import_wizard.password.text.is_empty());
    assert!(state.host_key_prompt.is_none());
    assert!(verdict.try_recv().is_err(), "the connection sees its prompt channel closed, i.e. a rejection");
}

#[test]
fn the_form_is_validated_before_connecting() {
    let mut state = State::default();
    state.open_import_wizard(WizardSource::Server);
    let login = |s: &State| s.wizard_login_from_form();

    assert!(login(&state).unwrap_err().contains("address"));
    state.import_wizard.host = TextEdit::new(" 10.0.2.2 ");
    state.import_wizard.port = TextEdit::new("99999");
    assert!(login(&state).unwrap_err().contains("port"));
    state.import_wizard.port = TextEdit::new("22");
    assert!(login(&state).unwrap_err().contains("username"));
    state.import_wizard.user = TextEdit::new("furby");
    assert!(login(&state).unwrap_err().contains("password"));

    state.import_wizard.auth = WizardAuth::Key;
    assert!(login(&state).unwrap_err().contains("key"));
    state.import_wizard.key_text = TextEdit::new("-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----");
    state.import_wizard.key_passphrase = TextEdit::new("pp");
    let ok = login(&state).unwrap();
    assert_eq!((ok.host.as_str(), ok.port, ok.user.as_str()), ("10.0.2.2", 22, "furby"));
    assert!(matches!(ok.auth, LoginAuth::Key { passphrase: Some(_), .. }));
}

#[test]
fn opening_from_the_sync_section_prefills_the_sync_host() {
    let mut state = State::default();
    let mut host = Host::new("nas", "nas.lan");
    host.port = 2222;
    host.username = "admin".into();
    state.vault.sync.remote_host_id = Some(host.id);
    state.vault.hosts.push(host);

    state.open_import_wizard(WizardSource::Server);

    let w = &state.import_wizard;
    assert_eq!(
        (w.host.text.as_str(), w.port.text.as_str(), w.user.text.as_str()),
        ("nas.lan", "2222", "admin")
    );
    assert!(w.password.text.is_empty(), "no secret is prefilled");
}

#[test]
fn connection_errors_are_explained() {
    let e = |err: SshError| friendly_error(&err, "10.0.2.2", 22);
    assert!(e(SshError::Ssh("connection timed out to 10.0.2.2:22".into())).contains("did not answer"));
    assert!(e(SshError::Ssh("Connection refused (os error 111)".into())).contains("refused"));
    assert!(e(SshError::Ssh("failed to lookup address information".into())).contains("Could not find"));
    assert!(e(SshError::Ssh("Unknown server key".into())).contains("not trusted"));
    assert!(e(SshError::AuthFailed { user: "u".into(), host: "h".into() }).contains("Sign-in failed for u@h"));
    assert!(e(SshError::Sftp("no such subsystem".into())).contains("SFTP"));
}
