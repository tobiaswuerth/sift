use std::fs;

use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;
use sift_proto::readout::{Body, Readout};

use crate::mail_build::{
    attached, eml, forwarded, headed, mixed, paragraph, piece, read_mail, standard, under, unnamed,
};
use crate::office::{Tested, convert, paragraph as word_paragraph, read_sent, word};
use crate::zipped::{TOO_DEEP, archive, blocks, listing, raw, read, refused, sourced, unread};

const NO_PDF_LIBRARY: &str = "cannot be read without sift's PDF library: put it beside sift-convert";

const SIGNED: &str = "Outer words.";

pub(crate) fn item(name: &str) -> Piece {
    piece(Kind::Item, name)
}

pub(crate) fn outer(items: &[&str]) -> Readout {
    let rest = [vec![paragraph(SIGNED)], items.iter().map(|name| item(name)).collect()].concat();
    standard("", rest)
}

fn with(parts: &[String]) -> Vec<u8> {
    mixed("outer", &headed(&[]), SIGNED, parts)
}

fn inner(subject: &str) -> Vec<u8> {
    eml(&headed(&[("Subject", subject)]), "Inner words.\r\n")
}

fn names(readouts: &[Readout]) -> Vec<&str> {
    readouts.iter().map(|readout| readout.name.as_str()).collect()
}

#[test]
fn a_text_attachment_gives_its_bytes_as_raw() -> Tested<()> {
    let bytes = with(&[attached("notes.txt", "text/plain", b"Attached words.\n")]);
    assert_eq!(read_mail(bytes)?, vec![outer(&["notes.txt"]), raw("notes.txt", b"Attached words.\n")]);
    Ok(())
}

#[test]
fn a_word_attachment_gives_the_blocks_it_gives_alone() -> Tested<()> {
    let document = word(&word_paragraph("Harbor plan"))?;
    let bytes = with(&[attached("report.docx", "application/octet-stream", &document)]);
    let alone = sourced(blocks("report.docx", convert("report.docx", document.clone())?), &document);
    assert_eq!(read_mail(bytes)?, vec![outer(&["report.docx"]), alone]);
    Ok(())
}

#[test]
fn an_attachment_of_a_format_nobody_reads_is_listed_and_not_read() -> Tested<()> {
    let bytes = with(&[attached("song.mp3", "audio/mpeg", b"ID3")]);
    assert_eq!(read_mail(bytes)?, vec![outer(&["song.mp3"])]);
    Ok(())
}

#[test]
fn attachments_of_one_name_are_told_apart_by_a_number() -> Tested<()> {
    let bytes = with(&[
        attached("notes.txt", "text/plain", b"One\n"),
        attached("Notes.TXT", "text/plain", b"Two\n"),
        attached("notes.txt", "text/plain", b"Three\n"),
        attached("README", "application/octet-stream", b"x"),
        attached("README", "application/octet-stream", b"y"),
        attached(".env", "application/octet-stream", b"z"),
        attached(".env", "application/octet-stream", b"w"),
    ]);
    let listed = ["notes.txt", "Notes (2).TXT", "notes (3).txt", "README", "README (2)", ".env", ".env (2)"];
    let expected = vec![
        outer(&listed),
        raw("notes.txt", b"One\n"),
        raw("Notes (2).TXT", b"Two\n"),
        raw("notes (3).txt", b"Three\n"),
    ];
    assert_eq!(read_mail(bytes)?, expected);
    Ok(())
}

#[test]
fn a_name_with_a_folder_path_keeps_its_last_part() -> Tested<()> {
    let bytes = with(&[
        attached("reports/2026/notes.txt", "text/plain", b"One\n"),
        attached("..\\\\..\\\\more.txt", "text/plain", b"Two\n"),
    ]);
    let expected = vec![outer(&["notes.txt", "more.txt"]), raw("notes.txt", b"One\n"), raw("more.txt", b"Two\n")];
    assert_eq!(read_mail(bytes)?, expected);
    Ok(())
}

