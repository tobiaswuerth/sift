use std::fmt::Write as _;

use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{Files, SLIDE_RELATION, Tested, convert, presentation_xml, shown, slide_xml};
use crate::office_powerpoint::SECOND;

fn at(slide: u32, kind: Kind, text: &str) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(Place::Slide(slide)), marked: false }
}

fn relationships(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{body}</Relationships>"
    )
}

fn deck_with_rels(body: &str) -> Tested<Vec<u8>> {
    Files::new()
        .with("ppt/presentation.xml", &presentation_xml(1))
        .with("ppt/_rels/presentation.xml.rels", &relationships(body))
        .with("ppt/slides/slide1.xml", &slide_xml(&shown(SECOND)))
        .zipped()
}

#[test]
fn a_slide_without_a_reference_is_refused() -> Tested<()> {
    let presentation = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><p:presentation \
         xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">\
         <p:sldIdLst><p:sldId id=\"256\"/></p:sldIdLst></p:presentation>";
    let bytes = Files::new().with("ppt/presentation.xml", presentation).zipped()?;
    let refusal = convert("talk.pptx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("without a reference"), "{refusal}");
    Ok(())
}

#[test]
fn a_deck_with_too_many_slides_is_refused() -> Tested<()> {
    let ids = "<p:sldId id=\"256\" r:id=\"rId1\"/>".repeat(4097);
    let presentation = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><p:presentation \
         xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
         <p:sldIdLst>{ids}</p:sldIdLst></p:presentation>"
    );
    let bytes = Files::new().with("ppt/presentation.xml", &presentation).zipped()?;
    let refusal = convert("talk.pptx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("more than 4096 slides"), "{refusal}");
    Ok(())
}

#[test]
fn relationships_ignore_other_types_and_incomplete_entries() -> Tested<()> {
    let body = format!(
        "<Relationship Id=\"rId0\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"theme/theme1.xml\"/>\
         <Relationship Id=\"rId1\" Type=\"{SLIDE_RELATION}\" Target=\"slides/slide1.xml\"/>\
         <Relationship Id=\"\" Type=\"{SLIDE_RELATION}\" Target=\"slides/slide1.xml\"/>\
         <Relationship Id=\"rId3\" Type=\"{SLIDE_RELATION}\" Target=\"\"/>\
         <Relationship Id=\"rId4\" Target=\"slides/other.xml\"/>"
    );
    let blocks = convert("talk.pptx", deck_with_rels(&body)?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "Second slide paragraph")]);
    Ok(())
}

#[test]
fn relationships_with_too_many_entries_are_refused() -> Tested<()> {
    let mut body = String::new();
    for index in 0..4097 {
        write!(
            &mut body,
            "<Relationship Id=\"rId{index}\" Type=\"{SLIDE_RELATION}\" Target=\"slides/slide{index}.xml\"/>"
        )?;
    }
    let refusal = convert("talk.pptx", deck_with_rels(&body)?).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("more references"), "{refusal}");
    Ok(())
}

#[test]
fn relationships_with_duplicate_ids_are_refused() -> Tested<()> {
    let body = format!(
        "<Relationship Id=\"rId1\" Type=\"{SLIDE_RELATION}\" Target=\"slides/slide1.xml\"/>\
         <Relationship Id=\"rId1\" Type=\"{SLIDE_RELATION}\" Target=\"slides/slide2.xml\"/>"
    );
    let refusal = convert("talk.pptx", deck_with_rels(&body)?).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("twice"), "{refusal}");
    Ok(())
}

#[test]
fn references_outside_or_above_the_archive_are_refused() -> Tested<()> {
    for target in ["/outside.xml", ".."] {
        let body = format!("<Relationship Id=\"rId1\" Type=\"{SLIDE_RELATION}\" Target=\"{target}\"/>");
        let refusal = convert("talk.pptx", deck_with_rels(&body)?).err().ok_or("a refusal")?;
        assert!(refusal.to_string().contains("outside"), "{target}: {refusal}");
    }
    Ok(())
}

#[test]
fn references_with_empty_and_dot_components_resolve() -> Tested<()> {
    let body = format!("<Relationship Id=\"rId1\" Type=\"{SLIDE_RELATION}\" Target=\"./slides//slide1.xml\"/>");
    let blocks = convert("talk.pptx", deck_with_rels(&body)?)?;
    assert_eq!(blocks, vec![at(1, Kind::Paragraph, "Second slide paragraph")]);
    Ok(())
}
