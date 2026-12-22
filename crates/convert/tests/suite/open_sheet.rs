use sift_core::text::Kind;

use crate::excel::at;
use crate::office::Tested;
use crate::open_kit::{boxed, grid, line, spreadsheet, words};

#[test]
fn open_sheets_become_placed_tables() -> Tested<()> {
    let header = line(&[boxed("Item"), boxed("Count")].concat());
    let noted = line(&format!(
        "<table:table-cell office:value=\"99\">{}{}</table:table-cell>\
         <table:table-cell><office:annotation>{}</office:annotation>{}</table:table-cell>",
        words("cedar"),
        words("oak"),
        words("remark"),
        words("4")
    ));
    let first = [
        "<table:table-columns><table:table-column table:number-columns-repeated=\"2\"/></table:table-columns>"
            .to_owned(),
        format!("<table:table-header-rows>{header}</table:table-header-rows>"),
        format!("<table:table-row-group><table:table-rows>{noted}</table:table-rows></table:table-row-group>"),
        "<table:shapes><draw:frame><draw:text-box><text:p>shape</text:p></draw:text-box></draw:frame></table:shapes>"
            .to_owned(),
    ]
    .concat();
    let unnamed = format!("<table:table>{}</table:table>", line(&boxed("only")));
    let body = [grid("Stock", &first), "<table:named-expressions/>".to_owned(), grid("Void", ""), unnamed].concat();
    let expected = vec![
        at("Stock", 1..=2, Kind::Table, "| Item | Count |\n| --- | --- |\n| cedar oak | 4 |"),
        at("", 1..=1, Kind::Table, "| only |\n| --- |"),
    ];
    assert_eq!(spreadsheet("", &body)?, expected);
    Ok(())
}

#[test]
fn open_repeated_cells_and_rows_keep_their_numbers() -> Tested<()> {
    let twice = "<table:table-cell table:number-columns-repeated=\"2\"><text:p>x</text:p></table:table-cell>";
    let gap = "<table:table-cell table:number-columns-repeated=\"3\"/>";
    let rows = [
        "<table:table-row table:number-rows-repeated=\"4\"><table:table-cell/></table:table-row>".to_owned(),
        line(&[twice.to_owned(), gap.to_owned(), boxed("end")].concat()),
        format!(
            "<table:table-row table:number-rows-repeated=\"2\">{}{gap}{}</table:table-row>",
            boxed("y"),
            boxed("z")
        ),
    ]
    .concat();
    let markdown = concat!("| x | x |  | end |\n| --- | --- | --- | --- |\n", "| y |  | z |  |\n| y |  | z |  |",);
    assert_eq!(spreadsheet("", &grid("S", &rows))?, vec![at("S", 5..=7, Kind::Table, markdown)]);
    Ok(())
}

#[test]
fn open_repeat_counts_that_are_no_count_count_once() -> Tested<()> {
    let cell = |times: &str, text: &str| {
        format!("<table:table-cell table:number-columns-repeated=\"{times}\">{}</table:table-cell>", words(text))
    };
    let row = |times: &str, cells: &str| {
        format!("<table:table-row table:number-rows-repeated=\"{times}\">{cells}</table:table-row>")
    };
    let rows = [row("0", &[cell("0", "a"), cell("many", "b")].concat()), row("-3", &boxed("c"))].concat();
    let markdown = "| a | b |\n| --- | --- |\n| c |  |";
    assert_eq!(spreadsheet("", &grid("S", &rows))?, vec![at("S", 1..=2, Kind::Table, markdown)]);
    Ok(())
}

#[test]
fn open_long_sheets_are_cut_and_repeat_their_header() -> Tested<()> {
    let body = format!(
        "{}<table:table-row table:number-rows-repeated=\"70\">{}</table:table-row>",
        line(&boxed("Head")),
        boxed("v")
    );
    let cut = |count: usize| format!("| Head |\n| --- |{}", "\n| v |".repeat(count));
    let expected = vec![at("S", 1..=65, Kind::Table, &cut(64)), at("S", 66..=71, Kind::Table, &cut(6))];
    assert_eq!(spreadsheet("", &grid("S", &body))?, expected);
    Ok(())
}

#[test]
fn open_merged_cells_make_an_html_table() -> Tested<()> {
    let wide = concat!(
        "<table:table-cell table:number-columns-spanned=\"2\"><text:p>Region</text:p></table:table-cell>",
        "<table:covered-table-cell><text:p>unseen</text:p></table:covered-table-cell>",
    );
    let tall = "<table:table-cell table:number-rows-spanned=\"2\"><text:p>North</text:p></table:table-cell>";
    let rows = [
        line(&format!("{wide}{}", boxed("Total"))),
        line(&format!("{tall}{}{}", boxed("1"), boxed("2"))),
        line(&format!("<table:covered-table-cell/>{}{}", boxed("3"), boxed("4"))),
    ]
    .concat();
    let html = concat!(
        "<table>\n<tr><td colspan=\"2\">Region</td><td>Total</td></tr>\n",
        "<tr><td rowspan=\"2\">North</td><td>1</td><td>2</td></tr>\n<tr><td>3</td><td>4</td></tr>\n</table>",
    );
    assert_eq!(spreadsheet("", &grid("S", &rows))?, vec![at("S", 1..=3, Kind::Table, html)]);
    Ok(())
}

#[test]
fn open_merged_cells_without_text_merge_nothing() -> Tested<()> {
    let empty = "<table:table-cell table:number-columns-spanned=\"2\"/><table:covered-table-cell/>";
    let rows = [line(&format!("{empty}{}", boxed("c"))), line(&[boxed("a"), boxed("b")].concat())].concat();
    let markdown = "|  |  | c |\n| --- | --- | --- |\n| a | b |  |";
    assert_eq!(spreadsheet("", &grid("S", &rows))?, vec![at("S", 1..=2, Kind::Table, markdown)]);
    Ok(())
}
