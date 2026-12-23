use super::{check_sync_form, passphrase_strength, Strength};

#[test]
fn the_sync_form_names_every_field_that_is_not_fine() {
    let all_wrong = check_sync_form(false, "  ", "short");
    assert!(all_wrong.host.is_some() && all_wrong.path.is_some() && all_wrong.passphrase.is_some());
    assert!(!all_wrong.none());

    assert!(check_sync_form(true, " .config/openterm/vault.openterm.enc ", "long enough").none());
    assert!(check_sync_form(true, "backups/", "long enough").path.is_some());
}

#[test]
fn strength_follows_length_and_variety() {
    assert_eq!(passphrase_strength(""), Strength::Empty);
    assert_eq!(passphrase_strength("abc123"), Strength::TooShort);
    assert_eq!(passphrase_strength("alllowercase"), Strength::Fair);
    assert_eq!(passphrase_strength("Mixed-Case-9x!"), Strength::Strong);
    assert_eq!(passphrase_strength("four short words together"), Strength::Strong);
}
