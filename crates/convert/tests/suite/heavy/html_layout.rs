use sift_proto::block::Piece;

use crate::html_text::page;
use crate::office::Tested;

const MOST_PIECES: usize = 1 << 18;

const TOO_MANY_PIECES: &str = "the file holds more blocks than the converter returns";

fn twice(rows: usize) -> Tested<Vec<Piece>> {
    let rows = "<tr><td>".repeat(rows);
    page(&format!("<table>{rows}<tr><td><table>{rows}"))
}

fn refusal(read: Tested<Vec<Piece>>) -> Option<String> {
    read.err().map(|fault| fault.to_string())
}

#[test]
fn the_rows_that_tables_inside_tables_hold_together_are_bounded() -> Tested<()> {
    assert_eq!(twice(MOST_PIECES / 2 - 1)?, []);
    Ok(())
}

#[test]
fn more_rows_than_that_in_two_tables_together_are_refused() {
    assert_eq!(refusal(twice(MOST_PIECES / 2 + 1)).as_deref(), Some(TOO_MANY_PIECES));
}

#[test]
fn a_cell_holds_as_many_pieces_as_a_file_may_give() -> Tested<()> {
    assert_eq!(page(&format!("<table><tr><td>a<td>{}", "<div>b".repeat(MOST_PIECES - 1)))?.len(), MOST_PIECES);
    Ok(())
}

#[test]
fn a_cell_that_holds_one_piece_more_is_refused() {
    let read = page(&format!("<table><tr><td>a<td>{}", "<div>b".repeat(MOST_PIECES)));
    assert_eq!(refusal(read).as_deref(), Some(TOO_MANY_PIECES));
}
