use crate::office::Tested;
use crate::open_kit::body_of;
use crate::open_kit::grid;
use crate::open_kit::line;
use crate::open_kit::refusal_of;
use crate::open_kit::text_document;
use crate::open_kit::words;

const NOTES: usize = 1_400_000;

const KIBS_A_FILE_MAY_HOLD: usize = 64 << 10;

const TABLES_AROUND: usize = 12;

const TOO_MUCH: &str = "the file holds more text than the converter returns";

fn full(beside: &str) -> String {
    words(&format!("{}{beside}", "<text:s text:c=\"1024\"/>".repeat(KIBS_A_FILE_MAY_HOLD)))
}

fn read_before_a_full_paragraph(xml: &str) -> Tested<Vec<String>> {
    let read = text_document("", &[xml, &full("")].concat())?;
    Ok(read.into_iter().map(|piece| piece.text).collect())
}

#[test]
fn notes_without_end_inside_one_paragraph_are_refused() -> Tested<()> {
    let notes = "<text:p/>".repeat(NOTES);
    assert_eq!(refusal_of("notes.odt", body_of("text", "", &words(&format!("a{notes}")))?)?, TOO_MUCH);
    Ok(())
}

#[test]
fn a_paragraph_may_hold_as_much_text_as_a_file_and_no_letter_more() -> Tested<()> {
    assert_eq!(read_before_a_full_paragraph("")?, Vec::<String>::new());
    assert_eq!(refusal_of("full.odt", body_of("text", "", &full("a"))?)?, TOO_MUCH);
    Ok(())
}

#[test]
fn a_text_inside_tables_inside_tables_is_let_go_with_the_outermost_table() -> Tested<()> {
    let cell = |inner: &str| line(&format!("<table:table-cell>{inner}</table:table-cell>"));
    let tables = (0..TABLES_AROUND).fold(words("w"), |inner, _| grid("T", &[cell(&inner), cell("")].concat()));
    let read = read_before_a_full_paragraph(&tables)?;
    assert_eq!(read.iter().map(|text| text.matches('w').count()).collect::<Vec<_>>(), [1]);
    Ok(())
}

#[test]
fn a_paragraph_and_its_notes_are_let_go_once_they_are_read() -> Tested<()> {
    let veiled = words("secret<text:hidden-paragraph text:is-hidden=\"true\"/>");
    let notes = [veiled, words(&["a", &words("b"), &words(""), &words(&words("c"))].concat())].concat();
    assert_eq!(read_before_a_full_paragraph(&notes)?, ["a", "b", "c"]);
    Ok(())
}
