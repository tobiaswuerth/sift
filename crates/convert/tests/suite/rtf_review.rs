use sift_core::text::Kind;

use crate::html_text::{block, prose};
use crate::office::{Tested, convert, joined};
use crate::rtf_text::{refused, rich};

const MOST_COLUMNS: usize = 1 << 14;
const MOST_GROUPS: usize = 256;
const CELLS_NEVER_ENDED: usize = 20_000;
const TOO_WIDE: &str = "a table holds more columns than the converter reads";
const UNREAD: &str = "holds text in the code page 1361, which is not read";

fn cells(count: usize) -> String {
    joined(0..count, |_| r"\cell ".to_owned())
}

#[test]
fn a_fromhtml_word_after_the_text_has_begun_throws_no_text_away() -> Tested<()> {
    assert_eq!(rich(r" Long text\par{\*\x\fromhtml1}")?, vec![prose("Long text")]);
    assert_eq!(rich(r" Long text\par\fromhtml1 ")?, vec![prose("Long text")]);
    Ok(())
}

#[test]
fn only_fromhtml_without_a_number_or_with_one_switches_web_mode_on() -> Tested<()> {
    assert_eq!(rich(r"\fromhtml One\par Two")?, vec![prose("One Two")]);
    assert_eq!(rich(r"\fromhtml0 One\par Two")?, vec![prose("One"), prose("Two")]);
    Ok(())
}

#[test]
fn text_after_the_closing_brace_of_the_document_is_not_read() -> Tested<()> {
    assert_eq!(convert("note.rtf", br"{\rtf1 A\par} trailing words".to_vec())?, vec![prose("A")]);
    Ok(())
}

#[test]
fn a_second_document_after_the_first_is_not_read() -> Tested<()> {
    assert_eq!(convert("note.rtf", br"{\rtf1 A\par}{\rtf1 B\par}".to_vec())?, vec![prose("A")]);
    Ok(())
}

#[test]
fn an_escaped_byte_in_a_style_name_of_an_unread_code_page_refuses_nothing() -> Tested<()> {
    let read = rich(r"\ansicpg1361{\stylesheet{\s15 \'d0\'65;}}Plain English\par")?;
    assert_eq!(read, vec![prose("Plain English")]);
    Ok(())
}

#[test]
fn a_raw_byte_in_a_style_name_of_an_unread_code_page_refuses_nothing() -> Tested<()> {
    let bytes = b"{\\rtf1\\ansicpg1361{\\stylesheet{\\s15 \xD0e;}}Plain English\\par}".to_vec();
    assert_eq!(convert("note.rtf", bytes)?, vec![prose("Plain English")]);
    Ok(())
}

#[test]
fn a_heading_style_is_known_beside_a_style_name_that_cannot_be_read() -> Tested<()> {
    let read = rich(r"\ansicpg1361{\stylesheet{\s15 \'d0\'65;}{\s1 heading 1;}}\pard\s1 Harbour\par")?;
    assert_eq!(read, vec![block(Kind::Heading(1), "Harbour")]);
    Ok(())
}

#[test]
fn an_escaped_byte_that_a_wrapped_page_leaves_out_refuses_nothing() -> Tested<()> {
    let read = rich(r"\ansicpg1361\fromhtml1{\*\htmltag64 <p>}Plain English\htmlrtf \'d0\'65\par\htmlrtf0 ")?;
    assert_eq!(read, vec![prose("Plain English")]);
    Ok(())
}

#[test]
fn a_raw_byte_that_a_wrapped_page_leaves_out_refuses_nothing() -> Tested<()> {
    let bytes = b"{\\rtf1\\ansicpg1361\\fromhtml1{\\*\\htmltag64 <p>}Plain English\\htmlrtf \xD0e\\htmlrtf0 }".to_vec();
    assert_eq!(convert("note.rtf", bytes)?, vec![prose("Plain English")]);
    Ok(())
}

