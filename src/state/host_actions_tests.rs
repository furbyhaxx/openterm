use std::net::Ipv4Addr;

use chrono::Utc;
use hobel::{TextEdit, Tx};
use openterm_core::{Group, Host, Identity, ZellijPolicy};
use openterm_ssh::{LanHost, SshAuthMethod};
use uuid::Uuid;

use super::super::hosts_ui::{GroupFilter, ScanPhase, SignIn};
use super::super::overlays::Overlay;
use super::super::pages::Page;
use super::super::State;

fn group(name: &str, parent: Option<Uuid>) -> Group {
    Group {
        id: Uuid::new_v4(),
        name: name.into(),
        parent_id: parent,
        default_identity_id: None,
        default_theme_id: None,
        default_zellij: None,
        updated_at: Utc::now(),
    }
}

fn host(label: &str, address: &str, user: &str) -> Host {
    let mut h = Host::new(label, address);
    h.username = user.into();
    h
}

fn search(s: &mut State, text: &str) {
    s.hosts_ui.query = TextEdit::new(text);
}

#[test]
fn search_matches_names_users_tags_and_groups_and_an_address_becomes_the_first_row() {
    let mut s = State::default();
    let lab = group("Homelab", None);
    let mut dev = host("devsrv01", "10.0.55.50", "furbyhaxx");
    dev.tags = vec!["rust".into()];
    dev.group_id = Some(lab.id);
    s.vault.groups.push(lab);
    s.vault.hosts = vec![dev, host("pve01", "10.10.190.21", "root")];

    let names = |s: &State| -> Vec<String> {
        s.host_list()
            .sections
            .iter()
            .flat_map(|sec| sec.hosts.iter().map(|h| h.label.clone()))
            .collect()
    };
    for (text, expected) in [("furby", "devsrv01"), ("RUST", "devsrv01"), ("homelab", "devsrv01"), ("190.21", "pve01")] {
        search(&mut s, text);
        assert_eq!(names(&s), [expected], "searching {text:?}");
        assert!(s.host_list().quick.is_none(), "{text:?} is a search, not an address");
    }

    search(&mut s, "deploy@build.example.com:2222");
    let list = s.host_list();
    assert_eq!(list.quick.as_ref().map(|q| q.title.as_str()), Some("Connect to deploy@build.example.com:2222"));
    assert!(list.sections.is_empty());

    search(&mut s, "nas9");
    assert_eq!(
        s.host_list().quick.map(|q| q.title),
        Some("Connect to nas9".to_owned()),
        "a word that matches nothing can still be a host name to connect to"
    );

    search(&mut s, "10.0.55.50");
    assert!(
        s.host_list().quick.is_none(),
        "the saved host with this address is the row, not a second way to the same place"
    );
}

#[test]
fn enter_connects_the_address_row_or_else_the_first_host() {
    let mut s = State::default();
    s.vault.hosts = vec![host("pve01", "10.10.190.21", "root")];
    let pve = s.vault.hosts[0].id;

    search(&mut s, "pve");
    s.run_first_row(&mut Tx::default());
    assert_eq!(s.sessions[0].host_id, Some(pve));
    assert!(s.hosts_ui.query.text.is_empty(), "the field is spent once it connected");

    search(&mut s, "deploy@build.example.com -p 2222");
    s.run_first_row(&mut Tx::default());
    assert_eq!(s.vault.hosts.len(), 2);
    let made = s.vault.hosts.iter().find(|h| h.hostname == "build.example.com").expect("saved");
    assert_eq!((made.port, made.username.as_str()), (2222, "deploy"));
    assert_eq!(s.sessions.len(), 2);
}

#[test]
fn a_typed_name_reuses_the_saved_host_instead_of_adding_another() {
    let mut s = State::default();
    s.vault.hosts = vec![host("devsrv01", "10.0.55.50", "")];
    s.vault.identities.push(Identity {
        id: Uuid::new_v4(),
        label: "Work".into(),
        username: "deploy".into(),
        password: None,
        key_id: None,
        updated_at: Utc::now(),
    });
    s.vault.hosts[0].identity_id = Some(s.vault.identities[0].id);
    for raw in ["DEVSRV01", "10.0.55.50", "deploy@10.0.55.50"] {
        s.connect_address(raw, &mut Tx::default());
    }
    assert_eq!(s.vault.hosts.len(), 1, "name, address and the user of its login all mean this host");
    s.connect_address("alice@10.0.55.50", &mut Tx::default());
    assert_eq!(s.vault.hosts.len(), 2, "another user is another host");
}

#[test]
fn tapping_a_host_shows_its_open_terminal_and_a_new_session_adds_one() {
    let mut s = State::default();
    s.vault.hosts = vec![host("pve01", "10.10.190.21", "root")];
    let id = s.vault.hosts[0].id;
    let tx = &mut Tx::default();
    s.connect_or_show(id, tx);
    s.active_session = None;
    s.connect_or_show(id, tx);
    assert_eq!(s.sessions.len(), 1);
    assert_eq!(s.active_session, Some(s.sessions[0].id));
    s.connect_host(id, tx);
    assert_eq!(s.sessions.len(), 2);
}

