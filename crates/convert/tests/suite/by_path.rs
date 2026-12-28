use std::fs::{self, File};
use std::path::Path;

use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;

use crate::excel::{book, shown as sheet};
use crate::office::{Tested, convert, convert_sent, deck, deck_files, placed, shown, word};
use crate::powerpoint::SECOND;

const WHOLE_LIMIT: u64 = 64 << 20;
const BIG_ENTRY: usize = 70 << 20;
const WORKBOOK_ROWS: &str =
    "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Whole</t></is></c></row></sheetData>";

fn placed_at(folder: &Path, name: &str, bytes: &[u8]) -> Tested<Sent> {
    let path = folder.join(name);
    fs::write(&path, bytes)?;
    Ok(Sent::Path { path: path.to_string_lossy().into_owned(), size: u64::try_from(bytes.len())? })
}

fn refusal(name: &str, sent: Sent) -> Tested<String> {
    Ok(convert_sent(name, sent).err().ok_or("a refusal")?.to_string())
}

#[test]
fn a_word_file_named_by_path_gives_the_blocks_it_gives_as_bytes() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let document = word("<w:p><w:r><w:t>By path</w:t></w:r></w:p>")?;
    let by_path = convert_sent("plan.docx", placed_at(folder.path(), "plan.docx", &document)?)?;
    assert_eq!(by_path, vec![placed(1, Kind::Paragraph, "By path")]);
    assert_eq!(by_path, convert("plan.docx", document)?);
    Ok(())
}

#[test]
fn a_deck_named_by_path_gives_the_blocks_it_gives_as_bytes() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let slides = deck(&[shown(SECOND)])?;
    let by_path = convert_sent("talk.pptx", placed_at(folder.path(), "talk.pptx", &slides)?)?;
    let expected = Piece {
        kind: Kind::Paragraph,
        text: "Second slide paragraph".to_owned(),
        place: Some(sift_core::place::Place::Slide(1)),
        marked: false,
    };
    assert_eq!(by_path, vec![expected]);
    assert_eq!(by_path, convert("talk.pptx", slides)?);
    Ok(())
}

#[test]
fn a_workbook_named_by_path_gives_the_blocks_it_gives_as_bytes() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let workbook = book(&[sheet("Sales", WORKBOOK_ROWS)])?;
    let by_path = convert_sent("sales.xlsx", placed_at(folder.path(), "sales.xlsx", &workbook)?)?;
    assert_eq!(by_path.len(), 1);
    assert_eq!(by_path, convert("sales.xlsx", workbook)?);
    Ok(())
}

#[test]
fn a_plain_log_named_by_path_is_read() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let sent = placed_at(folder.path(), "notes.log", b"first line\nsecond line\n\nanother paragraph\n")?;
    let expected = vec![
        Piece { kind: Kind::Paragraph, text: "first line\nsecond line".to_owned(), place: None, marked: false },
        Piece { kind: Kind::Paragraph, text: "another paragraph".to_owned(), place: None, marked: false },
    ];
    assert_eq!(convert_sent("notes.log", sent)?, expected);
    Ok(())
}

#[test]
fn a_plain_log_over_the_whole_limit_named_by_path_is_refused() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("huge.log");
    let size = WHOLE_LIMIT + 1;
    File::create(&path)?.set_len(size)?;
    let sent = Sent::Path { path: path.to_string_lossy().into_owned(), size };
    assert_eq!(refusal("huge.log", sent)?, "is larger than 64 MiB: split the file");
    Ok(())
}

#[test]
fn a_path_that_does_not_exist_is_refused_as_not_opened() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("absent.log");
    let sent = Sent::Path { path: path.to_string_lossy().into_owned(), size: 0 };
    assert!(refusal("absent.log", sent)?.starts_with("cannot be read"));
    Ok(())
}

#[test]
fn a_size_that_is_not_the_files_is_refused_as_changed() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let cases = [("seven.log", b"one two".as_slice(), [6_u64, 8]), ("empty.log", b"".as_slice(), [1, 2])];
    for (name, bytes, wrong) in cases {
        let Sent::Path { path, .. } = placed_at(folder.path(), name, bytes)? else { return Err("a path".into()) };
        for told in wrong {
            let sent = Sent::Path { path: path.clone(), size: told };
            assert_eq!(refusal(name, sent)?, "changed while it was read: sync again", "{name} told as {told}");
        }
    }
    Ok(())
}

#[test]
fn a_deck_over_the_whole_limit_with_a_stored_entry_is_read_by_path() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let bytes = deck_files(&[shown(SECOND)]).stored("ppt/media/huge.bin", &"\0".repeat(BIG_ENTRY)).zipped()?;
    assert!(u64::try_from(bytes.len())? > WHOLE_LIMIT);
    let sent = placed_at(folder.path(), "big.pptx", &bytes)?;
    let expected = Piece {
        kind: Kind::Paragraph,
        text: "Second slide paragraph".to_owned(),
        place: Some(sift_core::place::Place::Slide(1)),
        marked: false,
    };
    assert_eq!(convert_sent("big.pptx", sent)?, vec![expected]);
    Ok(())
}
