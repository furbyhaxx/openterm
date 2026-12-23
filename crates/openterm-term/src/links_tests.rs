use super::*;
use crate::urls::find_urls;

fn urls_in(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    find_urls(&chars).into_iter().map(|(s, e)| chars[s..e].iter().collect()).collect()
}

#[test]
fn plain_urls_stop_before_the_punctuation_around_them() {
    assert_eq!(urls_in("see https://example.com/a, then"), ["https://example.com/a"]);
    assert_eq!(urls_in("(https://en.wikipedia.org/wiki/Rust_(language))."), ["https://en.wikipedia.org/wiki/Rust_(language)"]);
    assert_eq!(urls_in("[https://a.example/b]"), ["https://a.example/b"]);
    assert_eq!(urls_in("\"http://x.example/?q=1&r=2\""), ["http://x.example/?q=1&r=2"]);
    assert_eq!(urls_in("done: http://localhost:8080/health!"), ["http://localhost:8080/health"]);
}

#[test]
fn every_supported_scheme_is_found_and_unsupported_ones_are_not() {
    let text = "ssh://me@box:2222 sftp://box/srv ftp://f.example file:///tmp/x.txt mailto:a@b.example ws://no javascript:alert(1) http:// xhttp://no.example";
    assert_eq!(
        urls_in(text),
        ["ssh://me@box:2222", "sftp://box/srv", "ftp://f.example", "file:///tmp/x.txt", "mailto:a@b.example"]
    );
}

#[test]
fn an_os_hyperlink_opens_its_target_not_its_text() {
    let mut term = OpenTerm::new(40, 6, 100);
    term.feed(b"go \x1b]8;;https://example.com/real\x1b\\click here\x1b]8;;\x1b\\ now");
    let link = term.link_at(0, 5).expect("the text is a link");
    assert_eq!(link.url, "https://example.com/real");
    assert_eq!(link.text, "click here");
    assert!(link.hyperlink && link.text_differs());
    assert_eq!((link.start, link.end), ((0, 3), (0, 12)));
    assert!(term.link_at(0, 1).is_none(), "text before it is not part of it");
    assert!(term.link_at(0, 14).is_none(), "nor text after it");
}

#[test]
fn an_os_hyperlink_to_an_unsupported_scheme_is_not_a_link() {
    let mut term = OpenTerm::new(40, 6, 100);
    term.feed(b"\x1b]8;;javascript:alert(1)\x1b\\tap me\x1b]8;;\x1b\\ \x1b]8;;intent://x#Intent;end\x1b\\or me\x1b]8;;\x1b\\");
    assert!(term.link_at(0, 2).is_none());
    assert!(term.link_at(0, 9).is_none());
}

#[test]
fn a_url_the_terminal_wrapped_is_one_link_on_every_row() {
    let mut term = OpenTerm::new(20, 6, 100);
    term.feed(b"go https://example.com/a/very/long/path/segment now");
    let from_first = term.link_at(0, 5).expect("link on the first row");
    let from_last = term.link_at(2, 3).expect("link on the last row");
    assert_eq!(from_first, from_last);
    assert_eq!(from_first.url, "https://example.com/a/very/long/path/segment");
    assert_eq!(from_first.start, (0, 3));
    assert_eq!(from_first.end.0, 2);
    assert_eq!(from_first.columns_on(1, 20), Some((0, 19)));
    assert!(term.link_at(2, 19).is_none(), "the word after it is not part of it");
}

#[test]
fn a_url_after_wide_characters_is_found_at_its_own_columns() {
    let mut term = OpenTerm::new(40, 6, 100);
    term.feed("漢字 https://example.com/x".as_bytes());
    let link = term.link_at(0, 10).expect("the url");
    assert_eq!(link.start, (0, 5));
    assert!(term.link_at(0, 1).is_none());
    assert_eq!(term.link_at(0, 5).as_ref(), Some(&link));
}
