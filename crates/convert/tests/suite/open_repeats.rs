use std::path::Path;

use sift_convert::{ConvertFault, Converter, MEMORY_CAP, Process};

use crate::PATIENCE;
use crate::office::Tested;
use crate::open_kit::{body_of, grid, line, refusal_of};

const MOST_REPEATS: usize = 16_384;
const LONG_CELL: usize = 64 << 10;
const TOO_MUCH: &str = "the file holds more text than the converter returns";
const TOO_MANY_HELD: &str = "a table's merged cells keep more cells together than the converter reads at once";
const TOO_WIDE: &str = "a table holds more columns than the converter reads";
const WIDE_CELLS: usize = 2_000;

fn cell(attributes: &str, inner: &str) -> String {
    format!("<table:table-cell {attributes}>{inner}</table:table-cell>")
}

fn long() -> String {
    format!("<text:p>{}</text:p>", "w".repeat(LONG_CELL))
}

fn rows(times: usize, cells: &str) -> String {
    format!("<table:table-row table:number-rows-repeated=\"{times}\">{cells}</table:table-row>")
}

fn across(times: usize) -> String {
    format!("table:number-columns-repeated=\"{times}\"")
}

fn refused_by_the_worker(name: &str, bytes: Vec<u8>) -> Tested<Option<ConvertFault>> {
    let program = Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let worker = Process::start(program, PATIENCE, Some(MEMORY_CAP)).map_err(|fault| fault.to_string())?;
    let refusal = worker.convert(name, bytes.clone()).err();
    drop(worker);
    let Some(ConvertFault::Refused(said)) = &refusal else { return Ok(refusal) };
    let here = refusal_of(name, bytes)?;
    if here != *said {
        return Err(format!("the worker said `{said}` and the reader `{here}`").into());
    }
    Ok(refusal)
}

fn too_much() -> ConvertFault {
    ConvertFault::Refused(TOO_MUCH.to_owned())
}

#[test]
fn a_cell_repeated_past_what_a_file_may_hold_is_refused_before_it_is_copied() -> Tested<()> {
    let table = grid("T", &line(&cell(&across(MOST_REPEATS), &long())));
    assert_eq!(refused_by_the_worker("wide.odt", body_of("text", "", &table)?)?, Some(too_much()));
    Ok(())
}

#[test]
fn a_row_of_empty_cells_wider_than_a_table_may_be_is_refused_before_its_cells_are_copied() -> Tested<()> {
    let row = line(&cell(&across(MOST_REPEATS), "").repeat(WIDE_CELLS));
    let wide = Some(ConvertFault::Refused(TOO_WIDE.to_owned()));
    assert_eq!(refused_by_the_worker("wide.odt", body_of("text", "", &grid("T", &row))?)?, wide);
    Ok(())
}

#[test]
fn rows_that_merged_cells_keep_together_are_refused_once_they_hold_too_many_cells() -> Tested<()> {
    let merged = cell(&format!("{} table:number-rows-spanned=\"2\"", across(MOST_REPEATS)), "");
    let endless = grid("T", &rows(MOST_REPEATS, &merged));
    let held = Some(ConvertFault::Refused(TOO_MANY_HELD.to_owned()));
    assert_eq!(refused_by_the_worker("held.odt", body_of("text", "", &endless)?)?, held);
    let over = grid("T", &rows(65, &merged));
    assert_eq!(refusal_of("held.odt", body_of("text", "", &over)?)?, TOO_MANY_HELD);
    Ok(())
}

#[test]
fn rows_that_merged_cells_keep_together_are_refused_once_they_hold_too_much_text() -> Tested<()> {
    let merged = cell("table:number-rows-spanned=\"2\"", &long());
    let table = grid("T", &rows(MOST_REPEATS, &merged));
    assert_eq!(refused_by_the_worker("held.odt", body_of("text", "", &table)?)?, Some(too_much()));
    Ok(())
}

fn nested() -> String {
    let inner = grid("Inner", &rows(MOST_REPEATS, &cell("", &long())));
    grid("Outer", &line(&cell("", &inner)))
}

#[test]
fn a_table_inside_a_cell_of_a_text_is_held_to_what_a_file_may_hold() -> Tested<()> {
    assert_eq!(refused_by_the_worker("nested.odt", body_of("text", "", &nested())?)?, Some(too_much()));
    Ok(())
}

#[test]
fn a_table_inside_a_cell_of_a_sheet_is_held_to_what_a_file_may_hold() -> Tested<()> {
    assert_eq!(refused_by_the_worker("nested.ods", body_of("spreadsheet", "", &nested())?)?, Some(too_much()));
    Ok(())
}

#[test]
fn repeats_within_the_bounds_are_read_as_before() -> Tested<()> {
    let table = grid(
        "T",
        &[line(&cell(&across(3), "<text:p>a</text:p>")), rows(2, &cell(&across(3), "<text:p>b</text:p>"))].concat(),
    );
    let read = crate::office::convert("small.odt", body_of("text", "", &table)?)?;
    let texts: Vec<&str> = read.iter().map(|piece| piece.text.as_str()).collect();
    assert_eq!(texts, ["| a | a | a |\n| --- | --- | --- |\n| b | b | b |\n| b | b | b |"]);
    Ok(())
}
