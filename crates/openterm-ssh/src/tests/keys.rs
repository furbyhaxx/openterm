//! Importing, protecting and generating private keys.

use crate::{
    KeyImportError, KeySpec, KeyStorage, change_key_passphrase, export_private_key, generate_key, import_key_pem,
    import_key_pem_as, load_ssh_key, public_key_fingerprint_sha256,
};

const PASSPHRASE: &str = "correct horse";

const ED25519_PUB: &str = include_str!("keys/ed25519_plain.pub");
const RSA_PUB: &str = include_str!("keys/rsa2048_plain.pub");
const PPK_PUB: &str = include_str!("keys/ed25519_ppk.pub");

/// (name, key text, passphrase, public key of the same key)
const PROTECTED: [(&str, &str, &str, &str); 5] = [
    ("OpenSSH aes256-ctr", include_str!("keys/ed25519_openssh_enc"), PASSPHRASE, ED25519_PUB),
    ("OpenSSH aes256-gcm", include_str!("keys/ed25519_openssh_gcm_enc"), PASSPHRASE, ED25519_PUB),
    ("PKCS#8", include_str!("keys/ed25519_pkcs8_enc"), PASSPHRASE, ED25519_PUB),
    ("legacy PEM RSA", include_str!("keys/rsa2048_pem_enc"), PASSPHRASE, RSA_PUB),
    ("PuTTY ppk", include_str!("keys/ed25519_enc.ppk"), "123", PPK_PUB),
];

const PLAIN: [(&str, &str, &str); 4] = [
    ("OpenSSH", include_str!("keys/ed25519_plain"), ED25519_PUB),
    ("PKCS#8", include_str!("keys/ed25519_pkcs8_plain"), ED25519_PUB),
    ("RSA", include_str!("keys/rsa2048_plain"), RSA_PUB),
    ("PuTTY ppk", include_str!("keys/ed25519.ppk"), PPK_PUB),
];

fn fingerprint(public: &str) -> String {
    public_key_fingerprint_sha256(public).unwrap()
}

#[test]
fn a_protected_key_in_any_format_asks_for_its_passphrase_rejects_a_wrong_one_and_then_imports() {
    for (name, text, passphrase, public) in PROTECTED {
        assert_eq!(import_key_pem("k", text, None).unwrap_err(), KeyImportError::PassphraseNeeded, "{name}");
        assert_eq!(import_key_pem("k", text, Some("")).unwrap_err(), KeyImportError::PassphraseNeeded, "{name}: empty");
        assert_eq!(import_key_pem("k", text, Some("wrong")).unwrap_err(), KeyImportError::WrongPassphrase, "{name}");

        let kept = import_key_pem("k", text, Some(passphrase)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(kept.fingerprint_sha256, fingerprint(public), "{name}");
        assert_eq!(kept.passphrase.as_deref(), Some(passphrase), "{name}: the passphrase stays with the key");
        load_ssh_key(kept.private_key_pem.as_deref().unwrap(), kept.passphrase.as_deref(), false)
            .unwrap_or_else(|e| panic!("{name}: a connection could not use the stored key: {e}"));

        let open = import_key_pem_as("k", text, Some(passphrase), KeyStorage::Decrypted).unwrap();
        assert_eq!(open.passphrase, None, "{name}");
        assert_eq!(open.fingerprint_sha256, kept.fingerprint_sha256, "{name}");
        load_ssh_key(open.private_key_pem.as_deref().unwrap(), None, false)
            .unwrap_or_else(|e| panic!("{name}: the decrypted key does not open without a passphrase: {e}"));
    }
}

#[test]
fn unprotected_keys_import_in_every_format_and_non_keys_say_why_not() {
    for (name, text, public) in PLAIN {
        let record = import_key_pem("k", text, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(record.fingerprint_sha256, fingerprint(public), "{name}");
        assert_eq!(record.passphrase, None, "{name}");
    }
    let pasted_public = import_key_pem("k", ED25519_PUB, None).unwrap_err();
    std::assert_matches!(pasted_public, KeyImportError::Unsupported(_));
    std::assert_matches!(import_key_pem("k", "hello", None), Err(KeyImportError::Unsupported(_)));
}

#[test]
fn exporting_and_changing_the_passphrase_keep_the_key_and_never_change_the_stored_record_by_accident() {
    let generated = generate_key("laptop", "me@laptop", KeySpec::Ed25519).unwrap().record;

    let encrypted_text = export_private_key(&generated, None, Some("s3cret")).unwrap();
    assert_eq!(import_key_pem("k", &encrypted_text, None).unwrap_err(), KeyImportError::PassphraseNeeded);
    let reimported = import_key_pem("k", &encrypted_text, Some("s3cret")).unwrap();
    assert_eq!(reimported.fingerprint_sha256, generated.fingerprint_sha256);
    assert_eq!(generated.passphrase, None, "exporting does not touch the record");

    let protected = change_key_passphrase(&generated, None, Some("s3cret")).unwrap();
    assert_eq!(protected.passphrase.as_deref(), Some("s3cret"));
    assert_eq!(import_key_pem("k", protected.private_key_pem.as_deref().unwrap(), None).unwrap_err(), KeyImportError::PassphraseNeeded);

    let wrong = change_key_passphrase(&protected, Some("nope"), Some("other")).unwrap_err();
    assert_eq!(wrong, KeyImportError::WrongPassphrase);
    let renewed = change_key_passphrase(&protected, None, Some("other")).unwrap();
    assert_eq!(renewed.passphrase.as_deref(), Some("other"), "the stored passphrase opened the key");
    let opened = change_key_passphrase(&renewed, None, None).unwrap();
    assert_eq!(opened.passphrase, None);
    load_ssh_key(opened.private_key_pem.as_deref().unwrap(), None, false).unwrap();
    assert_eq!(opened.fingerprint_sha256, generated.fingerprint_sha256);

    let mut forgot = protected.clone();
    forgot.passphrase = None;
    assert_eq!(export_private_key(&forgot, None, None).unwrap_err(), KeyImportError::PassphraseNeeded);
    assert!(export_private_key(&forgot, Some("s3cret"), None).is_ok());
}

#[test]
fn generated_keys_carry_their_comment_and_work_for_signing() {
    for spec in [KeySpec::Ed25519, KeySpec::EcdsaP256, KeySpec::EcdsaP384, KeySpec::Rsa3072] {
        let record = generate_key("k", "me@phone", spec).unwrap_or_else(|e| panic!("{}: {e}", spec.label())).record;
        assert!(record.public_key_openssh.ends_with(" me@phone"), "{}: {}", spec.label(), record.public_key_openssh);
        assert_eq!(record.kind, spec.kind());
        assert_eq!(record.fingerprint_sha256, fingerprint(&record.public_key_openssh));
        load_ssh_key(record.private_key_pem.as_deref().unwrap(), None, false).unwrap();
    }
}
