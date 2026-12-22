use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::excel::{at, book, shown as sheet};
use crate::office::{Tested, convert, deck, paragraph, placed, shown, word};
use crate::powerpoint::TITLE;

const WORD: &[&str] = &["docx", "docm", "dotx", "dotm"];
const POWERPOINT: &[&str] = &["pptx", "pptm", "ppsx", "ppsm", "potx", "potm"];
const EXCEL: &[&str] = &["xlsx", "xlsm", "xltx", "xltm"];
const CELL: &str = "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Harbor</t></is></c></row></sheetData>";

fn readers(extensions: &[&str]) -> Vec<Option<String>> {
    extensions.iter().map(|extension| sift_convert::kind(&format!("file.{extension}")).map(|kind| kind.name)).collect()
}

fn read_under(extensions: &[&str], bytes: &[u8]) -> Tested<Vec<Vec<Piece>>> {
    extensions.iter().map(|extension| convert(&format!("file.{extension}"), bytes.to_vec())).collect()
}

#[test]
fn every_extension_of_a_package_is_its_readers_kind() {
    assert_eq!(readers(WORD), vec![Some("word".to_owned()); 4]);
    assert_eq!(readers(POWERPOINT), vec![Some("powerpoint".to_owned()); 6]);
    assert_eq!(readers(EXCEL), vec![Some("excel".to_owned()); 4]);
}

#[test]
fn a_name_that_goes_on_after_the_extension_and_an_older_format_are_no_readers_kind() {
    assert_eq!(readers(&["docm.bak", "ppsx.old", "xltm~", "doc", "dot", "ppt", "pps", "xls", "xlt"]), vec![None; 9]);
}

#[test]
fn a_word_file_reads_alike_under_every_extension_of_its_package() -> Tested<()> {
    let read = read_under(WORD, &word(&paragraph("Harbor plan"))?)?;
    assert_eq!(read, vec![vec![placed(1, Kind::Paragraph, "Harbor plan")]; 4]);
    Ok(())
}

#[test]
fn a_deck_reads_alike_under_every_extension_of_its_package() -> Tested<()> {
    let read = read_under(POWERPOINT, &deck(&[shown(TITLE)])?)?;
    let title =
        Piece { kind: Kind::Heading(1), text: "Harbor plan".to_owned(), place: Some(Place::Slide(1)), marked: false };
    assert_eq!(read, vec![vec![title]; 6]);
    Ok(())
}

#[test]
fn a_workbook_reads_alike_under_every_extension_of_its_package() -> Tested<()> {
    let read = read_under(EXCEL, &book(&[sheet("Words", CELL)])?)?;
    assert_eq!(read, vec![vec![at("Words", 1..=1, Kind::Table, "| Harbor |\n| --- |")]; 4]);
    Ok(())
}