#[test]
fn deleting_a_host_is_immediate_and_undo_brings_it_back() {
    let mut s = State::default();
    s.vault.hosts = vec![host("pve01", "10.10.190.21", "root"), host("nas", "10.10.190.41", "admin")];
    let id = s.vault.hosts[0].id;
    s.delete_host(id);
    assert_eq!(s.vault.hosts.len(), 1);
    assert!(s.vault.tombstones.iter().any(|t| t.kind == "host" && t.id == id));
    let notice = s.notices.items().last().expect("a notice with Undo");
    assert!(notice.action.is_some());
    let nid = notice.id;
    s.run_notice_action(nid, &mut Tx::default());
    assert!(s.vault.hosts.iter().any(|h| h.id == id && h.label == "pve01"));
    assert!(!s.vault.tombstones.iter().any(|t| t.id == id), "the delete is withdrawn for sync too");
}

#[test]
fn deleting_a_group_keeps_its_hosts_and_undo_puts_everything_back() {
    let mut s = State::default();
    let outer = group("Work", None);
    let inner = group("Production", Some(outer.id));
    let (outer_id, inner_id) = (outer.id, inner.id);
    s.vault.groups = vec![outer, inner];
    let mut a = host("a", "10.0.0.1", "root");
    a.group_id = Some(outer_id);
    let mut b = host("b", "10.0.0.2", "root");
    b.group_id = Some(inner_id);
    s.vault.hosts = vec![a, b];
    s.hosts_ui.filter = GroupFilter::Group(outer_id);

    s.delete_group(outer_id);
    assert_eq!(s.vault.hosts.len(), 2, "hosts stay");
    assert_eq!(s.vault.hosts[0].group_id, None, "and become ungrouped");
    assert_eq!(s.vault.groups.len(), 1);
    assert_eq!(s.vault.groups[0].parent_id, None, "a group inside moves up");
    assert_eq!(s.vault.hosts[1].group_id, Some(inner_id));
    assert_eq!(s.hosts_ui.filter, GroupFilter::All);

    let nid = s.notices.items().last().expect("Undo notice").id;
    s.run_notice_action(nid, &mut Tx::default());
    assert_eq!(s.vault.groups.len(), 2);
    assert_eq!(s.vault.hosts[0].group_id, Some(outer_id));
    let inner = s.vault.groups.iter().find(|g| g.id == inner_id).expect("inner group");
    assert_eq!(inner.parent_id, Some(outer_id));
    assert!(s.vault.tombstones.is_empty());
}

#[test]
fn the_editor_refuses_bad_input_and_back_asks_before_dropping_typed_changes() {
    let mut s = State::default();
    let tx = &mut Tx::default();
    s.new_host();
    assert_eq!(s.page(), Some(Page::HostEditor));
    assert!(!s.hosts_page_dirty(Page::HostEditor), "an untouched form has nothing to lose");

    s.save_host(false, tx);
    assert_eq!(s.page(), Some(Page::HostEditor), "nothing to save yet");
    assert!(s.vault.hosts.is_empty());
    assert!(s.hosts_ui.host.errors().hostname.is_some());

    s.hosts_ui.host.inputs.hostname = TextEdit::new("nas.lan");
    s.hosts_ui.host.inputs.port = TextEdit::new("70000");
    s.save_host(false, tx);
    assert!(s.vault.hosts.is_empty());
    assert!(s.hosts_ui.host.errors().port.is_some());

    assert!(s.hosts_page_dirty(Page::HostEditor));
    s.go_back(tx);
    assert!(matches!(s.overlay, Overlay::Confirm(_)), "Back asks first");
    assert_eq!(s.page(), Some(Page::HostEditor));
    s.close_overlay();

    s.hosts_ui.host.inputs.port = TextEdit::new("2200");
    s.save_host(false, tx);
    assert_eq!(s.page(), None);
    let saved = &s.vault.hosts[0];
    assert_eq!((saved.label.as_str(), saved.hostname.as_str(), saved.port), ("nas.lan", "nas.lan", 2200));
    assert_eq!(saved.username, "", "an empty user stays empty so the group's login can apply");

    s.edit_host(saved.id);
    s.go_back(tx);
    assert_eq!(s.page(), None, "closing an unchanged editor does not ask");
}

#[test]
fn saving_keeps_stored_secrets_until_the_sign_in_method_changes() {
    let mut s = State::default();
    let tx = &mut Tx::default();
    let mut h = host("box", "10.0.0.1", "root");
    h.password = Some("hunter2".into());
    h.identity_file_path = Some("~/.ssh/id_box".into());
    let id = h.id;
    s.vault.hosts = vec![h];

    s.edit_host(id);
    assert_eq!(s.hosts_ui.host.values.method, SignIn::KeyFile);
    s.hosts_ui.host.inputs.label = TextEdit::new("box renamed");
    s.save_host(false, tx);
    assert_eq!(s.vault.hosts[0].password.as_deref(), Some("hunter2"), "untouched sign-in keeps every secret");

    s.edit_host(id);
    s.hosts_ui.host.values.method = SignIn::Auto;
    s.save_host(false, tx);
    let h = &s.vault.hosts[0];
    assert_eq!((h.password.as_deref(), h.identity_file_path.as_deref()), (None, None));
}

