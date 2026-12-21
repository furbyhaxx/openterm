use base64::Engine as _;

use super::*;

#[test]
fn parses_ansi_colors_and_search() {
    let mut term = OpenTerm::new(40, 10, 500);
    term.feed(b"\x1b[32mhello\x1b[0m world\r\nsecond line");
    assert!(term.dump_text().contains("hello world"));
    let hits = term.search("SECOND");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].start_col, 0);
}

#[test]
fn decodes_kitty_direct_and_chunked_rgba_image() {
    let mut term = OpenTerm::new(40, 10, 500);
    // 1x1 red RGBA pixel
    let b64 = base64::engine::general_purpose::STANDARD.encode([255u8, 0, 0, 255]);
    let seq = format!("\x1b_Ga=T,f=32,s=1,v=1,i=7,c=2,r=1;{b64}\x1b\\");
    term.feed(seq.as_bytes());
    assert_eq!(term.images.len(), 1);
    assert_eq!(term.images.get(7).unwrap().rgba.as_ref(), &[255, 0, 0, 255]);
    assert_eq!(term.visible_placements().len(), 1);

    // Delete by image id
    term.feed(b"\x1b_Ga=d,d=i,i=7\x1b\\");
    assert!(term.images.is_empty());
}

#[test]
fn decodes_iterm2_osc1337_inline_png() {
    let mut img = image::RgbaImage::new(2, 2);
    for p in img.pixels_mut() {
        *p = image::Rgba([0, 200, 100, 255]);
    }
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
    let seq = format!("\x1b]1337;File=inline=1;width=4;height=2:{b64}\x07");

    let mut term = OpenTerm::new(40, 12, 500);
    term.feed(seq.as_bytes());
    assert_eq!(term.images.len(), 1);
    let (pl, _) = term.visible_placements()[0];
    assert_eq!(pl.cols, 4);
    assert_eq!(pl.rows, 2);
}

#[test]
fn demuxes_osc52_and_osc7() {
    let mut term = OpenTerm::new(40, 10, 500);
    term.feed(b"\x1b]7;file://devsrv01/home/user\x07\x1b]52;c;aGVsbG8=\x1b\\");
    let events = term.drain_events();
    assert!(events.iter().any(|e| matches!(e, TermEvent::CwdChanged(u) if u.contains("/home/user"))));
    assert!(events.iter().any(|e| matches!(e, TermEvent::ClipboardWrite(d) if d == "aGVsbG8=")));
}

#[test]
fn paste_strips_nested_end_marker() {
    let raw = "ls\x1b[201~;rm -rf /";
    let encoded = encode_paste(raw, true);
    let text = String::from_utf8(encoded).unwrap();
    assert!(text.starts_with("\x1b[200~"));
    assert!(text.ends_with("\x1b[201~"));
    assert_eq!(text.matches("\x1b[201~").count(), 1);
}

#[test]
fn mouse_sgr_encodes_1based_coords() {
    assert_eq!(
        encode_mouse_sgr(0, 4, 2, true),
        b"\x1b[<0;5;3M"
    );
}

#[test]
fn images_scroll_into_history_and_hide_in_alt_screen() {
    let mut term = OpenTerm::new(40, 6, 100);
    let b64 = base64::engine::general_purpose::STANDARD.encode([0u8, 255, 128, 255]);
    let seq = format!("\x1b_Ga=T,f=32,s=1,v=1,i=9,c=4,r=1,q=2;{b64}\x1b\\");
    term.feed(seq.as_bytes());
    let (_, initial_row) = term.visible_placements()[0];
    assert_eq!(initial_row, 0);

    // Scroll past bottom so history grows by 4 lines (1 from r=1 + 8 newlines on 6-row screen).
    term.feed(b"\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n");
    assert!(term.visible_placements().is_empty(), "scrolled-off image must leave viewport");

    // Scroll back up into history: image returns at row 0!
    term.scroll_display(4);
    assert_eq!(term.visible_placements().len(), 1);

    // Entering alternate screen (Zellij/vim/htop) hides main-screen images.
    term.scroll_to_bottom();
    term.feed(b"\x1b[?1049h");
    term.scroll_display(0);
    assert!(term.visible_placements().is_empty());
    term.feed(b"\x1b[?1049l");
}
