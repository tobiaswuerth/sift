use sift_core::text::Kind;

use crate::excel::at;
use crate::office::{Tested, convert};
use crate::open_kit::{body_of, boxed, grid, line, refusal_of, spreadsheet, words};

fn merged(attributes: &str, text: &str) -> String {
    format!("<table:table-cell {attributes}>{}</table:table-cell>", words(text))
}

fn refused(inner: &str) -> Tested<String> {
    refusal_of("ledger.ods", body_of("spreadsheet", "", &grid("Stock", inner))?)
}

#[test]
fn a_value_beside_a_wide_cell_in_a_place_the_cell_covers_is_left_out() -> Tested<()> {
    let row = line(&[merged("table:number-columns-spanned=\"2\"", "A"), boxed("B")].concat());
    let read = spreadsheet("", &grid("Stock", &row))?;
    assert_eq!(read, vec![at("Stock", 1..=1, Kind::Table, "| A |\n| --- |")]);
    Ok(())
}

#[test]
fn a_value_below_a_tall_cell_in_a_place_the_cell_covers_is_left_out() -> Tested<()> {
    let rows = [
        line(&[merged("table:number-rows-spanned=\"2\"", "A"), boxed("x")].concat()),
        line(&[boxed("B"), boxed("y")].concat()),
    ]
    .concat();
    let table = "<table>\n<tr><td rowspan=\"2\">A</td><td>x</td></tr>\n<tr><td>y</td></tr>\n</table>";
    assert_eq!(spreadsheet("", &grid("Stock", &rows))?, vec![at("Stock", 1..=2, Kind::Table, table)]);
    Ok(())
}

#[test]
fn a_covered_cell_with_text_under_a_merged_cell_stays_out_of_sight() -> Tested<()> {
    let covered = format!("<table:covered-table-cell>{}</table:covered-table-cell>", words("under"));
    let rows = [
        line(&[merged("table:number-columns-spanned=\"2\"", "A"), covered, boxed("C")].concat()),
        line(&[boxed("d"), boxed("e"), boxed("f")].concat()),
    ]
    .concat();
    let read = spreadsheet("", &grid("Stock", &rows))?;
    let expected = at(
        "Stock",
        1..=2,
        Kind::Table,
        "<table>\n<tr><td colspan=\"2\">A</td><td>C</td></tr>\n<tr><td>d</td><td>e</td><td>f</td></tr>\n</table>",
    );
    assert_eq!(read, vec![expected]);
    Ok(())
}

#[test]
fn a_sheet_whose_merged_cells_do_not_meet_is_read_as_before() -> Tested<()> {
    let rows = [
        line(&[merged("table:number-rows-spanned=\"2\"", "A"), boxed("b")].concat()),
        line(&["<table:covered-table-cell/>".to_owned(), boxed("c")].concat()),
        line(&[boxed("d"), boxed("e")].concat()),
    ]
    .concat();
    let read = convert("ledger.ods", body_of("spreadsheet", "", &grid("Stock", &rows))?)?;
    let texts: Vec<&str> = read.iter().map(|piece| piece.text.as_str()).collect();
    let table = "<table>\n<tr><td rowspan=\"2\">A</td><td>b</td></tr>\n<tr><td>c</td></tr>\n<tr><td>d</td><td>e</td></tr>\n</table>";
    assert_eq!(texts, [table]);
    Ok(())
}

#[test]
fn copies_of_a_merged_cell_that_cover_each_other_refuse_the_sheet() -> Tested<()> {
    let across = merged("table:number-columns-repeated=\"3\" table:number-columns-spanned=\"2\"", "A");
    let said = "the sheet `Stock` merges the overlapping ranges A1:B1 and B1:C1, which a spreadsheet does not write";
    assert_eq!(refused(&line(&across))?, said);
    let tall = merged("table:number-rows-spanned=\"2\"", "A");
    let down = format!("<table:table-row table:number-rows-repeated=\"2\">{tall}</table:table-row>");
    let below = "the sheet `Stock` merges the overlapping ranges A1:A2 and A2:A3, which a spreadsheet does not write";
    assert_eq!(refused(&down)?, below);
    Ok(())
}

#[test]
fn every_copy_of_a_row_keeps_its_merged_cells() -> Tested<()> {
    let wide = merged("table:number-columns-spanned=\"2\"", "A");
    let copies = format!("<table:table-row table:number-rows-repeated=\"2\">{wide}</table:table-row>");
    let rows = [line(&[boxed("a"), boxed("b")].concat()), copies].concat();
    let table = "<table>\n<tr><td>a</td><td>b</td></tr>\n<tr><td colspan=\"2\">A</td></tr>\n<tr><td colspan=\"2\">A</td></tr>\n</table>";
    assert_eq!(spreadsheet("", &grid("Stock", &rows))?, vec![at("Stock", 1..=3, Kind::Table, table)]);
    Ok(())
}

#[test]
fn a_row_whose_values_all_lie_under_a_merged_cell_is_no_row() -> Tested<()> {
    let tall = line(&[merged("table:number-rows-spanned=\"2\"", "A"), boxed("x")].concat());
    let rows = [tall, line(&boxed("B")), line(&[boxed("c"), boxed("d")].concat())].concat();
    let table = "| A | x |\n| --- | --- |\n| c | d |";
    assert_eq!(spreadsheet("", &grid("Stock", &rows))?, vec![at("Stock", 1..=3, Kind::Table, table)]);
    Ok(())
}

#[test]
fn values_in_a_hidden_column_repeated_past_the_last_row_are_left_out() -> Tested<()> {
    let hidden = "<table:table-column table:visibility=\"collapse\"/>";
    let endless = format!("<table:table-row table:number-rows-repeated=\"2000000\">{}</table:table-row>", boxed("u"));
    let rows = [hidden, &line(&[boxed("u"), boxed("Head")].concat()), &endless].concat();
    let read = spreadsheet("", &grid("Stock", &rows))?;
    assert_eq!(read, vec![at("Stock", 1..=1, Kind::Table, "| Head |\n| --- |")]);
    Ok(())
}
