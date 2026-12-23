use hobel::Tx;
use openterm_ssh::{HostKeyPromptInfo, HostKeyVerdict, PasswordPromptInfo};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::state::State;

fn key(host: &str, fingerprint: &str) -> HostKeyPromptInfo {
    HostKeyPromptInfo {
        host: host.into(),
        port: 22,
        algorithm: "ssh-ed25519".into(),
        fingerprint_sha256: fingerprint.into(),
        ..HostKeyPromptInfo::default()
    }
}

#[test]
fn questions_of_connections_that_start_together_wait_for_each_other() {
    let mut s = State::default();
    let mut tx = Tx::default();
    let (reply_a, mut a) = oneshot::channel();
    let (reply_b, mut b) = oneshot::channel();
    let (reply_c, mut c) = oneshot::channel();
    s.ask_host_key(Uuid::new_v4(), key("a.lan", "SHA256:a"), reply_a);
    s.ask_host_key(Uuid::new_v4(), key("a.lan", "SHA256:a"), reply_b);
    s.open_password_prompt(Uuid::new_v4(), None, PasswordPromptInfo::default(), reply_c, &mut tx);
    assert!(a.try_recv().is_err() && b.try_recv().is_err() && c.try_recv().is_err());
    assert!(s.password_prompt.is_none(), "one question at a time");

    s.resolve_host_key_prompt(HostKeyVerdict::TrustAndRemember);
    assert_eq!(a.try_recv(), Ok(HostKeyVerdict::TrustAndRemember));
    assert_eq!(b.try_recv(), Ok(HostKeyVerdict::TrustOnce), "the same key is not asked about twice");
    assert!(s.password_prompt.is_some());

    s.edits.password_prompt = hobel::TextEdit::new("secret");
    s.resolve_password_prompt(true);
    assert_eq!(c.try_recv(), Ok(Some("secret".into())));
}

#[test]
fn a_connection_that_gave_up_is_not_asked_for() {
    let mut s = State::default();
    let (reply_a, _a) = oneshot::channel();
    let (reply_b, b) = oneshot::channel::<HostKeyVerdict>();
    s.ask_host_key(Uuid::new_v4(), key("a.lan", "SHA256:a"), reply_a);
    s.ask_host_key(Uuid::new_v4(), key("b.lan", "SHA256:b"), reply_b);
    drop(b);
    s.resolve_host_key_prompt(HostKeyVerdict::Reject);
    assert!(s.host_key_prompt.is_none());
}
