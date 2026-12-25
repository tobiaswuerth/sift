use sift_convert::ConverterKind;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{Tested, convert};

pub(crate) fn page(html: &str) -> Tested<Vec<Piece>> {
    convert("page.html", html.as_bytes().to_vec())
}

pub(crate) fn block(kind: Kind, text: &str) -> Piece {
    Piece { kind, text: text.to_owned(), place: None, marked: false }
}

pub(crate) fn prose(text: &str) -> Piece {
    block(Kind::Paragraph, text)
}

#[test]
fn a_name_ending_in_html_or_htm_is_read_as_a_web_page_in_any_case() {
    let kinds = ["page.html", "PAGE.HTM", "guide.Html", "old.htm"].map(sift_convert::kind);
    let html = Some(ConverterKind { name: "html".to_owned(), version: 12, nests: false });
    assert_eq!(kinds, [html.clone(), html.clone(), html.clone(), html]);
}

#[test]
fn a_name_that_goes_on_after_html_is_no_web_page() {
    let kinds = ["page.html.bak", "page.xhtml", "html", "page.html~"].map(sift_convert::kind);
    assert_eq!(kinds, [None, None, None, None]);
}

#[test]
fn paragraphs_and_headings_of_every_level_become_blocks_in_order() -> Tested<()> {
    let html = concat!(
        "<h1>Harbour</h1><p>Ferries leave at dawn.</p><h2>Two</h2><h3>Three</h3>",
        "<h4>Four</h4><h5>Five</h5><h6>Six</h6><div>Lanterns burn.</div>",
    );
    let expected = [
        block(Kind::Heading(1), "Harbour"),
        prose("Ferries leave at dawn."),
        block(Kind::Heading(2), "Two"),
        block(Kind::Heading(3), "Three"),
        block(Kind::Heading(4), "Four"),
        block(Kind::Heading(5), "Five"),
        block(Kind::Heading(6), "Six"),
        prose("Lanterns burn."),
    ];
    assert_eq!(page(html)?, expected);
    Ok(())
}

#[test]
fn tag_names_in_upper_case_shape_blocks_like_those_in_lower_case() -> Tested<()> {
    let expected = [block(Kind::Heading(1), "Big"), prose("small")];
    assert_eq!(page("<H1>Big</H1><P>small</P>")?, expected);
    Ok(())
}

#[test]
fn list_and_definition_entries_become_items() -> Tested<()> {
    let html = "<ul><li>Rope</li><li>Lantern</li></ul><dl><dt>Term</dt><dd>Meaning</dd></dl>";
    let expected = [
        block(Kind::Item, "Rope"),
        block(Kind::Item, "Lantern"),
        block(Kind::Item, "Term"),
        block(Kind::Item, "Meaning"),
    ];
    assert_eq!(page(html)?, expected);
    Ok(())
}

#[test]
fn preformatted_text_keeps_its_line_breaks_indentation_and_decoded_entities() -> Tested<()> {
    let html = "<pre>fn moor() {\n    lantern();\n\n    a &lt; b &amp;&amp; <b>c</b>\n}</pre><p>after</p>";
    let expected = [block(Kind::Code, "fn moor() {\n    lantern();\n\n    a < b && c\n}"), prose("after")];
    assert_eq!(page(html)?, expected);
    Ok(())
}

#[test]
fn a_line_break_ends_a_line_inside_its_block() -> Tested<()> {
    let html = "<p>Pier one<br>Pier two<br/>Pier three<br />Pier four</p>";
    assert_eq!(page(html)?, [prose("Pier one\nPier two\nPier three\nPier four")]);
    Ok(())
}

#[test]
fn a_picture_contributes_its_alt_text_and_none_without_one() -> Tested<()> {
    let html = "<p>See <img src=\"a.png\" alt=\"the lantern\"> here</p><p>A<img src=\"b.png\">B</p>";
    assert_eq!(page(html)?, [prose("See the lantern here"), prose("AB")]);
    Ok(())
}

#[test]
fn an_alt_text_has_its_entities_decoded() -> Tested<()> {
    assert_eq!(page("<p><img alt=\"Tom &amp; Jerry\"></p>")?, [prose("Tom & Jerry")]);
    Ok(())
}

#[test]
fn whitespace_collapses_and_a_non_breaking_space_counts_as_whitespace() -> Tested<()> {
    let html = "<p>  Many \n\t spaces   here  </p><p>a&nbsp;&nbsp;b\u{a0}c</p>";
    assert_eq!(page(html)?, [prose("Many spaces here"), prose("a b c")]);
    Ok(())
}

#[test]
fn inline_elements_do_not_break_a_paragraph() -> Tested<()> {
    let html = "<p>a <b>bold</b> and <span class=\"x\">plain</span>text, <i>x</i>y</p>";
    assert_eq!(page(html)?, [prose("a bold and plaintext, xy")]);
    Ok(())
}

#[test]
fn text_outside_any_element_is_a_paragraph_before_and_after_blocks() -> Tested<()> {
    let expected = [prose("Plain words"), prose("Inside"), prose("after")];
    assert_eq!(page("Plain words<p>Inside</p>after")?, expected);
    Ok(())
}

