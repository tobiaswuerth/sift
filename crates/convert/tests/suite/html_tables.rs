use std::fmt::Write as _;

use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::{block, page, prose};
use crate::office::Tested;

fn table(text: &str) -> Piece {
    block(Kind::Table, text)
}

fn rows(count: usize) -> Tested<String> {
    let mut html = String::new();
    for number in 1..=count {
        write!(&mut html, "<tr><td>Row {number}</td><td>Dock {number}</td></tr>")?;
    }
    Ok(html)
}

fn lines(first: usize, last: usize) -> Tested<String> {
    let mut text = String::new();
    for number in first..=last {
        write!(&mut text, "\n| Row {number} | Dock {number} |")?;
    }
    Ok(text)
}

const HEADER: &str = "<tr><th>Name</th><th>Dock</th></tr>";
const RULED: &str = "| Name | Dock |\n| --- | --- |";

#[test]
fn a_table_becomes_one_markdown_table_with_its_header_row_first() -> Tested<()> {
    let html = "<table><tr><th>Ferry</th><th>Dock</th></tr><tr><td>Mira</td><td>North</td></tr></table>";
    assert_eq!(page(html)?, [table("| Ferry | Dock |\n| --- | --- |\n| Mira | North |")]);
    Ok(())
}

#[test]
fn text_before_and_after_a_table_stays_around_it() -> Tested<()> {
    let inner = "<table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>";
    let expected = [prose("Before"), table("| a | b |\n| --- | --- |\n| c | d |"), prose("After")];
    assert_eq!(page(&format!("<p>Before</p>{inner}<p>After</p>"))?, expected);
    assert_eq!(page(&format!("Before{inner}After"))?, expected);
    Ok(())
}

#[test]
fn a_pipe_in_a_cell_is_escaped_in_markdown_and_whitespace_collapses() -> Tested<()> {
    let html = "<table><tr><td>a|b</td><td> two \n words </td></tr><tr><td>c</td><td>d</td></tr></table>";
    assert_eq!(page(html)?, [table("| a\\|b | two words |\n| --- | --- |\n| c | d |")]);
    Ok(())
}

#[test]
fn a_cell_that_spans_columns_makes_the_table_html() -> Tested<()> {
    let html = "<table><tr><th colspan=\"2\">Schedule &amp; more</th></tr><tr><td>Mira</td><td>North</td></tr></table>";
    let expected =
        "<table>\n<tr><td colspan=\"2\">Schedule &amp; more</td></tr>\n<tr><td>Mira</td><td>North</td></tr>\n</table>";
    assert_eq!(page(html)?, [table(expected)]);
    Ok(())
}

#[test]
fn the_signs_of_markup_in_a_table_with_a_span_are_escaped() -> Tested<()> {
    let html = "<table><tr><td colspan=2>&amp; &lt; &gt; \" '</td></tr><tr><td>a|b</td><td>c</td></tr></table>";
    let expected = "<table>\n<tr><td colspan=\"2\">&amp; &lt; &gt; &quot; &#39;</td></tr>\n<tr><td>a|b</td><td>c</td></tr>\n</table>";
    assert_eq!(page(html)?, [table(expected)]);
    Ok(())
}

#[test]
fn a_cell_that_spans_rows_makes_the_table_html() -> Tested<()> {
    let html = "<table><tr><td rowspan=2>Mira</td><td>North</td></tr><tr><td>South</td></tr></table>";
    let expected = "<table>\n<tr><td rowspan=\"2\">Mira</td><td>North</td></tr>\n<tr><td>South</td></tr>\n</table>";
    assert_eq!(page(html)?, [table(expected)]);
    Ok(())
}

#[test]
fn cells_without_a_row_tag_form_one_row_and_a_later_row_follows_it() -> Tested<()> {
    let html = "<table><td>a</td><td>b</td><tr><td>c</td><td>d</td></tr></table>";
    assert_eq!(page(html)?, [table("| a | b |\n| --- | --- |\n| c | d |")]);
    assert_eq!(page("<table><td>a</td><td>b</td><td>c</td></table>")?, [prose("a"), prose("b"), prose("c")]);
    Ok(())
}

#[test]
fn a_row_without_cells_is_dropped() -> Tested<()> {
    let html = "<table><tr></tr><tr><td>a</td><td>b</td></tr><tr></tr><tr><td>c</td><td>d</td></tr><tr></tr></table>";
    assert_eq!(page(html)?, [table("| a | b |\n| --- | --- |\n| c | d |")]);
    Ok(())
}

