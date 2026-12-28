use std::fs;
use std::io::{Cursor, Write};

use sift_core::hash::ContentHash;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;
use sift_proto::readout::{Body, Readout};

use crate::office::{Tested, convert, paragraph, placed, read_sent, word};

pub(crate) const TOO_DEEP: &str = "lies inside more than three archives: unpack it";

pub(crate) fn archive(entries: &[(&str, &[u8])]) -> Tested<Vec<u8>> {
    packed(zip::CompressionMethod::Deflated, entries)
}

pub(crate) fn packed(method: zip::CompressionMethod, entries: &[(&str, &[u8])]) -> Tested<Vec<u8>> {
    let mut cursor = Cursor::new(Vec::new());
    let mut writer = zip::ZipWriter::new(&mut cursor);
    let options = zip::write::SimpleFileOptions::default().compression_method(method);
    for (name, body) in entries {
        if name.ends_with('/') {
            writer.add_directory(*name, options)?;
        } else {
            writer.start_file(*name, options)?;
            writer.write_all(body)?;
        }
    }
    writer.finish()?;
    Ok(cursor.into_inner())
}

pub(crate) fn listing(name: &str, names: &[&str]) -> Readout {
    let items = names
        .iter()
        .map(|item| Piece { kind: Kind::Item, text: (*item).to_owned(), place: None, marked: false })
        .collect();
    Readout { name: name.to_owned(), fields: Vec::new(), body: Body::Blocks(items), to_read: Vec::new(), source: None }
}

pub(crate) fn raw(name: &str, bytes: &[u8]) -> Readout {
    Readout {
        name: name.to_owned(),
        fields: Vec::new(),
        body: Body::Raw(bytes.to_vec()),
        to_read: Vec::new(),
        source: None,
    }
}

pub(crate) fn refused(name: &str, reason: &str) -> Readout {
    Readout {
        name: name.to_owned(),
        fields: Vec::new(),
        body: Body::Refused(reason.to_owned()),
        to_read: Vec::new(),
        source: None,
    }
}

pub(crate) fn unread(name: &str, reason: &str) -> Readout {
    Readout { body: Body::Unread(reason.to_owned()), ..refused(name, "") }
}

pub(crate) fn blocks(name: &str, pieces: Vec<Piece>) -> Readout {
    Readout { name: name.to_owned(), fields: Vec::new(), body: Body::Blocks(pieces), to_read: Vec::new(), source: None }
}

pub(crate) fn sourced(readout: Readout, bytes: &[u8]) -> Readout {
    Readout { source: Some(ContentHash::of(bytes)), ..readout }
}

pub(crate) fn read(bytes: Vec<u8>) -> Tested<Vec<Readout>> {
    read_sent("pack.zip", Sent::Bytes(bytes))
}

pub(crate) fn refusal(bytes: Vec<u8>) -> Tested<String> {
    Ok(read(bytes).err().ok_or("a refusal")?.to_string())
}

#[test]
fn a_zip_in_any_case_is_the_kind_zip_that_nests() {
    for name in ["pack.zip", "pack.ZIP", "pack.Zip"] {
        let kind = sift_convert::kind(name).map(|kind| (kind.name, kind.nests));
        assert_eq!(kind, Some(("zip".to_owned(), true)), "{name}");
    }
}

#[test]
fn a_kind_that_holds_no_file_does_not_nest() {
    let names = ["a.rtf", "a.xlsx", "a.pdf", "a.html", "a.htm", "a.log"];
    let nesting: Vec<Option<bool>> = names.iter().map(|name| sift_convert::kind(name).map(|kind| kind.nests)).collect();
    assert_eq!(nesting, vec![Some(false); 6]);
    assert_eq!(sift_convert::kind("a.zip.bak"), None);
}

#[test]
fn a_zip_gives_its_listing_then_one_readout_for_each_readable_file() -> Tested<()> {
    let document = word(&paragraph("Harbor plan"))?;
    let page = b"<p>Lighthouse report</p>";
    let log = b"first line\nsecond line";
    let bytes = archive(&[
        ("g.docx", &document),
        ("f.log", log),
        ("e.html", page),
        ("docs/c.csv", b"town,count\nNorthvale,3\n"),
        ("b.md", b"# Title\n\nSome *notes*.\n"),
        ("a.txt", b"Plain words\n"),
    ])?;
    let expected = vec![
        listing("", &["a.txt", "b.md", "docs/c.csv", "e.html", "f.log", "g.docx"]),
        raw("a.txt", b"Plain words\n"),
        raw("b.md", b"# Title\n\nSome *notes*.\n"),
        raw("docs/c.csv", b"town,count\nNorthvale,3\n"),
        sourced(blocks("e.html", convert("e.html", page.to_vec())?), page),
        sourced(blocks("f.log", convert("f.log", log.to_vec())?), log),
        sourced(blocks("g.docx", vec![placed(1, Kind::Paragraph, "Harbor plan")]), &document),
    ];
    assert_eq!(read(bytes)?, expected);
    Ok(())
}

#[test]
fn files_of_formats_nobody_reads_and_folders_are_only_listed_or_not_at_all() -> Tested<()> {
    let bytes = archive(&[
        ("folder/", b""),
        ("folder/song.mp3", b"ID3"),
        ("blob.bin", b"\0\x01"),
        ("README", b"no extension"),
        ("rows.jsonl", b"{\"a\":1}\n"),
        ("kept.txt", b"Kept\n"),
    ])?;
    let expected = vec![
        listing("", &["blob.bin", "folder/song.mp3", "kept.txt", "README", "rows.jsonl"]),
        raw("kept.txt", b"Kept\n"),
    ];
    assert_eq!(read(bytes)?, expected);
    Ok(())
}

#[test]
fn an_empty_zip_gives_one_readout_without_blocks() -> Tested<()> {
    assert_eq!(read(archive(&[])?)?, vec![listing("", &[])]);
    Ok(())
}

#[test]
fn a_zip_in_a_zip_in_a_zip_is_unfolded_and_a_fourth_level_is_refused() -> Tested<()> {
    let deepest = archive(&[("c.txt", b"Deepest\n")])?;
    let third = archive(&[("b.txt", b"Third\n"), ("c.zip", &deepest)])?;
    let second = archive(&[("a.txt", b"Second\n"), ("b.zip", &third)])?;
    let bytes = archive(&[("top.txt", b"First\n"), ("a.zip", &second)])?;
    let expected = vec![
        listing("", &["a.zip", "top.txt"]),
        listing("a.zip", &["a.txt", "b.zip"]),
        raw("a.zip/a.txt", b"Second\n"),
        listing("a.zip/b.zip", &["b.txt", "c.zip"]),
        raw("a.zip/b.zip/b.txt", b"Third\n"),
        refused("a.zip/b.zip/c.zip", TOO_DEEP),
        raw("top.txt", b"First\n"),
    ];
    assert_eq!(read(bytes)?, expected);
    Ok(())
}

#[test]
fn the_same_zip_named_by_path_gives_the_readouts_it_gives_as_bytes() -> Tested<()> {
    let inner = archive(&[("in.txt", b"Inside\n")])?;
    let bytes = archive(&[("a.txt", b"Outside\n"), ("inner.zip", &inner)])?;
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("pack.zip");
    fs::write(&path, &bytes)?;
    let size = u64::try_from(bytes.len())?;
    let by_path = read_sent("pack.zip", Sent::Path { path: path.to_string_lossy().into_owned(), size })?;
    assert_eq!(by_path, read(bytes)?);
    assert_eq!(by_path.len(), 4);
    Ok(())
}