#[test]
fn a_host_follows_its_groups_defaults_and_keeps_what_it_sets_itself() {
    let mut s = State::default();
    let login = Identity {
        id: Uuid::new_v4(),
        label: "Work".into(),
        username: "deploy".into(),
        password: Some("pw".into()),
        key_id: None,
        updated_at: Utc::now(),
    };
    let mut outer = group("Work", None);
    outer.default_identity_id = Some(login.id);
    outer.default_theme_id = Some("nord".into());
    outer.default_zellij = Some(ZellijPolicy::Off);
    let inner = group("Production", Some(outer.id));
    let mut plain = host("plain", "10.0.0.1", "");
    plain.group_id = Some(inner.id);
    let mut own = host("own", "10.0.0.2", "alice");
    own.group_id = Some(inner.id);
    own.theme_id = Some("dracula".into());
    own.zellij = ZellijPolicy::AutoAttach { session: "ops".into() };
    let (plain_id, own_id) = (plain.id, own.id);
    s.vault.identities.push(login);
    s.vault.groups = vec![outer, inner];
    s.vault.hosts = vec![plain, own];

    let spec = s.build_connect_spec(&s.vault.hosts[0].clone(), 80, 24);
    assert_eq!(spec.user, "deploy", "the login of the group one level up");
    assert!(spec.auth.iter().any(|a| matches!(a, SshAuthMethod::Password(p) if p == "pw")));
    assert!(!spec.zellij_detect, "the group turned Zellij off");
    s.connect_host(plain_id, &mut Tx::default());
    assert_eq!(s.sessions[0].theme_id.as_deref(), Some("nord"));

    let spec = s.build_connect_spec(&s.vault.hosts[1].clone(), 80, 24);
    assert_eq!(spec.user, "alice");
    assert_eq!(spec.zellij_auto_attach.as_deref(), Some("ops"));
    s.connect_host(own_id, &mut Tx::default());
    assert_eq!(s.sessions[1].theme_id.as_deref(), Some("dracula"));
}

#[test]
fn scan_results_arrive_in_order_can_be_added_and_are_then_marked() {
    let mut s = State::default();
    s.vault.hosts = vec![host("pihole", "10.0.55.2", "pi")];
    s.hosts_ui.scan.run = 3;
    s.hosts_ui.scan.phase = ScanPhase::Scanning;
    let found = |last: u8, name: Option<&str>| LanHost {
        addr: Ipv4Addr::new(10, 0, 55, last),
        name: name.map(str::to_owned),
        banner: Some("SSH-2.0-OpenSSH_9.9".into()),
    };

    assert!(s.scan_found(3, found(14, Some("nas.lan"))));
    assert!(s.scan_found(3, found(2, None)));
    assert!(!s.scan_found(3, found(14, None)), "the same address once");
    assert!(!s.scan_found(2, found(20, None)), "an older scan does not write into this one");
    let order: Vec<u8> = s.hosts_ui.scan.found.iter().map(|f| f.addr.octets()[3]).collect();
    assert_eq!(order, [2, 14]);

    assert!(s.saved_host_for(&s.hosts_ui.scan.found[0]).is_some(), "10.0.55.2 is saved already");
    assert!(s.saved_host_for(&s.hosts_ui.scan.found[1]).is_none());
    s.add_found_host(Ipv4Addr::new(10, 0, 55, 14));
    s.add_found_host(Ipv4Addr::new(10, 0, 55, 14));
    assert_eq!(s.vault.hosts.len(), 2, "adding twice adds once");
    let added = s.vault.hosts.iter().find(|h| h.hostname == "10.0.55.14").expect("added");
    assert_eq!(added.label, "nas", "the network name without its domain");
    assert!(s.saved_host_for(&s.hosts_ui.scan.found[1]).is_some());

    assert!(s.scan_finished(3, 254));
    assert_eq!(s.hosts_ui.scan.phase, ScanPhase::Done { stopped: false });
}

#[test]
fn stopping_a_scan_keeps_what_it_found() {
    let mut s = State::default();
    s.hosts_ui.scan.run = 1;
    s.hosts_ui.scan.phase = ScanPhase::Scanning;
    s.scan_found(
        1,
        LanHost {
            addr: Ipv4Addr::new(192, 168, 1, 5),
            name: None,
            banner: None,
        },
    );
    s.cancel_scan();
    assert_eq!(s.hosts_ui.scan.phase, ScanPhase::Done { stopped: true });
    assert_eq!(s.hosts_ui.scan.found.len(), 1);
    assert!(!s.scan_finished(1, 254), "a stopped scan's late finish changes nothing");
}
