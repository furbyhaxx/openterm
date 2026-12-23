use std::time::{Duration, SystemTime};

use hobel::biometrics::BiometricResult;
use hobel::Tx;
use openterm_core::Host;
use uuid::Uuid;

use super::{VaultGate, time_away};
use crate::state::State;

fn locked() -> State {
    let mut s = State {
        gate: VaultGate::Locked(None),
        ..State::default()
    };
    s.vault.settings.biometric_lock = true;
    s
}

#[test]
fn a_cancelled_unlock_keeps_the_vault_locked() {
    let mut s = locked();
    s.unlock_answered(BiometricResult::Cancelled, &mut Tx::default());
    assert_eq!(s.gate, VaultGate::Locked(None));
    s.unlock_answered(BiometricResult::Unavailable, &mut Tx::default());
    assert!(matches!(s.gate, VaultGate::Locked(Some(_))));
    s.unlock_answered(BiometricResult::Authenticated, &mut Tx::default());
    assert_eq!(s.gate, VaultGate::Open);
}

#[test]
fn links_wait_until_the_vault_is_unlocked() {
    let mut s = locked();
    let mut tx = Tx::default();
    s.receive_url("ssh://alice@box", &mut tx);
    assert!(s.sessions.is_empty() && !s.overlay.is_open());
    s.unlock_answered(BiometricResult::Authenticated, &mut tx);
    assert!(s.overlay.is_open(), "the link asks before it connects");
}

#[test]
fn terminals_that_were_open_last_time_come_back_on_request_only() {
    let mut s = locked();
    let mut tx = Tx::default();
    let host = Host::new("box", "10.0.0.9");
    s.local.open_hosts = vec![host.id, Uuid::new_v4()];
    s.vault.hosts.push(host);
    s.unlock_answered(BiometricResult::Authenticated, &mut tx);
    assert!(s.sessions.is_empty());
    let offer = s.notices.items().iter().find(|n| n.text.contains("box")).map(|n| n.id);
    s.run_notice_action(offer.expect("an offer to open it again"), &mut tx);
    assert_eq!(s.sessions.len(), 1, "a deleted host is left out");
}

#[test]
fn opening_a_terminal_takes_the_offer_of_last_time_away() {
    let mut s = locked();
    let mut tx = Tx::default();
    let host = Host::new("box", "10.0.0.9");
    let id = host.id;
    s.local.open_hosts = vec![id];
    s.vault.hosts.push(host);
    s.unlock_answered(BiometricResult::Authenticated, &mut tx);
    let offered = |s: &State| s.notices.items().iter().any(|n| n.text.contains("last time"));
    assert!(offered(&s));
    s.connect_host(id, &mut tx);
    assert!(!offered(&s));
}

#[test]
fn setting_the_clock_back_does_not_get_around_the_lock() {
    let left = SystemTime::now() + Duration::from_secs(3600);
    assert!(time_away(left) >= Duration::from_secs(900));
}