#[test]
fn bytes_of_an_unread_code_page_in_tables_and_notes_about_the_file_refuse_nothing() -> Tested<()> {
    let destinations: [&[u8]; 3] = [b"\\fonttbl{\\f0 ", b"\\info{\\title ", b"\\*\\generator{"];
    for destination in destinations {
        let parts: [&[u8]; 3] = [b"{\\rtf1\\ansicpg1361{", destination, b"\\'d0\\'65\xD0e;}}Plain English\\par}"];
        assert_eq!(convert("note.rtf", parts.concat())?, vec![prose("Plain English")]);
    }
    Ok(())
}

#[test]
fn binary_data_in_the_fallback_of_a_unicode_number_is_passed_over_as_one_item() -> Tested<()> {
    assert_eq!(rich(r" \uc1\u8212\bin4 abcd tail\par")?, vec![prose("\u{2014} tail")]);
    assert_eq!(rich(r" \uc2\u8212\bin2 XY? tail\par")?, vec![prose("\u{2014} tail")]);
    Ok(())
}

#[test]
fn braces_in_binary_data_of_a_fallback_are_not_read_as_braces() -> Tested<()> {
    assert_eq!(rich(r" \uc1\u8212\bin4 }}{{ tail\par")?, vec![prose("\u{2014} tail")]);
    assert_eq!(rich(r" \uc1\u8212\bin4 }\v  tail\par")?, vec![prose("\u{2014} tail")]);
    Ok(())
}

#[test]
fn a_row_is_refused_at_its_first_cell_too_many_before_the_rest_is_read() -> Tested<()> {
    let row = cells(MOST_COLUMNS.saturating_add(1));
    let deeper = "{".repeat(MOST_GROUPS);
    let said = refused(format!("{{\\rtf1\\trowd {row}{deeper}").into_bytes())?;
    assert_eq!(said, TOO_WIDE);
    Ok(())
}

#[test]
fn a_row_with_too_many_cells_is_refused_whether_or_not_it_ends() -> Tested<()> {
    let ended = format!("{{\\rtf1\\trowd {}\\row}}", cells(MOST_COLUMNS.saturating_add(1)));
    assert_eq!(refused(ended.into_bytes())?, TOO_WIDE);
    let unended = format!("{{\\rtf1\\trowd {}}}", cells(CELLS_NEVER_ENDED));
    assert_eq!(refused(unended.into_bytes())?, TOO_WIDE);
    Ok(())
}

#[test]
fn a_byte_of_an_unread_code_page_in_a_note_refuses_the_file() -> Tested<()> {
    assert_eq!(refused(br"{\rtf1\ansicpg1361 Body{\footnote \'d0\'65}}".to_vec())?, UNREAD);
    Ok(())
}

#[test]
fn a_byte_of_an_unread_code_page_in_the_markup_of_a_wrapped_page_refuses_it_and_outside_one_refuses_nothing()
-> Tested<()> {
    assert_eq!(refused(br"{\rtf1\ansicpg1361\fromhtml1{\*\htmltag64 <p>}\'d0\'65}".to_vec())?, UNREAD);
    assert_eq!(refused(br"{\rtf1\ansicpg1361\htmlrtf \'d0\'65}".to_vec())?, UNREAD);
    assert_eq!(refused(br"{\rtf1\ansicpg1361\fromhtml1{\*\htmltag64 <p>\'d0\'65}Plain}".to_vec())?, UNREAD);
    assert_eq!(rich(r"\ansicpg1361{\*\htmltag64 <p>\'d0\'65}Plain English\par")?, vec![prose("Plain English")]);
    Ok(())
}

#[test]
fn a_file_that_ends_inside_its_groups_keeps_the_note_and_the_text_it_had_begun() -> Tested<()> {
    let read = |body: &str| convert("note.rtf", body.as_bytes().to_vec());
    assert_eq!(read(r"{\rtf1 Body{\footnote Tides {\i turn")?, [prose("Body"), prose("Tides turn")]);
    assert_eq!(read(r"{\rtf1 Body{\footnote Tides")?, [prose("Body"), prose("Tides")]);
    assert_eq!(read(r"{\rtf1 Body {\b text")?, [prose("Body text")]);
    assert_eq!(read(r"{\rtf1 Body{\v{\footnote Tides")?, [prose("Body")]);
    Ok(())
}
