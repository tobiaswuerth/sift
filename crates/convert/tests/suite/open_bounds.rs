use sift_convert::ConvertFault;

use crate::office::Files;
use crate::office::Tested;
use crate::open_kit::answered_by_the_worker;
use crate::open_kit::body_of;
use crate::open_kit::content;
use crate::open_kit::grid;
use crate::open_kit::line;

const ANSWERED: &str = "answered";
const LONG_CELL: usize = 64 << 10;
const CELLS_BELOW_THE_LIMIT: usize = 1_000;
const TABLES_INSIDE_TABLES: usize = 12;
const MOST_REPEATS: usize = 16_384;
const BLANKS: usize = 1 << 20;
const SPACE_SIGNS: usize = 300_000;
const EMPTY_TABLES: usize = 60;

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