#[test]
fn a_closing_tag_that_was_never_opened_changes_nothing() -> Tested<()> {
    assert_eq!(page("</div>one</span></table>two</b>")?, [prose("onetwo")]);
    Ok(())
}

#[test]
fn an_empty_document_and_one_without_text_hold_no_blocks() -> Tested<()> {
    let none: [Piece; 0] = [];
    assert_eq!(page("")?, none);
    assert_eq!(page(" \n\t\u{a0}&nbsp; ")?, none);
    assert_eq!(page("<html><head></head><body><p> </p><div><br></div></body></html>")?, none);
    assert_eq!(page("<script>x()</script><div hidden>secret</div><style>p{}</style>")?, none);
    Ok(())
}

#[test]
fn bytes_that_are_not_utf8_are_read_as_windows_1252() -> Tested<()> {
    let bytes = [b"<p>x ".as_slice(), &[0x80, b' ', 0xE4, b' ', 0x81, b' ', 0x99, b' ', 0xFF], b"</p>"].concat();
    assert_eq!(convert("page.html", bytes)?, [prose("x \u{20ac} \u{e4} \u{fffd} \u{2122} \u{ff}")]);
    Ok(())
}

#[test]
fn text_that_begins_with_a_letter_beyond_ascii_still_ends_at_the_next_tag() -> Tested<()> {
    let expected = [prose("\u{dc}ber uns"), prose("\u{20ac} 5")];
    assert_eq!(page("<p>\u{dc}ber uns</p><p>\u{20ac} 5</p>")?, expected);
    Ok(())
}

#[test]
fn utf8_with_a_mark_and_utf16_in_both_orders_are_read_by_their_mark() -> Tested<()> {
    let text = "<p>Hafen \u{e4}</p>";
    let utf8 = [[0xEF, 0xBB, 0xBF].as_slice(), text.as_bytes()].concat();
    let little = [[0xFF, 0xFE].to_vec(), text.encode_utf16().flat_map(u16::to_le_bytes).collect()].concat();
    let big = [[0xFE, 0xFF].to_vec(), text.encode_utf16().flat_map(u16::to_be_bytes).collect()].concat();
    for bytes in [utf8, little, big] {
        assert_eq!(convert("page.html", bytes)?, [prose("Hafen \u{e4}")]);
    }
    Ok(())
}

#[test]
fn a_line_break_after_a_space_starts_its_line_without_one() -> Tested<()> {
    assert_eq!(page("<p>ferry <br> leaves<br/>  at nine</p>")?, [prose("ferry\nleaves\nat nine")]);
    Ok(())
}

#[test]
fn a_text_longer_than_a_block_is_cut_at_the_ends_of_its_lines() -> Tested<()> {
    let line = format!("{}\n", "tide ".repeat(20));
    let lines = 12_000_usize;
    for (html, kind) in [
        (format!("<pre>{}</pre>after", line.repeat(lines)), Kind::Code),
        (format!("{}<p>after</p>", line.replace('\n', "<br>").repeat(lines)), Kind::Paragraph),
    ] {
        let read = page(&html)?;
        let (last, cut) = read.split_last().ok_or("blocks")?;
        assert_eq!((last, cut.len() > 1), (&prose("after"), true), "{kind:?}");
        assert!(cut.iter().all(|piece| piece.kind == kind && piece.text.ends_with("tide")), "{kind:?}");
        let told: usize = cut.iter().map(|piece| piece.text.lines().count()).sum();
        assert_eq!(told, lines, "{kind:?}");
    }
    Ok(())
}

#[test]
fn a_text_of_half_a_mebibyte_is_one_block_and_a_letter_more_makes_two_but_never_of_a_table() -> Tested<()> {
    let half = 512_usize << 10;
    let of = |length: usize| format!("{}\n{}", "a".repeat(9), "b".repeat(length - 10));
    let lengths = |name: &str, text: &str| -> Tested<Vec<usize>> {
        Ok(convert(name, text.as_bytes().to_vec())?.iter().map(|piece| piece.text.len()).collect())
    };
    for name in ["a.log", "a.html"] {
        let shown = |length: usize| if name == "a.log" { of(length) } else { format!("<pre>{}</pre>", of(length)) };
        assert_eq!(lengths(name, &shown(half))?, [half], "{name}");
        assert_eq!(lengths(name, &shown(half + 1))?, [9, half - 9], "{name}");
    }
    let steps = page(&format!("<pre>{}</pre>", "    step\n".repeat(120_000)))?;
    assert_eq!(
        steps.iter().skip(1).map(|piece| piece.text.starts_with("    step\n")).collect::<Vec<_>>(),
        [true, true]
    );
    let row = format!("<table><tr><td>a<td>b<tr><td>c<td>{}</table>", "tide ".repeat(120_000));
    assert_eq!(
        page(&row)?.iter().map(|piece| (piece.kind, piece.text.len() > half)).collect::<Vec<_>>(),
        [(Kind::Table, true)]
    );
    let words = format!("<p>{}</p>", "tide ".repeat(200_000));
    let read = page(&words)?;
    assert!(read.iter().all(|piece| piece.text.split(' ').all(|word| word == "tide")), "a word is cut in two");
    Ok(())
}
