use std::fmt::Write as _;
use std::ops::RangeInclusive;

use sift_core::place::Place;
use sift_core::text::Kind;

use crate::excel::{book, rows_of, shown};
use crate::office::{Tested, convert};

fn numbered(rows: RangeInclusive<u32>) -> Tested<String> {
    let mut body = String::from("<sheetData>");
    for number in rows {
        write!(&mut body, "<row r=\"{number}\"><c r=\"A{number}\"><v>{number}</v></c></row>")?;
    }
    body.push_str("</sheetData>");
    Ok(body)
}

fn places_of(name: &str, body: &str) -> Tested<Vec<Option<Place>>> {
    let blocks = convert("rows.xlsx", book(&[shown(name, body)])?)?;
    assert!(blocks.iter().all(|block| block.kind == Kind::Table));
    Ok(blocks.into_iter().map(|block| block.place).collect())
}

#[test]
fn excel_tables_of_a_long_sheet_name_their_own_rows() -> Tested<()> {
    let places = places_of("Long", &numbered(1..=200)?)?;
    let expected = [1..=65, 66..=129, 130..=193, 194..=200].map(|rows| Some(rows_of("Long", rows)));
    assert_eq!(places, expected);
    Ok(())
}

#[test]
fn excel_a_sheet_of_only_its_header_cites_that_row() -> Tested<()> {
    let places = places_of("Single", &numbered(1..=1)?)?;
    assert_eq!(places, [Some(rows_of("Single", 1..=1))]);
    Ok(())
}

#[test]
fn excel_a_sheet_with_gaps_in_its_row_numbers_cites_its_first_and_last_row() -> Tested<()> {
    let body = concat!(
        "<sheetData>",
        "<row r=\"3\"><c r=\"A3\"><v>3</v></c></row>",
        "<row r=\"5\"><c r=\"A5\"><v>5</v></c></row>",
        "<row r=\"9\"><c r=\"A9\"><v>9</v></c></row>",
        "</sheetData>",
    );
    assert_eq!(places_of("Gaps", body)?, [Some(rows_of("Gaps", 3..=9))]);
    Ok(())
}

fn refusal(body: &str) -> Tested<String> {
    let bytes = book(&[shown("Rows", body)])?;
    Ok(convert("rows.xlsx", bytes).err().ok_or("a refusal")?.to_string())
}

#[test]
fn excel_a_row_or_a_cell_that_is_listed_twice_is_refused() -> Tested<()> {
    let rows = refusal("<sheetData><row r=\"2\"/><row r=\"2\"/></sheetData>")?;
    assert!(rows.contains("lists row 2 after row 2"), "{rows}");
    let cells = "<c r=\"B1\"><v>1</v></c><c r=\"B1\"><v>2</v></c>";
    let cells = refusal(&format!("<sheetData><row r=\"1\">{cells}</row></sheetData>"))?;
    assert!(cells.contains("lists the cell B1 after another cell of its row"), "{cells}");
    Ok(())
}

#[test]
fn excel_rows_and_cells_without_a_number_are_read_up_to_the_last_of_a_sheet() -> Tested<()> {
    let last = "<sheetData><row r=\"1048575\"/><row><c><v>7</v></c></row></sheetData>";
    assert_eq!(places_of("Low", last)?, [Some(rows_of("Low", 1_048_576..=1_048_576))]);
    let wide = format!("<sheetData><row>{}<c><v>7</v></c></row></sheetData>", "<c/>".repeat(16_383));
    let read = convert("rows.xlsx", book(&[shown("Wide", &wide)])?)?;
    assert_eq!(read.first().map(|table| table.text.as_str()), Some("| 7 |\n| --- |"));
    Ok(())
}
