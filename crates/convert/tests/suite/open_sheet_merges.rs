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
fn a_value_beside_a_wide_cell_in_a_place_the_cell_covers_refuses_the_sheet() -> Tested<()> {
    let row = line(&[merged("table:number-columns-spanned=\"2\"", "A"), boxed("B")].concat());
    let said = "the sheet `Stock` holds a value in B1 under the merged range A1:B1, which a spreadsheet does not write";
    assert_eq!(refused(&row)?, said);
    Ok(())
}

#[test]
fn a_value_below_a_tall_cell_in_a_place_the_cell_covers_refuses_the_sheet() -> Tested<()> {
    let rows =
        [line(&[merged("table:number-rows-spanned=\"2\"", "A"), boxed("x")].concat()), line(&boxed("B"))].concat();
    let said = "the sheet `Stock` holds a value in A2 under the merged range A1:A2, which a spreadsheet does not write";
    assert_eq!(refused(&rows)?, said);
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
