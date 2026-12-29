use sift_proto::block::fits;
use sift_proto::converting::Sent;

use crate::excel::book;
use crate::excel::shown;
use crate::html_text::page;
use crate::office::Tested;
use crate::office::convert;
use crate::office::read_sent;
use crate::open_kit::body_of;
use crate::open_kit::boxed;
use crate::open_kit::grid;
use crate::open_kit::line;
use crate::open_kit::words;
use crate::zipped::archive;
use crate::zipped::raw;
use crate::zipped::read;

const PAST_ONE_BLOCK: usize = (1 << 20) + 1;
const MOST_COLUMNS: usize = 1 << 14;
pub(crate) const MOST_PIECES: usize = 1 << 18;

const READERS: &[&str] = &[
    "a.log", "a.html", "a.mht", "a.ipynb", "a.rtf", "a.docx", "a.pptx", "a.xlsx", "a.odt", "a.ods", "a.odp", "a.pdf",
    "a.png",
];

const OFFICE_FILES: [&str; 5] = ["a.docx", "a.pptx", "a.odt", "a.ods", "a.odp"];
const HOLDERS: [&str; 5] = ["a.zip", "a.tar", "a.gz", "a.eml", "a.msg"];
const HOLDERS_THEMSELVES: u64 = 45;
const TOO_WIDE: &str = "a table holds more columns than the converter reads";
const NOTE: &[u8] = b"Tide table\n";

struct Kept {
    name: &'static str,
    version: u64,
}

const BEFORE_THE_REVIEW: &[Kept] = &[
    Kept { name: "a.zip", version: 2 },
    Kept { name: "a.tar", version: 1 },
    Kept { name: "a.gz", version: 1 },
    Kept { name: "a.eml", version: 2 },
    Kept { name: "a.msg", version: 3 },
];

fn pictured() -> String {
    let picture = "A".repeat(PAST_ONE_BLOCK);
    format!(
        r#"{{"cells":[{{"cell_type":"markdown","source":"![pier](data:image/png;base64,{picture})"}},{{"cell_type":"raw","source":"after"}}]}}"#
    )
}

fn outcome(name: &str, bytes: Vec<u8>) -> &'static str {
    if read_sent(name, Sent::Bytes(bytes)).is_ok() { "read" } else { "refused" }
}

#[test]
fn a_notebook_with_a_picture_larger_than_a_block_in_its_text_is_read() -> Tested<()> {
    let read = convert("notes.ipynb", pictured().into_bytes())?;
    assert_eq!(read.last().map(|piece| piece.text.as_str()), Some("after"));
    assert!(fits(&read), "a block is larger than the converter returns");
    Ok(())
}

#[test]
fn an_archive_with_such_a_notebook_still_gives_its_other_files() -> Tested<()> {
    let readouts = read(archive(&[("notes.ipynb", pictured().as_bytes()), ("tides.txt", NOTE)])?)?;
    assert_eq!(readouts.last(), Some(&raw("tides.txt", NOTE)));
    Ok(())
}

#[test]
fn a_file_that_holds_others_is_read_anew_after_the_readers_of_what_it_holds_changed() {
    let raised = |kept: &&Kept| sift_convert::kind(kept.name).is_some_and(|kind| kind.version > kept.version);
    let stale: Vec<&str> = BEFORE_THE_REVIEW.iter().filter(|kept| !raised(kept)).map(|kept| kept.name).collect();
    assert_eq!(stale, Vec::<&str>::new());
}

#[test]
fn the_version_of_a_file_that_holds_others_rises_with_that_of_every_reader() {
    let version = |name: &str| sift_convert::kind(name).map_or(0, |kind| kind.version);
    let pictures = |name: &&str| if OFFICE_FILES.contains(name) { version("a.png") } else { 0 };
    let readers: u64 = READERS.iter().map(|name| version(name).saturating_sub(pictures(name))).sum();
    for name in HOLDERS {
        assert_eq!(version(name), readers.saturating_add(HOLDERS_THEMSELVES), "{name}");
    }
}

pub(crate) fn empty_rows(count: usize) -> String {
    format!("<table>{}</table>", "<tr><td>".repeat(count))
}

#[test]
fn a_web_table_of_one_column_without_end_is_refused() -> Tested<()> {
    let refusal = page(&empty_rows(MOST_PIECES.saturating_add(1))).err().ok_or("a refusal")?;
    assert_eq!(refusal.to_string(), "the file holds more blocks than the converter returns");
    Ok(())
}

#[test]
fn a_web_table_whose_later_row_is_wide_is_one_table() -> Tested<()> {
    let read = page("<table><tr><td>a<tr><td>b<tr><td>c<td>d<tr><td>e</table>")?;
    let texts: Vec<&str> = read.iter().map(|piece| piece.text.as_str()).collect();
    assert_eq!(texts, ["| a |\n| --- |\n| b |\n| c | d |\n| e |"]);
    Ok(())
}

#[test]
fn a_row_of_a_web_table_is_refused_at_its_first_cell_too_many_before_the_rest_is_read() -> Tested<()> {
    let cells = "<td>".repeat(MOST_COLUMNS.saturating_add(1));
    let html = format!("<table><tr>{cells}<td><td colspan=\"many\">x</table>");
    assert_eq!(page(&html).err().ok_or("a refusal")?.to_string(), TOO_WIDE);
    Ok(())
}

#[test]
fn a_value_under_a_merged_cell_is_answered_alike_in_both_kinds_of_spreadsheet() -> Tested<()> {
    let body = concat!(
        "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>A</t></is></c>",
        "<c r=\"B1\" t=\"inlineStr\"><is><t>B</t></is></c></row></sheetData>",
        "<mergeCells count=\"1\"><mergeCell ref=\"A1:B1\"/></mergeCells>",
    );
    let merged = format!("<table:table-cell table:number-columns-spanned=\"2\">{}</table:table-cell>", words("A"));
    let row = line(&[merged, boxed("B")].concat());
    let open = body_of("spreadsheet", "", &grid("Stock", &row))?;
    assert_eq!(outcome("ledger.xlsx", book(&[shown("Stock", body)])?), outcome("ledger.ods", open));
    Ok(())
}
