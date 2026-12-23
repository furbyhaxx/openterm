use super::*;

fn lines(term: &mut OpenTerm, text: &[&str]) {
    for line in text {
        term.feed(line.as_bytes());
        term.feed(b"\r\n");
    }
}

#[test]
fn matches_report_cell_columns_for_wide_characters() {
    let mut term = OpenTerm::new(30, 6, 100);
    term.feed("ab漢字cd漢".as_bytes());
    term.search_set("cd");
    assert_eq!(term.search_status().total, 1);
    assert_eq!(term.search_hits_on(0), vec![RowHit { first: 6, last: 7, current: true }]);

    term.search_set("漢");
    let hits = term.search_hits_on(0);
    assert_eq!(
        hits,
        vec![
            RowHit { first: 2, last: 3, current: false },
            RowHit { first: 8, last: 9, current: true },
        ],
        "a wide character covers two columns, and the match nearest the bottom is current"
    );
}

#[test]
fn smart_case_matches_any_case_until_the_query_has_a_capital() {
    let mut term = OpenTerm::new(30, 6, 100);
    term.feed(b"Foo foo FOO");
    term.search_set("foo");
    assert_eq!(term.search_status().total, 3);
    term.search_set("Foo");
    assert_eq!(term.search_status().total, 1);
    term.search_set("ÄRGER");
    term.feed(b"\r\n\xc3\xa4rger \xc3\x84RGER");
    assert_eq!(term.search_status().total, 1, "a capital makes it case-sensitive, accents included");
    term.search_set("ärger");
    assert_eq!(term.search_status().total, 2);
}

#[test]
fn a_match_can_cross_a_wrapped_row_but_not_a_line_break() {
    let mut term = OpenTerm::new(10, 6, 100);
    term.feed(b"0123456789abcdef\r\nxyz\r\nmno");
    term.search_set("89ab");
    let status = term.search_status();
    assert_eq!(status.total, 1);
    assert_eq!(term.search_hits_on(0), vec![RowHit { first: 8, last: 9, current: true }]);
    assert_eq!(term.search_hits_on(1), vec![RowHit { first: 0, last: 1, current: true }]);

    term.search_set("fxyz");
    assert_eq!(term.search_status().total, 0, "a hard line break ends the line");
    term.search_set("zm");
    assert_eq!(term.search_status().total, 0);
}

#[test]
fn stepping_wraps_around_and_centres_the_match() {
    let mut term = OpenTerm::new(30, 10, 500);
    for n in 0..120 {
        let text = if n == 20 || n == 90 { format!("needle {n}") } else { format!("hay {n}") };
        lines(&mut term, &[&text]);
    }
    term.search_set("needle");
    let centre = term.rows() / 2;
    assert_eq!(term.search_status(), SearchStatus { total: 2, current: Some(1), capped: false });
    assert!(term.search_hits_on(centre)[0].current, "the newest match sits in the middle of the view");

    term.search_prev();
    assert_eq!(term.search_status().current, Some(0));
    assert!(term.search_hits_on(centre)[0].current, "the older one is centred too");
    assert!(term.dump_text().contains("needle 20"));

    term.search_prev();
    assert_eq!(term.search_status().current, Some(1), "stepping back from the first wraps to the last");
    term.search_next();
    assert_eq!(term.search_status().current, Some(0), "and forward from the last wraps to the first");
}

#[test]
fn a_match_already_in_view_is_not_scrolled() {
    let mut term = OpenTerm::new(30, 10, 500);
    lines(&mut term, &["hello", "world"]);
    term.search_set("hello");
    assert_eq!(term.display_offset(), 0);
}

#[test]
fn results_follow_new_output_and_keep_the_current_match() {
    let mut term = OpenTerm::new(30, 6, 500);
    lines(&mut term, &["a one", "b", "c", "d one", "e", "f"]);
    term.search_set("one");
    term.search_prev();
    assert_eq!(term.search_status(), SearchStatus { total: 2, current: Some(0), capped: false });
    lines(&mut term, &["g one", "h", "i"]);
    let status = term.search_status();
    assert_eq!(status.total, 3);
    assert_eq!(status.current, Some(0), "output scrolled the text up; the same match stays current");
}

#[test]
fn the_number_of_matches_is_bounded() {
    let mut term = OpenTerm::new(80, 6, 5_000);
    for _ in 0..(MAX_SEARCH_HITS / 10 + 50) {
        term.feed("x".repeat(80).as_bytes());
    }
    term.search_set("x");
    let status = term.search_status();
    assert_eq!(status.total, MAX_SEARCH_HITS);
    assert!(status.capped);
}

#[test]
fn clearing_ends_the_highlights() {
    let mut term = OpenTerm::new(30, 6, 100);
    term.feed(b"find me");
    term.search_set("me");
    assert!(!term.search_hits_on(0).is_empty());
    term.search_clear();
    assert!(term.search_hits_on(0).is_empty());
    assert_eq!(term.search_status(), SearchStatus::default());
}
