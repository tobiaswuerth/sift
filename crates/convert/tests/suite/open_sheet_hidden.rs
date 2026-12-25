use sift_core::text::Kind;

use crate::excel::at;
use crate::office::{Tested, joined};
use crate::open_kit::{body_of, boxed, grid, line, refusal_of, spreadsheet, veil, words};

fn row_with(attributes: &str, cells: &str) -> String {
    format!("<table:table-row {attributes}>{cells}</table:table-row>")
}

fn column_with(attributes: &str) -> String {
    format!("<table:table-column {attributes}/>")
}

fn cell_with(attributes: &str, value: &str) -> String {
    format!("<table:table-cell {attributes}>{}</table:table-cell>", words(value))
}

fn refused(inner: &str) -> Tested<String> {
    refusal_of("ledger.ods", body_of("spreadsheet", "", &grid("S", inner))?)
}

#[test]
fn open_hidden_sheets_are_left_out() -> Tested<()> {
    let sheet = |style: &str, name: &str| {
        format!("<table:table table:name=\"{name}\" table:style-name=\"{style}\">{}</table:table>", line(&boxed(name)))
    };
    let styles = [
        veil("table", "Gone", "table-properties table:display=\"false\""),
        veil("table", "Seen", "table-properties table:display=\"true\""),
    ]
    .concat();
    let body = [sheet("Gone", "Secret"), sheet("Seen", "Open")].concat();
    assert_eq!(spreadsheet(&styles, &body)?, vec![at("Open", 1..=1, Kind::Table, "| Open |\n| --- |")]);
    Ok(())
}

#[test]
fn open_hidden_rows_are_left_out_and_keep_the_numbers() -> Tested<()> {
    let rows = [
        row_with("table:visibility=\"collapse\"", &boxed("collapsed")),
        line(&boxed("Head")),
        row_with("table:visibility=\"filter\" table:number-rows-repeated=\"3\"", &boxed("filtered")),
        row_with("table:visibility=\"visible\"", &boxed("shown")),
        row_with("table:visibility=\"collapse\" table:number-rows-repeated=\"2000000\"", &boxed("far")),
    ]
    .concat();
    let expected = vec![at("S", 2..=6, Kind::Table, "| Head |\n| --- |\n| shown |")];
    assert_eq!(spreadsheet("", &grid("S", &rows))?, expected);
    Ok(())
}

#[test]
fn open_hidden_columns_are_left_out() -> Tested<()> {
    let hidden = "table:visibility=\"collapse\"";
    let columns = [
        format!("<table:table-header-columns>{}</table:table-header-columns>", column_with("")),
        format!(
            "<table:table-column-group><table:table-columns>{}</table:table-columns></table:table-column-group>",
            column_with(&format!("{hidden} table:number-columns-repeated=\"2\""))
        ),
        column_with(""),
        column_with("table:visibility=\"filter\""),
        column_with("table:visibility=\"visible\""),
    ]
    .concat();
    let values = joined(["a", "b", "c", "d", "e", "f"], boxed);
    let expected = vec![at("S", 1..=1, Kind::Table, "| a | d | f |\n| --- | --- | --- |")];
    assert_eq!(spreadsheet("", &grid("S", &[columns, line(&values)].concat()))?, expected);
    Ok(())
}

#[test]
fn open_rows_whose_values_are_all_hidden_give_no_row() -> Tested<()> {
    let rows = [
        column_with("table:visibility=\"collapse\""),
        line(&boxed("unseen")),
        line(&[boxed("x"), boxed("Head")].concat()),
    ]
    .concat();
    let expected = vec![at("S", 2..=2, Kind::Table, "| Head |\n| --- |")];
    assert_eq!(spreadsheet("", &grid("S", &rows))?, expected);
    Ok(())
}

