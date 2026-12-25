use sift_core::text::Kind;

use crate::excel::{at, book, shown};
use crate::office::{Tested, convert, joined};

#[test]
fn excel_vertical_merge_becomes_html_with_rowspan() -> Tested<()> {
    let body = concat!(
        "<sheetData>",
        "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Harbor</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>North</t></is></c></row>",
        "<row r=\"2\"><c r=\"B2\" t=\"inlineStr\"><is><t>South</t></is></c></row>",
        "</sheetData>",
        "<mergeCells count=\"1\"><mergeCell ref=\"A1:A2\"/></mergeCells>",
    );
    let bytes = book(&[shown("Harbor", body)])?;
    let blocks = convert("merge.xlsx", bytes)?;
    let html = "<table>\n<tr><td rowspan=\"2\">Harbor</td><td>North</td></tr>\n<tr><td>South</td></tr>\n</table>";
    assert_eq!(blocks, vec![at("Harbor", 1..=2, Kind::Table, html)]);
    Ok(())
}

#[test]
fn excel_merge_with_a_hidden_anchor_is_ignored() -> Tested<()> {
    let body = concat!(
        "<sheetData>",
        "<row r=\"1\" hidden=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Gone</t></is></c></row>",
        "<row r=\"2\"><c r=\"C2\" t=\"inlineStr\"><is><t>Kept</t></is></c></row>",
        "</sheetData>",
        "<mergeCells count=\"1\"><mergeCell ref=\"A1:B1\"/></mergeCells>",
    );
    let bytes = book(&[shown("Merge", body)])?;
    let blocks = convert("merge.xlsx", bytes)?;
    assert_eq!(blocks, vec![at("Merge", 2..=2, Kind::Table, "| Kept |\n| --- |")]);
    Ok(())
}

#[test]
fn excel_merges_skip_hidden_columns_and_rows_with_no_visible_cells() -> Tested<()> {
    let hidden_column = concat!(
        "<cols><col min=\"2\" max=\"2\" hidden=\"1\"/></cols>",
        "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Merged</t></is></c></row></sheetData>",
        "<mergeCells count=\"1\"><mergeCell ref=\"A1:B1\"/></mergeCells>",
    );
    let shrunk_bytes = book(&[shown("Shrunk", hidden_column)])?;
    let shrunk_blocks = convert("shrunk.xlsx", shrunk_bytes)?;
    assert_eq!(shrunk_blocks, vec![at("Shrunk", 1..=1, Kind::Table, "| Merged |\n| --- |")]);
    let covered_row = concat!(
        "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Tall</t></is></c></row></sheetData>",
        "<mergeCells count=\"1\"><mergeCell ref=\"A1:A2\"/></mergeCells>",
    );
    let covered_bytes = book(&[shown("Covered", covered_row)])?;
    let covered_blocks = convert("covered.xlsx", covered_bytes)?;
    assert_eq!(covered_blocks, vec![at("Covered", 1..=1, Kind::Table, "| Tall |\n| --- |")]);
    Ok(())
}

#[test]
fn excel_rows_with_several_merges_keep_each_at_its_columns() -> Tested<()> {
    let body = concat!(
        "<sheetData>",
        "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Left</t></is></c>",
        "<c r=\"C1\" t=\"inlineStr\"><is><t>Right</t></is></c></row>",
        "<row r=\"2\"><c r=\"A2\"><v>1</v></c><c r=\"B2\"><v>2</v></c><c r=\"C2\"><v>3</v></c><c r=\"D2\"><v>4</v></c></row>",
        "</sheetData>",
        "<mergeCells count=\"2\"><mergeCell ref=\"C1:D1\"/><mergeCell ref=\"A1:B1\"/></mergeCells>",
    );
    let blocks = convert("merges.xlsx", book(&[shown("Merges", body)])?)?;
    let html = concat!(
        "<table>\n<tr><td colspan=\"2\">Left</td><td colspan=\"2\">Right</td></tr>\n",
        "<tr><td>1</td><td>2</td><td>3</td><td>4</td></tr>\n</table>",
    );
    assert_eq!(blocks, vec![at("Merges", 1..=2, Kind::Table, html)]);
    Ok(())
}

#[test]
fn excel_merges_that_reach_into_a_later_one_are_refused() -> Tested<()> {
    let merges = "<sheetData/><mergeCells><mergeCell ref=\"C1:D3\"/><mergeCell ref=\"A2:C2\"/></mergeCells>";
    let refusal = convert("merges.xlsx", book(&[shown("Merges", merges)])?).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("merges the overlapping ranges C1:D3 and A2:C2"), "{refusal}");
    let beside = "<sheetData/><mergeCells><mergeCell ref=\"B1:C2\"/><mergeCell ref=\"A2:B3\"/></mergeCells>";
    let touching = convert("merges.xlsx", book(&[shown("Merges", beside)])?).err().ok_or("a refusal")?;
    assert!(touching.to_string().contains("merges the overlapping ranges B1:C2 and A2:B3"), "{touching}");
    let apart = concat!(
        "<sheetData><row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>Kept</t></is></c></row></sheetData>",
        "<mergeCells><mergeCell ref=\"C1:D3\"/><mergeCell ref=\"A2:B2\"/></mergeCells>",
    );
    let blocks = convert("merges.xlsx", book(&[shown("Merges", apart)])?)?;
    assert_eq!(blocks, vec![at("Merges", 2..=2, Kind::Table, "| Kept |\n| --- |")]);
    Ok(())
}

#[test]
fn excel_merge_of_an_absent_row_still_covers_after_a_hidden_row() -> Tested<()> {
    let body = concat!(
        "<sheetData><row r=\"2\" hidden=\"1\"/>",
        "<row r=\"3\"><c r=\"A3\" t=\"inlineStr\"><is><t>Under</t></is></c>",
        "<c r=\"B3\" t=\"inlineStr\"><is><t>Beside</t></is></c></row></sheetData>",
        "<mergeCells count=\"1\"><mergeCell ref=\"A1:A3\"/></mergeCells>",
    );
    let blocks = convert("merge.xlsx", book(&[shown("Under", body)])?)?;
    assert_eq!(blocks, vec![at("Under", 3..=3, Kind::Table, "| Beside |\n| --- |")]);
    Ok(())
}

#[test]
fn excel_merge_anchored_in_a_hidden_column_covers_nothing() -> Tested<()> {
    let body = concat!(
        "<cols><col min=\"1\" max=\"1\" hidden=\"1\"/></cols>",
        "<sheetData><row r=\"1\"><c r=\"B1\" t=\"inlineStr\"><is><t>Head</t></is></c></row>",
        "<row r=\"2\"><c r=\"B2\" t=\"inlineStr\"><is><t>Kept</t></is></c></row></sheetData>",
        "<mergeCells count=\"1\"><mergeCell ref=\"A1:B2\"/></mergeCells>",
    );
    let blocks = convert("merge.xlsx", book(&[shown("Kept", body)])?)?;
    assert_eq!(blocks, vec![at("Kept", 1..=2, Kind::Table, "| Head |\n| --- |\n| Kept |")]);
    Ok(())
}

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
