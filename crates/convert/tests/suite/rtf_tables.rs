use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::{block, prose};
use crate::office::{Tested, joined};
use crate::rtf_text::{refused, rich};

const BODY_ROWS: usize = 64;
const MOST_COLUMNS: usize = 1 << 14;
const LONG_CELL: usize = 40_000;
const SQUARE: &str = "| A | B |\n| --- | --- |\n| C | D |";

fn table(text: &str) -> Piece {
    block(Kind::Table, text)
}

fn row(cells: &str) -> String {
    format!("\\trowd\\pard\\intbl {cells}\\cell\\row ")
}

#[test]
fn rows_of_cells_become_one_table_between_the_paragraphs() -> Tested<()> {
    let read = rich(concat!(
        r" Before\par\trowd\cellx100\cellx200\pard\intbl A\cell B\cell\row",
        r"\trowd\cellx100\cellx200\pard\intbl C\cell D\cell\row\pard After\par",
    ))?;
    assert_eq!(read, vec![prose("Before"), table(SQUARE), prose("After")]);
    Ok(())
}

#[test]
fn a_table_ends_with_the_file() -> Tested<()> {
    assert_eq!(rich(r"\trowd\intbl A\cell B\cell\row\intbl C\cell D\cell\row")?, vec![table(SQUARE)]);
    Ok(())
}

#[test]
fn a_last_row_without_its_end_and_a_last_cell_without_its_end_are_kept() -> Tested<()> {
    assert_eq!(rich(r"\intbl A\cell B\cell\row\intbl C\cell D\cell")?, vec![table(SQUARE)]);
    assert_eq!(rich(r"\intbl A\cell B\cell\row\intbl C\cell D")?, vec![table(SQUARE)]);
    let followed = rich(r"\intbl A\cell B\cell\row\intbl C\cell D\cell\pard After\par")?;
    assert_eq!(followed, vec![table(SQUARE), prose("After")]);
    Ok(())
}

#[test]
fn paragraphs_and_bars_inside_a_cell_stay_in_the_cell() -> Tested<()> {
    let read = rich(r"\intbl one\par two|x\cell\row")?;
    assert_eq!(read, vec![table("| one two\\|x |\n| --- |")]);
    Ok(())
}

#[test]
fn a_nested_table_stays_inside_the_outer_cell() -> Tested<()> {
    let read = rich(concat!(
        r"\intbl Outer \nestcell inner\nestrow more{\*\nesttableprops\trowd\nestrow}{\nonesttables\par}",
        r"\cell Next\cell\row",
    ))?;
    assert_eq!(read, vec![table("| Outer inner more | Next |\n| --- | --- |")]);
    Ok(())
}

#[test]
fn a_row_without_cells_makes_no_table() -> Tested<()> {
    assert_eq!(rich(r"\trowd\row Text\par")?, vec![prose("Text")]);
    Ok(())
}

#[test]
fn a_footnote_in_a_cell_follows_the_table() -> Tested<()> {
    let read = rich(r"\intbl A{\footnote Cell note}\cell\row\pard After\par")?;
    assert_eq!(read, vec![table("| A |\n| --- |"), prose("Cell note"), prose("After")]);
    Ok(())
}

#[test]
fn a_long_table_is_cut_after_sixty_four_body_rows_and_repeats_its_header() -> Tested<()> {
    let rows = joined(0..=BODY_ROWS, |number| row(&format!("r{number}")));
    let read = rich(&format!("{}{rows}", row("H")))?;
    let first = joined(0..BODY_ROWS, |number| format!("\n| r{number} |"));
    let expected = vec![table(&format!("| H |\n| --- |{first}")), table("| H |\n| --- |\n| r64 |")];
    assert_eq!(read, expected);
    Ok(())
}

#[test]
fn a_table_of_large_cells_is_cut_at_sixty_four_kibibytes() -> Tested<()> {
    let (one, two) = ("a".repeat(LONG_CELL), "b".repeat(LONG_CELL));
    let read = rich(&format!("{}{}{}", row("H"), row(&one), row(&two)))?;
    let expected = vec![table(&format!("| H |\n| --- |\n| {one} |")), table(&format!("| H |\n| --- |\n| {two} |"))];
    assert_eq!(read, expected);
    Ok(())
}

#[test]
fn a_table_with_more_columns_than_the_converter_reads_is_refused() -> Tested<()> {
    let cells = joined(0..=MOST_COLUMNS, |_| r"a\cell ".to_owned());
    for ending in [r"\row", r"\pard\par", ""] {
        let said = refused(format!("{{\\rtf1\\intbl {cells}{ending}}}").into_bytes())?;
        assert_eq!(said, "a table holds more columns than the converter reads", "{ending}");
    }
    Ok(())
}