#[test]
fn a_table_and_a_cell_that_are_never_closed_are_closed_at_the_end() -> Tested<()> {
    let html = "<table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d";
    assert_eq!(page(html)?, [table("| a | b |\n| --- | --- |\n| c | d |")]);
    Ok(())
}

#[test]
fn a_table_of_one_row_or_of_one_column_becomes_a_paragraph_for_each_cell() -> Tested<()> {
    let row = "<table><tr><td>Mira</td><td>North</td></tr></table>";
    assert_eq!(page(row)?, [prose("Mira"), prose("North")]);
    let column = "<table><tr><td>Mira</td></tr><tr><td>North</td></tr></table>";
    assert_eq!(page(column)?, [prose("Mira"), prose("North")]);
    Ok(())
}

#[test]
fn an_empty_table_and_a_stray_closing_table_tag_hold_no_blocks() -> Tested<()> {
    assert_eq!(page("<table></table><table><tr><td> </td></tr></table>")?, []);
    assert_eq!(page("<p>a</p></table><p>b</p>")?, [prose("a"), prose("b")]);
    Ok(())
}

#[test]
fn cells_outside_any_table_are_text_blocks() -> Tested<()> {
    assert_eq!(page("<td>solo</td><td>duo</td><tr>trio</tr>")?, [prose("solo"), prose("duo"), prose("trio")]);
    Ok(())
}

#[test]
fn a_paragraph_inside_a_cell_stays_in_the_cell() -> Tested<()> {
    let html = "<table><tr><td><p>Mira</p>tail</td><td>x</td></tr><tr><td>c</td><td>d</td></tr></table>";
    assert_eq!(page(html)?, [table("| Mira tail | x |\n| --- | --- |\n| c | d |")]);
    Ok(())
}

#[test]
fn a_table_inside_a_cell_is_flattened_into_the_text_of_that_cell() -> Tested<()> {
    let html = concat!(
        "<table><tr><td>Outer <table><tr><td>in1</td><td>in2</td></tr></table> tail</td><td>Side</td></tr>",
        "<tr><td>c</td><td>d</td></tr></table>",
    );
    assert_eq!(page(html)?, [table("| Outer in1 in2 tail | Side |\n| --- | --- |\n| c | d |")]);
    Ok(())
}

#[test]
fn a_long_table_is_cut_after_sixty_four_rows_with_its_header_repeated() -> Tested<()> {
    let html = format!("<table>{HEADER}{}</table>", rows(66)?);
    let first = format!("{RULED}{}", lines(1, 64)?);
    let second = format!("{RULED}{}", lines(65, 66)?);
    assert_eq!(page(&html)?, [table(&first), table(&second)]);
    Ok(())
}

#[test]
fn a_table_of_exactly_sixty_four_rows_stays_whole() -> Tested<()> {
    let html = format!("<table>{HEADER}{}</table>", rows(64)?);
    assert_eq!(page(&html)?, [table(&format!("{RULED}{}", lines(1, 64)?))]);
    Ok(())
}

#[test]
fn a_span_is_read_as_a_browser_reads_it() -> Tested<()> {
    let cases = [
        ("100%", 100),
        ("0", 1),
        ("", 1),
        ("x", 1),
        ("-3", 1),
        (" 2 ", 2),
        ("+2", 2),
        ("2.9", 2),
        ("16385", 16384),
        ("99999999999999999999999", 16384),
    ];
    for (told, wide) in cases {
        let html = format!("<table><tr><td colspan=\"{told}\">a</td></tr><tr><td>b</td><td>c</td></tr></table>");
        let first = if wide == 1 { "<td>a</td>".to_owned() } else { format!("<td colspan=\"{wide}\">a</td>") };
        let expected = format!("<table>\n<tr>{first}</tr>\n<tr><td>b</td><td>c</td></tr>\n</table>");
        let expected = if wide == 1 { "| a |\n| --- |\n| b | c |".to_owned() } else { expected };
        assert_eq!(page(&html)?, [table(&expected)], "{told}");
    }
    let html = "<table><tr><td rowspan=0>a</td><td>b</td></tr><tr><td>c</td></tr></table>";
    assert_eq!(page(html)?, [table("| a | b |\n| --- | --- |\n| c |")]);
    Ok(())
}

#[test]
fn a_span_on_the_largest_allowed_number_is_read() -> Tested<()> {
    let html = "<table><tr><td colspan=16384>a</td></tr><tr><td>b</td><td>c</td></tr></table>";
    let expected = "<table>\n<tr><td colspan=\"16384\">a</td></tr>\n<tr><td>b</td><td>c</td></tr>\n</table>";
    assert_eq!(page(html)?, [table(expected)]);
    Ok(())
}
