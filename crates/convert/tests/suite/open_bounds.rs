use sift_convert::ConvertFault;

use crate::office::{Files, Tested};
use crate::open_kit::{answered_by_the_worker, body_of, content, grid, line, refusal_of, text_document, words};

const ANSWERED: &str = "answered";
const LONG_CELL: usize = 64 << 10;
const CELLS_BELOW_THE_LIMIT: usize = 1_000;
const TABLES_INSIDE_TABLES: usize = 12;
const MOST_REPEATS: usize = 16_384;
const BLANKS: usize = 1 << 20;
const SPACE_SIGNS: usize = 300_000;
const NOTES: usize = 1_400_000;
const KIBS_A_FILE_MAY_HOLD: usize = 64 << 10;
const EMPTY_TABLES: usize = 60;
const TABLES_AROUND: usize = 12;
const TOO_MUCH: &str = "the file holds more text than the converter returns";

fn settled(bytes: Vec<u8>) -> Tested<String> {
    Ok(match answered_by_the_worker("held.odt", bytes)? {
        Ok(_) | Err(ConvertFault::Refused(_)) => ANSWERED.to_owned(),
        Err(fault) => fault.to_string(),
    })
}

fn nested(tables: usize) -> String {
    let text = format!("<text:p>{}</text:p>", "w".repeat(LONG_CELL));
    let copies = format!(
        "<table:table-cell table:number-columns-repeated=\"{CELLS_BELOW_THE_LIMIT}\">{text}</table:table-cell>"
    );
    (0..tables).fold(String::new(), |inner, _| {
        grid("T", &line(&format!("{copies}<table:table-cell>{inner}</table:table-cell>")))
    })
}

#[test]
fn tables_inside_tables_that_each_hold_less_than_the_limit_do_not_end_the_worker() -> Tested<()> {
    assert_eq!(settled(body_of("text", "", &nested(TABLES_INSIDE_TABLES))?)?, ANSWERED);
    Ok(())
}

#[test]
fn a_repeated_row_of_a_cell_full_of_blanks_is_answered_in_time() -> Tested<()> {
    let cell = format!("<table:table-cell><text:p>a{}b</text:p></table:table-cell>", " ".repeat(BLANKS));
    let row = format!("<table:table-row table:number-rows-repeated=\"{MOST_REPEATS}\">{cell}</table:table-row>");
    assert_eq!(settled(body_of("text", "", &grid("T", &row))?)?, ANSWERED);
    Ok(())
}

#[test]
fn a_paragraph_of_signs_for_many_spaces_does_not_end_the_worker() -> Tested<()> {
    let signs = "<text:s text:c=\"1024\"/>".repeat(SPACE_SIGNS);
    let xml = content("", &format!("<office:text><text:p>a{signs}b</text:p></office:text>"));
    assert_eq!(settled(Files::new().stored("content.xml", &xml).zipped()?)?, ANSWERED);
    Ok(())
}

#[test]
fn empty_merged_cells_of_tables_inside_tables_are_counted_together() -> Tested<()> {
    let tall = "<table:table-cell table:number-columns-repeated=\"16384\" table:number-rows-spanned=\"64\"/>";
    let rows = format!("<table:table-row table:number-rows-repeated=\"60\">{tall}</table:table-row>");
    let tables = (0..EMPTY_TABLES).fold(String::new(), |inner, _| {
        grid("T", &[rows.clone(), line(&format!("<table:table-cell>{inner}</table:table-cell>"))].concat())
    });
    assert_eq!(settled(body_of("text", "", &tables)?)?, ANSWERED);
    Ok(())
}

#[test]
fn notes_without_end_inside_one_paragraph_are_refused() -> Tested<()> {
    let notes = "<text:p/>".repeat(NOTES);
    assert_eq!(refusal_of("notes.odt", body_of("text", "", &words(&format!("a{notes}")))?)?, TOO_MUCH);
    Ok(())
}

fn full(beside: &str) -> String {
    words(&format!("{}{beside}", "<text:s text:c=\"1024\"/>".repeat(KIBS_A_FILE_MAY_HOLD)))
}

fn read_before_a_full_paragraph(xml: &str) -> Tested<Vec<String>> {
    let read = text_document("", &[xml, &full("")].concat())?;
    Ok(read.into_iter().map(|piece| piece.text).collect())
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
