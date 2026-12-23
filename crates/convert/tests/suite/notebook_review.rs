use std::path::Path;

use sift_convert::Process;
use sift_core::text::Kind;
use sift_proto::block::{Piece, fits};
use sift_proto::readout::Readout;
use sift_testkit::converter::read_whole;

use crate::html_text::{block, prose};
use crate::office::{Tested, convert, joined};
use crate::{PATIENCE, clock};

const EMPTIES: usize = 1_000_000;
const SMALL_CAP: u64 = 64 << 20;
const KEPT: usize = 256 << 10;
const CUT: &str = "[the output goes on: sift keeps the first 256 KiB of a cell's outputs]";
const LINE: usize = 100;
const MOST_PIECES: usize = 1 << 18;
const TOO_MANY: &str = "the file holds more blocks than the converter returns";

fn empties(written: &str) -> String {
    vec![written; EMPTIES].join(",")
}

fn through_the_worker(json: String) -> Tested<Vec<Readout>> {
    let program = Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let worker = Process::start(program, PATIENCE, Some(SMALL_CAP), clock()).map_err(|fault| fault.to_string())?;
    let read = read_whole(&worker, "notes.ipynb", json.into_bytes()).map_err(|fault| fault.to_string());
    drop(worker);
    Ok(read?)
}

fn lines(count: usize) -> Vec<String> {
    (0..count).map(|number| format!("{number:0>width$}\n", width = LINE.saturating_sub(1))).collect()
}

fn quoted(lines: &[String]) -> String {
    let each: Vec<String> = lines.iter().map(|line| format!("\"{}\\n\"", line.trim_end())).collect();
    format!("[{}]", each.join(","))
}

fn notebook(json: &str) -> Tested<Vec<Piece>> {
    convert("notes.ipynb", json.as_bytes().to_vec())
}

#[test]
fn millions_of_empty_outputs_cost_no_memory() -> Tested<()> {
    let json = format!(r#"{{"cells":[{{"cell_type":"code","source":"x = 1","outputs":[{}]}}]}}"#, empties("{}"));
    assert_eq!(through_the_worker(json)?, Readout::whole(vec![block(Kind::Code, "x = 1")]));
    Ok(())
}

#[test]
fn millions_of_empty_cells_and_sheets_cost_no_memory() -> Tested<()> {
    let last = r#"{"cell_type":"raw","source":"last"}"#;
    let cells = format!(r#"{{"cells":[{},{last}]}}"#, empties("{}"));
    assert_eq!(through_the_worker(cells)?, Readout::whole(vec![prose("last")]));
    let sheets = format!(r#"{{"worksheets":[{},{{"cells":[{last}]}}]}}"#, empties("{}"));
    assert_eq!(through_the_worker(sheets)?, Readout::whole(vec![prose("last")]));
    Ok(())
}

#[test]
fn millions_of_empty_lines_cost_no_memory() -> Tested<()> {
    let json = format!(r#"{{"cells":[{{"cell_type":"code","source":[{},"x = 1"]}}]}}"#, empties("\"\""));
    assert_eq!(through_the_worker(json)?, Readout::whole(vec![block(Kind::Code, "x = 1")]));
    Ok(())
}

#[test]
fn a_long_output_is_cut_at_a_line_with_a_line_that_says_so_and_the_notebook_is_read() -> Tested<()> {
    let log = lines(5_000);
    let json = format!(
        r#"{{"cells":[{{"cell_type":"code","source":"train()","outputs":[{{"text":{}}}]}},{{"cell_type":"raw","source":"after"}}]}}"#,
        quoted(&log)
    );
    let whole = KEPT / LINE;
    let kept = joined(log.iter().take(whole), Clone::clone);
    let expected =
        [block(Kind::Code, "train()"), block(Kind::Code, &format!("{}\n{CUT}", kept.trim_end())), prose("after")];
    assert_eq!(notebook(&json)?, expected);
    Ok(())
}

#[test]
fn the_outputs_of_one_cell_share_what_is_kept_and_those_after_the_cut_are_left_out() -> Tested<()> {
    let (first, second) = (lines(2_000), lines(2_000));
    let json = format!(
        r#"{{"cells":[{{"cell_type":"code","source":"run()","outputs":[{{"text":{}}},{{"text":{}}},{{"text":"late"}}]}}]}}"#,
        quoted(&first),
        quoted(&second)
    );
    let room = (KEPT / LINE).saturating_sub(first.len());
    let rest = joined(second.iter().take(room), Clone::clone);
    let expected = [
        block(Kind::Code, "run()"),
        block(Kind::Code, joined(first.iter(), Clone::clone).trim_end()),
        block(Kind::Code, &format!("{}\n{CUT}", rest.trim_end())),
    ];
    assert_eq!(notebook(&json)?, expected);
    Ok(())
}

#[test]
fn an_output_that_is_one_long_line_is_cut_inside_the_line() -> Tested<()> {
    let json =
        format!(r#"{{"cells":[{{"cell_type":"code","source":"x","outputs":[{{"text":"{}"}}]}}]}}"#, "é".repeat(KEPT));
    let expected = [block(Kind::Code, "x"), block(Kind::Code, &format!("{}\n{CUT}", "é".repeat(KEPT / 2)))];
    assert_eq!(notebook(&json)?, expected);
    Ok(())
}

#[test]
fn a_source_longer_than_a_block_is_kept_whole_in_pieces_that_fit() -> Tested<()> {
    let source = lines(30_000);
    let json = format!(r#"{{"cells":[{{"cell_type":"code","source":{}}}]}}"#, quoted(&source));
    let read = notebook(&json)?;
    let texts: Vec<&str> = read.iter().map(|piece| piece.text.as_str()).collect();
    assert_eq!(texts.join("\n"), joined(source.iter(), Clone::clone).trim_end());
    assert_eq!((fits(&read), read.len(), read.iter().all(|piece| piece.kind == Kind::Code)), (true, 6, true));
    Ok(())
}

fn raw_cells(count: usize) -> String {
    vec![r#"{"cell_type":"raw","source":"x"}"#; count].join(",")
}

#[test]
fn a_notebook_with_more_blocks_than_the_converter_returns_is_refused_in_cells_and_in_worksheets() -> Tested<()> {
    let most = notebook(&format!(r#"{{"cells":[{}]}}"#, raw_cells(MOST_PIECES)))?;
    assert_eq!(most.len(), MOST_PIECES);
    let over = raw_cells(MOST_PIECES.saturating_add(1));
    let said = |json: String| notebook(&json).err().map(|refused| refused.to_string());
    assert_eq!(said(format!(r#"{{"cells":[{over}]}}"#)), Some(TOO_MANY.to_owned()));
    assert_eq!(said(format!(r#"{{"worksheets":[{{"cells":[{over}]}}]}}"#)), Some(TOO_MANY.to_owned()));
    Ok(())
}
