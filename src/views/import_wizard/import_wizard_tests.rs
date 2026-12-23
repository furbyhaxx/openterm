use hobel::test::TestApp;
use hobel::TextEdit;

use crate::state::import_wizard::tests::{
    discovery, state_at_select, KEY_PASSPHRASE, VAULT_PASSPHRASE,
};
use crate::state::import_wizard::{WizardAuth, WizardStep};
use crate::state::State;

fn phone(state: State) -> TestApp<State> {
    let mut app = TestApp::phone(state, crate::views::view);
    app.settle();
    app
}

fn fresh_state() -> State {
    State {
        demo_scene: true,
        ..State::default()
    }
}

/// Runs the review step's checks inline; the app runs them on a worker thread.
fn to_review(state: &mut State) {
    let jobs = state.wizard_review_jobs().expect("the selection is complete");
    let (attempt, checked) = jobs.run();
    state.wizard_review_ready(attempt, checked);
}

/// Asserts the screen has no unnamed controls and no touch target under 44 pt.
fn assert_accessible(app: &TestApp<State>, what: &str) {
    let issues = crate::views::settings::tests::usable_issues(app);
    assert!(issues.is_empty(), "{what}: {issues:#?}");
}

#[test]
fn empty_vault_leads_to_the_wizard_and_hides_the_local_path_off_desktop() {
    let mut app = phone(fresh_state());
    assert!(app.find_key("empty-import-server").is_some());
    assert!(
        app.find_key("empty-import-device").is_none(),
        "a device without ~/.ssh must not offer a local import"
    );
    assert_accessible(&app, "empty vault");

    app.tap_key("empty-import-server");
    app.settle();

    assert!(app.state().import_wizard_open());
    assert!(app.find_key("iw-host").is_some(), "the connect form is showing");
    assert!(app.find_key("iw-src-device").is_none());
    assert_accessible(&app, "connect step");
}

#[test]
fn desktop_with_a_local_ssh_dir_offers_it_as_a_second_source() {
    let mut state = fresh_state();
    state.import_wizard.local_source = true;
    let mut app = phone(state);
    assert!(app.find_key("empty-import-device").is_some());

    app.tap_key("empty-import-server");
    app.settle();
    assert!(app.find_key("iw-src-device").is_some());
    assert!(app.find_key("iw-auth-local").is_some());
}

#[test]
fn connect_form_takes_typed_input_and_switches_sign_in_method() {
    let mut app = phone(fresh_state());
    app.tap_key("empty-import-server");
    app.settle();

    app.tap_key("iw-host");
    app.type_text("10.0.2.2");
    app.tap_key("iw-user");
    app.type_text("furby");
    app.tap_key("iw-password");
    app.type_text("hunter2");
    app.settle();

    let w = &app.state().import_wizard;
    assert_eq!(w.host.text, "10.0.2.2");
    assert_eq!(w.user.text, "furby");
    assert_eq!(w.password.text, "hunter2");
    assert_eq!(w.port.text, "22");

    app.tap_key("iw-auth-key");
    app.settle();
    assert_eq!(app.state().import_wizard.auth, WizardAuth::Key);
    assert!(app.find_key("iw-key-pick").is_some());
    assert!(app.find_key("iw-password").is_none());
    assert_accessible(&app, "key sign-in");
}

#[test]
fn connecting_without_a_server_address_explains_what_is_missing() {
    let mut app = phone(fresh_state());
    app.tap_key("empty-import-server");
    app.settle();

    app.tap_key("iw-connect");
    app.settle();

    assert!(app.find_text("Enter the server's address.").is_some());
    assert_eq!(app.state().import_wizard.step, WizardStep::Connect);
    assert_accessible(&app, "connect step with error");
}

#[test]
fn select_step_ticks_keys_and_asks_for_the_passphrase_of_encrypted_ones() {
    let mut app = phone(state_at_select(discovery()));
    assert!(app.find_key("iw-key/1").is_some());
    assert!(app.find_key("iw-key-pass/1").is_none());
    assert_accessible(&app, "select step");

    app.tap_key("iw-key/1");
    app.settle();

    assert!(app.state().import_wizard.keys[1].ticked);
    assert!(app.find_key("iw-key-pass/1").is_some());
    assert_accessible(&app, "select step with a passphrase field");

    app.tap_key("iw-key/1");
    app.settle();
    assert!(app.find_key("iw-key-pass/1").is_none());
}

