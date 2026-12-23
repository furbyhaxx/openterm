use hobel::biometrics::BiometricResult;
use hobel::Tx;

use super::VaultGate;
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
