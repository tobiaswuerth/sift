use std::fmt::Write as _;

use crate::excel::{book, column, shown};
use crate::excel_workbook::assert_body_refusal;
use crate::office::{Tested, convert};

#[test]
fn excel_hidden_column_ranges_are_checked() -> Tested<()> {
    let cases = [
        "<cols><col hidden=\"1\" min=\"1\"/></cols>",
        "<cols><col hidden=\"1\" max=\"2\"/></cols>",
        "<cols><col hidden=\"1\" min=\"x\" max=\"2\"/></cols>",
        "<cols><col hidden=\"1\" min=\"0\" max=\"2\"/></cols>",
        "<cols><col hidden=\"1\" min=\"3\" max=\"2\"/></cols>",
    ];
    for cols in cases {
        assert_body_refusal(&format!("{cols}<sheetData/>"), "hidden column range")?;
    }
    let many = "<col hidden=\"1\" min=\"1\" max=\"1\"/>".repeat(16_385);
    assert_body_refusal(&format!("<cols>{many}</cols><sheetData/>"), "hides more than 16384 column ranges")?;
    Ok(())
}

#[test]
fn excel_hidden_column_ranges_that_touch_are_joined() -> Tested<()> {
    let mut row = String::from("<sheetData><row r=\"1\">");
    for index in 0..6 {
        write!(&mut row, "<c r=\"{}1\"><v>{index}</v></c>", column(index))?;
    }
    row.push_str("</row></sheetData>");
    let cols = concat!(
        "<cols><col hidden=\"1\" min=\"4\" max=\"5\"/><col hidden=\"1\" min=\"1\" max=\"2\"/>",
        "<col hidden=\"1\" min=\"3\" max=\"3\"/><col hidden=\"1\" min=\"2\" max=\"2\"/></cols>",
    );
    let blocks = convert("hidden.xlsx", book(&[shown("Hidden", &format!("{cols}{row}"))])?)?;
    let Some(block) = blocks.first() else { return Err("a table".into()) };
    assert_eq!(block.text, "| 5 |\n| --- |");
    Ok(())
}