#[test]
fn a_name_that_ends_in_a_slash_is_no_name() -> Tested<()> {
    let bytes = with(&[attached("folder/", "application/pdf", b"%PDF")]);
    assert_eq!(read_mail(bytes)?, vec![outer(&["part-1.pdf"]), unread("part-1.pdf", NO_PDF_LIBRARY)]);
    Ok(())
}

#[test]
fn unnamed_parts_are_named_by_their_number_and_subtype() -> Tested<()> {
    let zipped = archive(&[("a.txt", b"Zip words\n")])?;
    let bytes = with(&[
        unnamed("application/pdf", b"%PDF"),
        unnamed("text/html", b"<p>Page words.</p>"),
        unnamed("text/plain", b"Plain words\n"),
        unnamed("application/zip", &zipped),
        unnamed("application/octet-stream", b"\0\x01"),
        unnamed("application/PDF", b"%PDF"),
    ]);
    let listed = ["part-1.pdf", "part-2.html", "part-3.txt", "part-4.zip", "part-5", "part-6.pdf"];
    let page = convert("page.html", b"<p>Page words.</p>".to_vec())?;
    let expected = vec![
        outer(&listed),
        unread("part-1.pdf", NO_PDF_LIBRARY),
        sourced(blocks("part-2.html", page), b"<p>Page words.</p>"),
        raw("part-3.txt", b"Plain words\n"),
        listing("part-4.zip", &["a.txt"]),
        raw("part-4.zip/a.txt", b"Zip words\n"),
        unread("part-6.pdf", NO_PDF_LIBRARY),
    ];
    assert_eq!(read_mail(bytes)?, expected);
    Ok(())
}

#[test]
fn a_nested_message_is_read_as_a_message_under_its_name() -> Tested<()> {
    let note = inner("Inner note");
    let bytes = with(&[forwarded(Some("forward"), &note)]);
    let readouts = read_mail(bytes)?;
    assert_eq!(names(&readouts), ["", "forward.eml"]);
    let alone = read_mail(note)?;
    assert_eq!(readouts.get(1), under("forward.eml", alone).first());
    let fields: Vec<&str> =
        readouts.get(1).map_or_default(|found| found.fields.iter().map(|field| field.value.as_str()).collect());
    assert_eq!(fields, ["Inner note", "2026-03-10T09:30:00", "mara@example.org", "tomas@example.com"]);
    Ok(())
}

#[test]
fn a_nested_message_keeps_a_name_that_already_ends_in_eml() -> Tested<()> {
    let readouts = read_mail(with(&[forwarded(Some("Forward.EML"), &inner("Inner note"))]))?;
    assert_eq!(names(&readouts), ["", "Forward.EML"]);
    Ok(())
}

#[test]
fn an_unnamed_nested_message_is_named_by_its_number() -> Tested<()> {
    let bytes = with(&[attached("a.txt", "text/plain", b"x\n"), forwarded(None, &inner("Inner note"))]);
    let readouts = read_mail(bytes)?;
    assert_eq!(names(&readouts), ["", "a.txt", "message-2.eml"]);
    assert_eq!(readouts.first(), Some(&outer(&["a.txt", "message-2.eml"])));
    Ok(())
}

#[test]
fn a_nested_message_with_an_attachment_gives_it_under_the_nested_name() -> Tested<()> {
    let note = mixed(
        "inside",
        &headed(&[("Subject", "Inner note")]),
        "Inner words.",
        &[attached("deep.txt", "text/plain", b"Deep\n")],
    );
    let readouts = read_mail(with(&[forwarded(Some("fwd.eml"), &note)]))?;
    assert_eq!(names(&readouts), ["", "fwd.eml", "fwd.eml/deep.txt"]);
    assert_eq!(readouts.get(2), Some(&raw("fwd.eml/deep.txt", b"Deep\n")));
    let alone = read_mail(note)?;
    assert_eq!(readouts.get(1..), Some(under("fwd.eml", alone).as_slice()));
    Ok(())
}

