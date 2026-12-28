use sift_core::fields::FieldValue;
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::converting::Sent;
use sift_proto::readout::{Body, Readout};

use crate::office::{Tested, joined};
use crate::pdf_kit::{
    Pdf, assembled, content, page_dictionary, paragraph_blocks, read_pdf, read_via, real_library, stream,
};

const NAMED_PAGES: usize = 10;

fn holed(lost: &[usize], count: usize) -> Vec<u8> {
    let first = 6_usize;
    let kid = |index: usize| if lost.contains(&index.saturating_add(1)) { 5 } else { first.saturating_add(index) };
    let kids = joined(0..count, |index| format!("{} 0 R ", kid(index)));
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{kids}] /Count {count} >>").into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        stream("", &content(&["Harbor lights".to_owned()])),
        b"null".to_vec(),
    ];
    objects.extend((0..count).map(|_| page_dictionary(Some(4)).into_bytes()));
    assembled(&objects, "")
}

fn one(bytes: Vec<u8>) -> Tested<Readout> {
    Ok(read_pdf("plan.pdf", Sent::Bytes(bytes))?.into_iter().next().ok_or("a document")?)
}

fn value<'a>(fields: &'a [FieldValue], name: &str) -> Option<&'a str> {
    fields.iter().find(|field| field.name == name).map(|field| field.value.as_str())
}

fn texts(readout: &Readout) -> Vec<&str> {
    let Body::Blocks(pieces) = &readout.body else { return Vec::new() };
    pieces.iter().map(|piece| piece.text.as_str()).collect()
}

#[test]
fn a_page_that_cannot_be_loaded_is_named_beside_the_pages_that_are_read() -> Tested<()> {
    let read = one(holed(&[2], 3))?;
    let note = "1 of the 3 pages of this file cannot be loaded (page 2: the PDF library gives no reason): open the file in a PDF viewer to read it whole";
    assert_eq!(texts(&read), [note, "Harbor lights", "Harbor lights"]);
    let named = ["pages", "pages_without_text", "pages_unread", "unread_cause"].map(|name| value(&read.fields, name));
    assert_eq!(named, [Some("3"), Some("0"), Some("1"), Some("the PDF library gives no reason")]);
    let Body::Blocks(pieces) = &read.body else { return Err("a body of blocks".into()) };
    let places: Vec<Option<Place>> = pieces.iter().map(|piece| piece.place.clone()).collect();
    assert_eq!(places, [None, Some(Place::Page(1)), Some(Place::Page(3))]);
    Ok(())
}

#[test]
fn of_many_pages_that_cannot_be_loaded_the_first_are_named_and_all_are_counted() -> Tested<()> {
    let lost: Vec<usize> = (2..=13).collect();
    let read = one(holed(&lost, 14))?;
    let first = joined(2..2_usize.saturating_add(NAMED_PAGES), |page| format!("{page}, "));
    let note = format!(
        "12 of the 14 pages of this file cannot be loaded (page {first}…: the PDF library gives no reason): open the file in a PDF viewer to read it \
         whole"
    );
    assert_eq!(texts(&read).first().copied(), Some(note.as_str()));
    let ten: Vec<usize> = (2..2_usize.saturating_add(NAMED_PAGES)).collect();
    let all = one(holed(&ten, 12))?;
    let told = texts(&all).first().map(|said| said.contains("(page 2, 3, 4, 5, 6, 7, 8, 9, 10, 11: the PDF library"));
    assert_eq!(told, Some(true));
    Ok(())
}

#[test]
fn a_file_all_of_whose_pages_can_be_loaded_says_nothing_of_unread_pages() -> Tested<()> {
    let read = one(Pdf::new().page(&["Harbor lights"]).blank(1).bytes())?;
    assert_eq!(["pages_unread", "unread_cause"].map(|name| value(&read.fields, name)), [None, None]);
    assert_eq!(read.body, Body::Blocks(paragraph_blocks(&["Harbor lights"])));
    assert_eq!(texts(&read).first().map(|_| Kind::Paragraph), Some(Kind::Paragraph));
    Ok(())
}

#[test]
fn a_file_none_of_whose_pages_can_be_loaded_is_refused() -> Tested<()> {
    let said = read_pdf("plan.pdf", Sent::Bytes(holed(&[1, 2], 2))).err().ok_or("a refusal")?.to_string();
    assert_eq!(
        said,
        "is not a PDF that can be read: none of its 2 pages can be loaded (the PDF library gives no reason)"
    );
    Ok(())
}

#[test]
fn two_libraries_of_one_process_both_read() -> Tested<()> {
    let bytes = || Sent::Bytes(Pdf::new().page(&["Harbor lights"]).bytes());
    let (mut first, mut second) = (real_library(), real_library());
    let one = read_via(&mut first, "a.pdf", bytes())?;
    let two = read_via(&mut second, "a.pdf", bytes())?;
    drop(first);
    let three = read_via(&mut second, "a.pdf", bytes())?;
    let four = read_via(&mut real_library(), "a.pdf", bytes())?;
    assert_eq!([&two, &three, &four], [&one, &one, &one]);
    Ok(())
}
