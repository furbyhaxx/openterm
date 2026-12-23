use hobel::Tx;
use openterm_core::Host;
use openterm_ssh::{PasswordPromptInfo, SshAuthMethod, SshEvent};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::state::{ConnectionStatus, State, TerminalSession};

fn info(attempt: u32) -> PasswordPromptInfo {
    PasswordPromptInfo { user: "alice".into(), host: "box".into(), port: 22, attempt }
}

fn state_with_host_session() -> (State, Uuid, Uuid) {
    let mut state = State::default();
    let host = Host::new("box", "box");
    let host_id = host.id;
    state.vault.hosts.push(host);
    let id = Uuid::new_v4();
    state.sessions.push(TerminalSession::new(id, Some(host_id), "box".into(), "alice@box".into(), 80, 24, 100));
    (state, id, host_id)
}

fn ask(state: &mut State, id: Uuid, attempt: u32) -> oneshot::Receiver<Option<String>> {
    let (reply, answer) = oneshot::channel();
    state.handle_ssh_event(id, SshEvent::PasswordPrompt { info: info(attempt), reply }, &mut Tx::default());
    answer
}

fn type_password(state: &mut State, pw: &str) {
    state.edits.password_prompt = hobel::TextEdit::new(pw);
}

#[test]
fn submitted_password_reaches_the_connection_and_is_kept_for_this_run_only() {
    let (mut state, id, host_id) = state_with_host_session();
    let mut answer = ask(&mut state, id, 1);
    assert!(state.password_prompt.is_some());

    type_password(&mut state, "s3cret");
    state.resolve_password_prompt(true);
    assert_eq!(answer.try_recv().unwrap(), Some("s3cret".into()));
    assert!(state.password_prompt.is_none());
    assert!(state.edits.password_prompt.text.is_empty(), "the typed password must not linger in the field");

    state.handle_ssh_event(id, SshEvent::Connected { server_addr: "box:22".into() }, &mut Tx::default());
    assert_eq!(state.sessions[0].status, ConnectionStatus::Connected);
    assert_eq!(state.session_passwords.get(&host_id).map(String::as_str), Some("s3cret"));
    assert_eq!(state.vault.hosts[0].password, None, "not saved without the tick");

    let spec = state.build_connect_spec(&state.vault.hosts[0].clone(), 80, 24);
    assert!(
        spec.auth.iter().any(|m| matches!(m, SshAuthMethod::Password(p) if p == "s3cret")),
        "a reconnect signs in without asking again"
    );
}

#[test]
fn save_tick_survives_a_wrong_password_and_saves_only_after_sign_in() {
    let (mut state, id, host_id) = state_with_host_session();
    let _first = ask(&mut state, id, 1);
    state.password_prompt.as_mut().unwrap().save = true;
    type_password(&mut state, "wrong");
    state.resolve_password_prompt(true);
    assert_eq!(state.vault.hosts[0].password, None, "a password is never saved before it worked");

    let mut second = ask(&mut state, id, 2);
    assert!(state.password_prompt.as_ref().unwrap().save, "the tick carries over to the retry");
    type_password(&mut state, "right");
    state.resolve_password_prompt(true);
    assert_eq!(second.try_recv().unwrap(), Some("right".into()));

    state.handle_ssh_event(id, SshEvent::Connected { server_addr: "box:22".into() }, &mut Tx::default());
    let host = state.vault.hosts.iter().find(|h| h.id == host_id).unwrap();
    assert_eq!(host.password.as_deref(), Some("right"));
}

#[test]
fn cancel_tells_the_connection_to_stop_and_an_empty_field_sends_nothing() {
    let (mut state, id, host_id) = state_with_host_session();
    let mut answer = ask(&mut state, id, 1);
    type_password(&mut state, "typed but cancelled");
    state.resolve_password_prompt(false);
    assert_eq!(answer.try_recv().unwrap(), None);
    assert!(state.submitted_password.is_none());

    let mut answer = ask(&mut state, id, 1);
    state.resolve_password_prompt(true);
    assert!(answer.try_recv().is_err() && state.password_prompt.is_some(), "the question stays until it is answered");
    state.resolve_password_prompt(false);

    state.handle_ssh_event(id, SshEvent::Connected { server_addr: "box:22".into() }, &mut Tx::default());
    assert!(!state.session_passwords.contains_key(&host_id));
}

#[test]
fn quick_connect_to_a_known_target_reuses_its_host() {
    let mut state = State::default();
    for raw in ["alice@box", "alice@box", "ssh alice@box -p 22"] {
        state.connect_address(raw, &mut Tx::default());
    }
    assert_eq!(state.vault.hosts.len(), 1, "the same target must not pile up host cards");

    state.connect_address("bob@box", &mut Tx::default());
    state.connect_address("alice@box -p 2222", &mut Tx::default());
    assert_eq!(state.vault.hosts.len(), 3, "another user or port is another host");
}

#[test]
fn a_host_without_a_chosen_sign_in_tries_keychain_keys_and_one_with_a_password_does_not() {
    let mut state = State::default();
    for n in 0..5 {
        let mut key = openterm_ssh::generate_keypair(&format!("k{n}"), openterm_core::KeyKind::Ed25519).unwrap().record;
        key.private_key_pem = Some(format!("pem{n}"));
        key.updated_at = chrono::Utc::now() + chrono::Duration::seconds(n);
        state.vault.keys.push(key);
    }
    let mut used = Host::new("other", "other");
    used.key_id = Some(state.vault.keys[0].id);
    state.vault.hosts.push(used);
    let mut host = Host::new("box", "box");

    let tried: Vec<_> = state
        .build_connect_spec(&host, 80, 24)
        .auth
        .into_iter()
        .filter_map(|m| match m {
            SshAuthMethod::KeyPem { pem, .. } => Some(pem),
            _ => None,
        })
        .collect();
    assert_eq!(tried, ["pem0", "pem4", "pem3"], "the key other hosts use first, then the newest, and not all of them");

    host.password = Some("pw".into());
    let auth = state.build_connect_spec(&host, 80, 24).auth;
    assert!(!auth.iter().any(|m| matches!(m, SshAuthMethod::KeyPem { .. })), "a chosen sign-in is not second-guessed");
}