#[test]
fn a_zip_attachment_is_unfolded_under_its_name() -> Tested<()> {
    let zipped = archive(&[("a.txt", b"Zip words\n")])?;
    let bytes = with(&[attached("bundle.zip", "application/zip", &zipped)]);
    let expected =
        vec![outer(&["bundle.zip"]), listing("bundle.zip", &["a.txt"]), raw("bundle.zip/a.txt", b"Zip words\n")];
    assert_eq!(read_mail(bytes)?, expected);
    Ok(())
}

#[test]
fn a_message_in_a_zip_is_read_under_its_path() -> Tested<()> {
    let note = with(&[attached("notes.txt", "text/plain", b"Attached words.\n")]);
    let packed = archive(&[("box/hello.eml", &note)])?;
    let expected = [vec![listing("", &["box/hello.eml"])], under("box/hello.eml", read_mail(note)?)].concat();
    assert_eq!(read(packed)?, expected);
    Ok(())
}

#[test]
fn four_messages_inside_each_other_read_three_and_refuse_the_fourth() -> Tested<()> {
    let fourth = inner("Fourth");
    let third = mixed("l3", &headed(&[("Subject", "Third")]), "Three.", &[forwarded(Some("four.eml"), &fourth)]);
    let second = mixed("l2", &headed(&[("Subject", "Second")]), "Two.", &[forwarded(Some("three.eml"), &third)]);
    let first = mixed("l1", &headed(&[("Subject", "First")]), "One.", &[forwarded(Some("two.eml"), &second)]);
    let readouts = read_mail(first)?;
    assert_eq!(names(&readouts), ["", "two.eml", "two.eml/three.eml", "two.eml/three.eml/four.eml"]);
    assert_eq!(readouts.get(3), Some(&refused("two.eml/three.eml/four.eml", TOO_DEEP)));
    let subjects: Vec<&str> =
        readouts.iter().take(3).filter_map(|found| found.fields.first()).map(|field| field.value.as_str()).collect();
    assert_eq!(subjects, ["First", "Second", "Third"]);
    Ok(())
}

#[test]
fn a_damaged_word_attachment_is_refused_alone_and_the_rest_is_read() -> Tested<()> {
    let reason = convert("bad.docx", b"damaged".to_vec()).err().ok_or("a refusal")?.to_string();
    let bytes = with(&[
        attached("bad.docx", "application/octet-stream", b"damaged"),
        attached("kept.txt", "text/plain", b"Kept\n"),
    ]);
    let expected = vec![outer(&["bad.docx", "kept.txt"]), refused("bad.docx", &reason), raw("kept.txt", b"Kept\n")];
    assert_eq!(read_mail(bytes)?, expected);
    Ok(())
}

#[test]
fn a_damaged_message_attachment_is_refused_alone() -> Tested<()> {
    let bytes = with(&[
        attached("bad.msg", "application/octet-stream", b"damaged"),
        attached("kept.txt", "text/plain", b"Kept\n"),
    ]);
    let readouts = read_mail(bytes)?;
    assert_eq!(names(&readouts), ["", "bad.msg", "kept.txt"]);
    assert!(
        matches!(readouts.get(1).map(|found| &found.body), Some(Body::Refused(reason)) if reason.starts_with("is not an Outlook message that can be read"))
    );
    Ok(())
}

#[test]
fn the_same_message_by_path_gives_the_readouts_it_gives_as_bytes() -> Tested<()> {
    let bytes =
        with(&[attached("notes.txt", "text/plain", b"Attached words.\n"), forwarded(None, &inner("Inner note"))]);
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("note.eml");
    fs::write(&path, &bytes)?;
    let size = u64::try_from(bytes.len())?;
    let by_path = read_sent("note.eml", Sent::Path { path: path.to_string_lossy().into_owned(), size })?;
    assert_eq!(by_path, read_mail(bytes)?);
    assert_eq!(by_path.len(), 3);
    Ok(())
}

#[test]
fn names_that_begin_with_a_point_are_told_apart_behind_it() -> Tested<()> {
    let bytes = with(&[".profile", ".profile"].map(|name| attached(name, "application/x", b"One\n")));
    assert_eq!(read_mail(bytes)?, [outer(&[".profile", ".profile (2)"])]);
    Ok(())
}
