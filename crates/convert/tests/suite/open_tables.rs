use sift_core::text::Kind;

use crate::html_text::block;
use crate::office::{Tested, joined};
use crate::open_kit::{body_of, boxed, grid, line, refusal_of, text_document, words};

fn spanning(attributes: &str) -> String {
    let cell = format!("<table:table-cell {attributes}>{}</table:table-cell>", words("wide"));
    grid("T", &line(&cell))
}

#[test]
fn open_text_tables_become_markdown() -> Tested<()> {
    let pair = |left: &str, right: &str| line(&[boxed(left), boxed(right)].concat());
    let spread = format!("<table:table-cell>{}{}{}</table:table-cell>", words("one"), words(" "), words("two"));
    let rows = [
        "<table:table-column table:number-columns-repeated=\"2\"/>".to_owned(),
        format!("<table:table-header-rows>{}</table:table-header-rows>", pair("Name", "Mark")),
        format!("<table:table-rows>{}</table:table-rows>", pair("a|b", "")),
        line(""),
        format!("<table:table-row-group>{}</table:table-row-group>", line(&format!("{spread}{}", boxed("x")))),
    ]
    .concat();
    let around = format!("{}{}{}", words("before"), grid("T", &rows), words("after"));
    let expected = vec![
        block(Kind::Paragraph, "before"),
        block(Kind::Table, "| Name | Mark |\n| --- | --- |\n| a\\|b |  |\n| one two | x |"),
        block(Kind::Paragraph, "after"),
    ];
    assert_eq!(text_document("", &around)?, expected);
    Ok(())
}

#[test]
fn open_tables_without_cells_give_no_block() -> Tested<()> {
    let body = [grid("Empty", ""), grid("Bare", &line("<table:covered-table-cell/>"))].concat();
    assert_eq!(text_document("", &body)?, Vec::new());
    Ok(())
}

#[test]
fn open_spanning_cells_make_an_html_table() -> Tested<()> {
    let top = concat!(
        "<table:table-cell table:number-columns-spanned=\"2\"><text:p>Region &amp; &lt;all&gt;</text:p>",
        "</table:table-cell><table:covered-table-cell><text:p>unseen</text:p></table:covered-table-cell>",
    );
    let left = "<table:table-cell table:number-rows-spanned=\"2\"><text:p>North</text:p></table:table-cell>";
    let rows = [
        line(top),
        line(&format!("{left}{}", boxed("1"))),
        line(&format!("<table:covered-table-cell/>{}", boxed("2"))),
    ]
    .concat();
    let html = concat!(
        "<table>\n<tr><td colspan=\"2\">Region &amp; &lt;all&gt;</td></tr>\n",
        "<tr><td rowspan=\"2\">North</td><td>1</td></tr>\n<tr><td>2</td></tr>\n</table>",
    );
    assert_eq!(text_document("", &grid("T", &rows))?, vec![block(Kind::Table, html)]);
    Ok(())
}

#[test]
fn open_long_tables_are_cut_and_repeat_their_header() -> Tested<()> {
    let rows = joined(1..=70_u32, |number| line(&boxed(&format!("r{number}"))));
    let body = grid("T", &[line(&boxed("Head")), rows].concat());
    let part = |from: u32, to: u32| {
        let lines = joined(from..=to, |number| format!("\n| r{number} |"));
        block(Kind::Table, &format!("| Head |\n| --- |{lines}"))
    };
    assert_eq!(text_document("", &body)?, vec![part(1, 64), part(65, 70)]);
    Ok(())
}

#[test]
fn open_tables_inside_cells_are_read_into_the_cell() -> Tested<()> {
    let inner = grid("Inner", &[line(&boxed("k")), line(&boxed("v"))].concat());
    let outer = format!("<table:table-cell>{}{inner}</table:table-cell>", words("see"));
    let body = grid("Outer", &line(&outer));
    let markdown = "| see \\| k \\| \\| --- \\| \\| v \\| |\n| --- |";
    assert_eq!(text_document("", &body)?, vec![block(Kind::Table, markdown)]);
    Ok(())
}

#[test]
fn open_tables_inside_a_list_leave_the_list_as_it_was() -> Tested<()> {
    let table = grid("T", &line(&boxed("cell")));
    let body =
        format!("<text:list><text:list-item>{table}{}</text:list-item></text:list>{}", words("listed"), words("plain"));
    let expected =
        vec![block(Kind::Table, "| cell |\n| --- |"), block(Kind::Item, "listed"), block(Kind::Paragraph, "plain")];
    assert_eq!(text_document("", &body)?, expected);
    Ok(())
}

#[test]
fn open_widest_span_is_kept() -> Tested<()> {
    let body = spanning("table:number-columns-spanned=\"16384\"");
    let html = "<table>\n<tr><td colspan=\"16384\">wide</td></tr>\n</table>";
    assert_eq!(text_document("", &body)?, vec![block(Kind::Table, html)]);
    Ok(())
}

#[test]
fn open_spans_that_are_no_span_refuse_the_file() -> Tested<()> {
    let refused = |attributes: &str| refusal_of("span.odt", body_of("text", "", &spanning(attributes))?);
    let unread = |span: &str, reason: &str| {
        format!("a table names the span `{span}`, which the converter cannot read: {reason}")
    };
    let range = "a span runs from 1 to 16384";
    assert_eq!(refused("table:number-columns-spanned=\"0\"")?, unread("0", range));
    assert_eq!(refused("table:number-rows-spanned=\"16385\"")?, unread("16385", range));
    assert_eq!(refused("table:number-rows-spanned=\"many\"")?, unread("many", "invalid digit found in string"));
    Ok(())
}

#[test]
fn open_rows_wider_than_a_table_holds_refuse_the_file() -> Tested<()> {
    let body = grid("T", &line(&"<table:table-cell/>".repeat(16_385)));
    let refusal = refusal_of("wide.odt", body_of("text", "", &body)?)?;
    assert_eq!(refusal, "a table holds more columns than the converter reads");
    Ok(())
}
