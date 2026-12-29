use sift_core::text::Kind;

use crate::excel::at;
use crate::excel::book;
use crate::excel::shown;
use crate::office::Tested;
use crate::office::convert;
use crate::office::joined;

#[test]
fn excel_a_sheet_of_262144_merged_ranges_is_read() -> Tested<()> {
    let ranges = joined(1..=262_144_u32, |row| format!("<mergeCell ref=\"A{row}:B{row}\"/>"));
    let cell = |spot: &str, text: &str| format!("<c r=\"{spot}\" t=\"inlineStr\"><is><t>{text}</t></is></c>");
    let rows = [
        format!("<row r=\"1\">{}</row>", cell("A1", "Tides")),
        format!("<row r=\"2\">{}{}</row>", cell("A2", "High"), cell("C2", "7")),
    ];
    let body = format!("<sheetData>{}</sheetData><mergeCells>{ranges}</mergeCells>", rows.concat());
    let table = "| Tides |  |\n| --- | --- |\n| High | 7 |";
    assert_eq!(convert("tides.xlsx", book(&[shown("Tides", &body)])?)?, [at("Tides", 1..=2, Kind::Table, table)]);
    Ok(())
}
