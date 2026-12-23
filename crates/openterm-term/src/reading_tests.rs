use super::*;

fn flood(term: &mut OpenTerm, from: usize, to: usize) {
    for n in from..to {
        term.feed(format!("line {n}\r\n").as_bytes());
    }
}

#[test]
fn scrolling_up_pins_the_text_and_counts_what_arrives_below() {
    let mut term = OpenTerm::new(30, 6, 500);
    flood(&mut term, 0, 40);
    term.scroll_display(8);
    let top = term.line_text(term.viewport_abs_line(0));
    assert_eq!(term.new_lines_below(), 0);

    flood(&mut term, 40, 47);
    assert_eq!(term.line_text(term.viewport_abs_line(0)), top, "new output does not move the text being read");
    assert_eq!(term.display_offset(), 15);
    assert_eq!(term.new_lines_below(), 7);

    term.scroll_display(-12);
    assert_eq!(term.new_lines_below(), 3, "only the new lines still below the view count");
    term.scroll_to_bottom();
    assert_eq!(term.new_lines_below(), 0);
    flood(&mut term, 47, 50);
    assert_eq!(term.new_lines_below(), 0, "at the bottom nothing is behind");
}

#[test]
fn reading_at_the_scrollback_limit_clamps_to_the_oldest_line_and_still_counts() {
    let mut term = OpenTerm::new(30, 5, 20);
    flood(&mut term, 0, 100);
    assert_eq!(term.history_size(), 20);
    assert_eq!(term.lines_scrolled(), 96, "every line pushed into history is counted, evicted or not");

    term.scroll_display(8);
    flood(&mut term, 100, 112);
    assert!(term.display_offset() <= 20, "the view cannot leave the history that exists");
    assert_eq!(term.history_size(), 20);
    assert_eq!(term.new_lines_below(), 12.min(term.display_offset()));
    assert_eq!(term.lines_scrolled(), 108);
}

#[test]
fn a_selected_line_keeps_its_serial_while_output_scrolls() {
    let mut term = OpenTerm::new(30, 5, 50);
    flood(&mut term, 0, 10);
    let line = term.viewport_abs_line(1);
    let text = term.line_text(line);
    let serial = term.line_serial(line);
    flood(&mut term, 10, 20);
    assert_eq!(term.line_text(term.line_from_serial(serial)), text);
}

#[test]
fn a_flood_of_output_is_taken_in_slices_without_losing_lines() {
    let mut term = OpenTerm::new(80, 24, 10_000);
    let chunk = "y\r\n".repeat(100_000);
    let started = std::time::Instant::now();
    term.feed(chunk.as_bytes());
    let took = started.elapsed();
    eprintln!("300000-byte flood fed in {took:?}");
    assert_eq!(term.lines_scrolled(), 100_000 - 23);
    assert_eq!(term.history_size(), 10_000);
}

#[test]
fn skipped_output_cuts_a_half_read_escape_sequence_and_says_so() {
    let mut term = OpenTerm::new(60, 6, 100);
    term.feed(b"before \x1b]8;;https://exa");
    term.mark_output_lost(5000);
    term.feed(b"after");
    let text = term.dump_text();
    assert!(text.contains("5 KiB of output skipped"), "{text}");
    assert!(text.contains("after"), "the parser reads on instead of finishing the cut sequence: {text}");
}

#[test]
fn a_cursor_style_the_program_set_is_told_from_the_default() {
    let mut term = OpenTerm::new(30, 6, 100);
    assert!(!term.cursor().program_set);
    term.feed(b"\x1b[6 q");
    let steady_bar = term.cursor();
    assert_eq!((steady_bar.shape, steady_bar.blinking, steady_bar.program_set), (CursorShapeKind::Beam, false, true));
    term.feed(b"\x1b[3 q");
    let blinking_underline = term.cursor();
    assert_eq!((blinking_underline.shape, blinking_underline.blinking), (CursorShapeKind::Underline, true));
    term.feed(b"\x1b[0 q");
    assert!(!term.cursor().program_set, "DECSCUSR 0 gives the choice back to the user's default");
    term.feed(b"\x1b[?25l");
    assert!(!term.cursor().visible);
}

#[test]
fn a_new_scrollback_limit_takes_effect_on_a_running_terminal() {
    let mut term = OpenTerm::new(20, 4, 100);
    flood(&mut term, 0, 90);
    term.set_scrollback_limit(30);
    assert_eq!(term.history_size(), 30);
    let text = term.all_text();
    assert!(text.contains("line 89") && !text.contains("line 20"));

    term.set_scrollback_limit(60);
    flood(&mut term, 90, 140);
    assert!(term.all_text().contains("line 81"), "more lines stay now");
}