#[test]
fn review_checkboxes_recount_the_import_button() {
    let mut state = state_at_select(discovery());
    state.import_wizard.keys[0].ticked = true;
    state.import_wizard.vault_pass = TextEdit::new(VAULT_PASSPHRASE);
    to_review(&mut state);
    let mut app = phone(state);

    let total = app.state().import_wizard.review.as_ref().unwrap().selected_total;
    assert!(total > 0);
    assert!(app.find_text(&format!("Import {total} items")).is_some());
    assert_accessible(&app, "review step");

    app.tap_key("iw-rv-hosts");
    app.settle();
    let fewer = app.state().import_wizard.review.as_ref().unwrap().selected_total;
    assert!(fewer < total, "unticking hosts removes them from the count");
    assert!(app.find_text(&format!("Import {fewer} items")).is_some());
}

/// Renders every step of the wizard at phone size. Pictures are written when `OPENTERM_SHOT_DIR`
/// is set; the accessibility checks run either way.
#[test]
fn every_step_renders_and_is_accessible() {
    let out = std::env::var_os("OPENTERM_SHOT_DIR").map(std::path::PathBuf::from);
    if let Some(dir) = &out {
        std::fs::create_dir_all(dir).unwrap();
    }
    let shot = |app: &mut TestApp<State>, name: &str| {
        app.runtime_mut().invalidate();
        app.settle();
        assert_accessible(app, name);
        if let Some(dir) = &out {
            let png = app.render_png_bytes().expect("render");
            std::fs::write(dir.join(format!("{name}.png")), png).unwrap();
        }
    };

    let mut app = TestApp::phone(fresh_state(), crate::views::view).scale(2.0);
    app.settle();
    shot(&mut app, "01-vault-empty");

    app.tap_key("empty-import-server");
    shot(&mut app, "02-connect-password");

    app.tap_key("iw-host");
    app.type_text("10.0.2.2");
    app.tap_key("iw-user");
    app.type_text("furby");
    app.tap_key("iw-connect");
    shot(&mut app, "03-connect-error");

    app.tap_key("iw-auth-key");
    shot(&mut app, "04-connect-key");

    let mut state = state_at_select(discovery());
    state.import_wizard.keys[0].ticked = true;
    let mut app = TestApp::phone(state, crate::views::view).scale(2.0);
    shot(&mut app, "05-select");

    app.tap_key("iw-key/1");
    app.state_mut().import_wizard.keys[1].passphrase = TextEdit::new(KEY_PASSPHRASE);
    app.state_mut().import_wizard.vault_pass = TextEdit::new(VAULT_PASSPHRASE);
    shot(&mut app, "06-select-passphrases");

    to_review(app.state_mut());
    shot(&mut app, "07-review");

    app.tap_key("iw-import");
    shot(&mut app, "08-done");
}

#[test]
fn wizard_stays_a_readable_column_on_a_tablet() {
    let mut app = TestApp::tablet(state_at_select(discovery()), crate::views::view);
    app.settle();
    let own: Vec<_> = crate::views::settings::tests::usable_issues(&app)
        .into_iter()
        .filter(|i| i.key.as_deref().is_some_and(|k| k.starts_with("iw-") || k.starts_with("import-wizard")))
        .collect();
    assert!(own.is_empty(), "select step on a tablet: {own:#?}");

    let [_, _, width, _] = app.key("import-wizard").rect;
    assert!(width <= 560.5, "wizard column is {width} pt wide");
    if let Some(dir) = std::env::var_os("OPENTERM_SHOT_DIR") {
        let png = app.render_png_bytes().expect("render");
        std::fs::write(std::path::Path::new(&dir).join("09-select-tablet.png"), png).unwrap();
    }
}

#[test]
fn settings_sync_section_leads_to_the_wizard_and_back_returns() {
    let mut state = fresh_state();
    state.main_tab = crate::state::MainTab::Settings;
    let mut app = TestApp::new((390.0, 5200.0), state, crate::views::view);
    app.runtime_mut().set_touch_controls(true);
    app.settle();
    app.tap_key("settings-section/Backup");
    app.settle();
    assert_accessible_in(&app, "sync-", "backup section");

    app.tap_key("sync-import-server");
    app.settle();
    assert!(app.state().import_wizard_open());
    assert!(app.find_key("iw-host").is_some());

    app.tap_key("iw-back");
    app.settle();
    assert!(!app.state().import_wizard_open());
    assert!(app.find_key("sync-import-server").is_some(), "back returns to the backup section");
}

/// Like [`assert_accessible`], limited to controls whose key starts with `prefix`.
fn assert_accessible_in(app: &TestApp<State>, prefix: &str, what: &str) {
    let own: Vec<_> = crate::views::settings::tests::usable_issues(app)
        .into_iter()
        .filter(|i| i.key.as_deref().is_some_and(|k| k.starts_with(prefix)))
        .collect();
    assert!(own.is_empty(), "{what}: {own:#?}");
}