#[test]
fn open_merges_narrow_over_hidden_columns_and_go_with_a_hidden_anchor() -> Tested<()> {
    let columns = [column_with(""), column_with("table:visibility=\"collapse\""), column_with("")].concat();
    let wide = cell_with("table:number-columns-spanned=\"3\"", "Wide");
    let lost = cell_with("table:number-columns-spanned=\"2\"", "Lost");
    let rows = [
        columns,
        line(&format!("{wide}<table:covered-table-cell table:number-columns-repeated=\"2\"/>")),
        line(&format!("{}{lost}<table:covered-table-cell/>", boxed("a"))),
        line(&["<table:table-cell/>".repeat(2), boxed("c")].concat()),
    ]
    .concat();
    let html = concat!(
        "<table>\n<tr><td colspan=\"2\">Wide</td></tr>\n",
        "<tr><td>a</td><td></td></tr>\n<tr><td></td><td>c</td></tr>\n</table>",
    );
    assert_eq!(spreadsheet("", &grid("S", &rows))?, vec![at("S", 1..=3, Kind::Table, html)]);
    Ok(())
}

#[test]
fn open_rows_end_at_the_last_row_of_a_sheet() -> Tested<()> {
    let gap = |rows: u32| row_with(&format!("table:number-rows-repeated=\"{rows}\""), "<table:table-cell/>");
    let last = grid("S", &[gap(1_048_575), line(&boxed("last"))].concat());
    let expected = vec![at("S", 1_048_576..=1_048_576, Kind::Table, "| last |\n| --- |")];
    assert_eq!(spreadsheet("", &last)?, expected);
    let beyond = "the sheet `S` holds more than 1048576 rows";
    assert_eq!(refused(&[gap(1_048_576), line(&boxed("over"))].concat())?, beyond);
    assert_eq!(refused(&row_with("table:number-rows-repeated=\"4294967295\"", &boxed("x")))?, beyond);
    Ok(())
}

#[test]
fn open_values_end_at_the_last_column_of_a_sheet() -> Tested<()> {
    let gap = |columns: u32| format!("<table:table-cell table:number-columns-repeated=\"{columns}\"/>");
    let last = grid("S", &line(&[gap(16_383), boxed("last")].concat()));
    assert_eq!(spreadsheet("", &last)?, vec![at("S", 1..=1, Kind::Table, "| last |\n| --- |")]);
    let beyond = "the sheet `S` holds more in row 1 than one block of the converter carries";
    assert_eq!(refused(&line(&[gap(16_384), boxed("over")].concat()))?, beyond);
    assert_eq!(refused(&line(&cell_with("table:number-columns-repeated=\"4294967295\"", "x")))?, beyond);
    Ok(())
}

#[test]
fn open_rows_with_more_text_than_a_block_carries_are_refused() -> Tested<()> {
    let first = line(&boxed("Head"));
    let long = cell_with("table:number-columns-repeated=\"1025\"", &"x".repeat(1024));
    let expected = "the sheet `S` holds more in row 2 than one block of the converter carries";
    assert_eq!(refused(&[first, line(&long)].concat())?, expected);
    Ok(())
}

#[test]
fn open_sheets_merge_no_more_ranges_than_the_converter_reads() -> Tested<()> {
    let merged = cell_with("table:number-columns-spanned=\"2\"", "m");
    let expected = "the sheet `S` merges more than 262144 ranges, more than the converter reads";
    assert_eq!(refused(&row_with("table:number-rows-repeated=\"262145\"", &merged))?, expected);
    Ok(())
}

#[test]
fn open_sheets_hide_no_more_column_ranges_than_the_converter_reads() -> Tested<()> {
    let columns = column_with("table:visibility=\"collapse\"").repeat(16_385);
    assert_eq!(refused(&columns)?, "a sheet hides more than 16384 column ranges");
    Ok(())
}

#[test]
fn a_cell_repeated_over_a_hidden_column_shows_in_the_columns_beside_it_alone() -> Tested<()> {
    let columns = [column_with(""), column_with("table:visibility=\"collapse\""), column_with("")].concat();
    let head = line(&[boxed("North"), boxed("Secret"), boxed("South")].concat());
    let tides = line(&cell_with("table:number-columns-repeated=\"3\"", "low"));
    let read = spreadsheet("", &grid("S", &[columns, head, tides].concat()))?;
    assert_eq!(read, vec![at("S", 1..=2, Kind::Table, "| North | South |\n| --- | --- |\n| low | low |")]);
    Ok(())
}
