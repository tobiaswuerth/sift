use std::path::Path;

use sift_convert::{ConvertFault, Converter, MEMORY_CAP, Process};

use crate::PATIENCE;
use crate::office::{Files, Tested};
use crate::open_kit::{body_of, content, grid, line, refusal_of, text_document, words};

const ANSWERED: &str = "answered";
const LONG_CELL: usize = 64 << 10;
const CELLS_BELOW_THE_LIMIT: usize = 1_000;
const TABLES_INSIDE_TABLES: usize = 12;
const MOST_REPEATS: usize = 16_384;
const BLANKS: usize = 1 << 20;
const SPACE_SIGNS: usize = 300_000;
const NOTES: usize = 8_000_000;
const BLANK_NOTES: usize = 3;
const SIGNS_IN_A_NOTE: usize = 24 << 10;
const EMPTY_NOTES: usize = 500_000;
const EMPTY_TABLES: usize = 60;
const TABLES_AROUND: usize = 12;
const TABLES_BESIDE: usize = 8;
const SHARED_TEXT: usize = 900 << 10;
const TOO_MUCH: &str = "the file holds more text than the converter returns";

fn settled(bytes: Vec<u8>) -> Tested<String> {
    let program = Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let worker = Process::start(program, PATIENCE, Some(MEMORY_CAP)).map_err(|fault| fault.to_string())?;
    let answer = worker.convert("held.odt", bytes);
    drop(worker);
    Ok(match answer {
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

#[test]
fn a_text_inside_tables_inside_tables_counts_once() -> Tested<()> {
    let text = words(&"w".repeat(SHARED_TEXT));
    let tables = (0..TABLES_AROUND)
        .fold(text, |inner, _| grid("T", &line(&format!("<table:table-cell>{inner}</table:table-cell>"))));
    let read = text_document("", &tables.repeat(TABLES_BESIDE))?;
    assert_eq!(
        read.iter().map(|piece| piece.text.matches('w').count()).sum::<usize>(),
        SHARED_TEXT.saturating_mul(TABLES_BESIDE)
    );
    Ok(())
}

#[test]
fn paragraphs_and_their_notes_count_only_while_they_are_read() -> Tested<()> {
    let blanks = words(&words(&"<text:s text:c=\"1024\"/>".repeat(SIGNS_IN_A_NOTE))).repeat(BLANK_NOTES);
    let empty = words(&"<text:p/>".repeat(EMPTY_NOTES)).repeat(BLANK_NOTES);
    let read = text_document("", &[blanks, empty, words("end")].concat())?;
    assert_eq!(read.iter().map(|piece| piece.text.as_str()).collect::<Vec<_>>(), ["end"]);
    Ok(())
}
