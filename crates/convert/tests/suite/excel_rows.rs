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
