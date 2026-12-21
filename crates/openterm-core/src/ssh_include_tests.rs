use std::collections::HashMap;

use super::*;
use crate::config_to_hosts;

fn file(path: &str, text: &str) -> IncludedFile {
    IncludedFile {
        path: path.into(),
        text: text.into(),
    }
}

#[test]
fn include_patterns_handles_case_quotes_and_multiple_arguments() {
    let cfg = "# Include ignored.d/*\n\
               Include config.d/*.conf  ~/extra/hosts\n\
               include \"/srv/my hosts/*\"\n\
               Host a\n  HostName a.example\n";
    assert_eq!(
        include_patterns(cfg),
        vec!["config.d/*.conf", "~/extra/hosts", "/srv/my hosts/*"]
    );
}

#[test]
fn include_paths_resolve_like_openssh() {
    assert_eq!(resolve_include_path("config.d/*", "/home/u"), "/home/u/.ssh/config.d/*");
    assert_eq!(resolve_include_path("~/hosts", "/home/u/"), "/home/u/hosts");
    assert_eq!(resolve_include_path("/etc/ssh/x", "/home/u"), "/etc/ssh/x");
    assert_eq!(resolve_include_path("../shared/y", "/home/u"), "/home/u/shared/y");
    assert_eq!(expand_remote_path("%d/.ssh//id_x", "/home/u"), "/home/u/.ssh/id_x");
    assert_eq!(expand_remote_path("keys/./id_x", "/home/u"), "/home/u/keys/id_x");
}

#[test]
fn glob_matches_segments() {
    assert!(glob_match("*.conf", "work.conf"));
    assert!(!glob_match("*.conf", "work.conf.bak"));
    assert!(glob_match("host-??", "host-01"));
    assert!(!glob_match("host-??", "host-1"));
    assert!(glob_match("[a-c]*", "beta"));
    assert!(!glob_match("[!a-c]*", "beta"));
    assert!(glob_match("*", ""));
    assert!(glob_match("a*b*c", "aXXbYYc"));
    assert!(!glob_match("a*b*c", "aXXbYY"));
    assert!(glob_match("[ab", "[ab"), "an unclosed class is literal");
    assert!(!has_glob_chars("config.d"));
    assert!(has_glob_chars("config.d/*"));
}

#[test]
fn flatten_splices_nested_includes_in_place() {
    let root = "Host one\n  HostName 1.1.1.1\nInclude work.d/*\nHost last\n  HostName 9.9.9.9\n";
    let mut includes = HashMap::new();
    includes.insert(
        "work.d/*".to_owned(),
        vec![
            file("/h/.ssh/work.d/a", "Host a\n  HostName 2.2.2.2\nInclude nested\n"),
            file("/h/.ssh/work.d/b", "Host b\n  HostName 3.3.3.3\n"),
        ],
    );
    includes.insert(
        "nested".to_owned(),
        vec![file("/h/.ssh/nested", "Host n\n  HostName 4.4.4.4\n")],
    );

    let flat = flatten_includes(root, "/h/.ssh/config", &includes);
    let (hosts, _) = config_to_hosts(&flat);
    let order: Vec<&str> = hosts.iter().map(|h| h.label.as_str()).collect();
    assert_eq!(order, ["one", "a", "n", "b", "last"]);
    assert_eq!(hosts[2].hostname, "4.4.4.4");
}

#[test]
fn flatten_cuts_cycles_and_skips_unfetched_patterns() {
    let root = "Include a\nInclude missing\nHost root\n  HostName r\n";
    let mut includes = HashMap::new();
    includes.insert(
        "a".to_owned(),
        vec![file("/h/.ssh/a", "Include b\nHost a\n  HostName a\n")],
    );
    includes.insert(
        "b".to_owned(),
        vec![file("/h/.ssh/b", "Include a\nInclude config\nHost b\n  HostName b\n")],
    );
    includes.insert("config".to_owned(), vec![file("/h/.ssh/config", "Host self\n")]);

    let flat = flatten_includes(root, "/h/.ssh/config", &includes);
    let (hosts, _) = config_to_hosts(&flat);
    let order: Vec<&str> = hosts.iter().map(|h| h.label.as_str()).collect();
    assert_eq!(order, ["b", "a", "root"]);
}

#[test]
fn include_inside_a_host_block_continues_that_block() {
    let root = "Host app\n  HostName app.example\n  Include app-opts\nHost other\n  HostName o\n";
    let mut includes = HashMap::new();
    includes.insert(
        "app-opts".to_owned(),
        vec![file("/h/.ssh/app-opts", "  User deploy\n  Port 2200\n")],
    );
    let flat = flatten_includes(root, "/h/.ssh/config", &includes);
    let (hosts, _) = config_to_hosts(&flat);
    assert_eq!(hosts[0].username, "deploy");
    assert_eq!(hosts[0].port, 2200);
    assert_eq!(hosts[1].port, 22);
}
