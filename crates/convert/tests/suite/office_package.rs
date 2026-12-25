use std::fmt::Write as _;

use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{Files, SLIDE_RELATION, Tested, convert, presentation_xml, rooted, shown, slide_xml};
use crate::powerpoint::SECOND;

const STRICT_DECK: &str = "http://purl.oclc.org/ooxml/presentationml/main";
const STRICT_DRAWING: &str = "http://purl.oclc.org/ooxml/drawingml/main";
const STRICT_LINK: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";

fn seen() -> Vec<Piece> {
    let place = Some(Place::Slide(1));
    vec![Piece { kind: Kind::Paragraph, text: "Second slide paragraph".to_owned(), place, marked: false }]
}

fn relationships(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{body}</Relationships>"
    )
}

fn slide_relation(target: &str) -> String {
    format!("<Relationship Id=\"rId1\" Type=\"{SLIDE_RELATION}\" Target=\"{target}\"/>")
}

fn deck_with_rels(body: &str) -> Tested<Vec<u8>> {
    Files::new()
        .with("_rels/.rels", &rooted("ppt/presentation.xml"))
        .with("ppt/presentation.xml", &presentation_xml(1))
        .with("ppt/_rels/presentation.xml.rels", &relationships(body))
        .with("ppt/slides/slide1.xml", &slide_xml(&shown(SECOND)))
        .zipped()
}

fn deck_listing(ids: &str) -> Tested<Vec<u8>> {
    let presentation = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><p:presentation \
         xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
         <p:sldIdLst>{ids}</p:sldIdLst></p:presentation>"
    );
    Files::new()
        .with("_rels/.rels", &rooted("ppt/presentation.xml"))
        .with("ppt/presentation.xml", &presentation)
        .zipped()
}

fn refusal(bytes: Vec<u8>) -> Tested<String> {
    Ok(convert("talk.pptx", bytes).err().ok_or("a refusal")?.to_string())
}

#[test]
fn a_file_that_does_not_name_its_main_part_is_refused() -> Tested<()> {
    let bytes = Files::new().with("ppt/presentation.xml", &presentation_xml(1)).zipped()?;
    assert_eq!(refusal(bytes)?, "the office file does not name its main part");
    Ok(())
}

#[test]
fn the_main_part_is_found_where_the_package_names_it() -> Tested<()> {
    let bytes = Files::new()
        .with("_rels/.rels", &rooted("/deck/main.xml"))
        .with("deck/main.xml", &presentation_xml(1))
        .with("deck/_rels/main.xml.rels", &relationships(&slide_relation("pages/one.xml")))
        .with("deck/pages/one.xml", &slide_xml(&shown(SECOND)))
        .zipped()?;
    assert_eq!(convert("talk.pptx", bytes)?, seen());
    Ok(())
}

#[test]
fn a_part_is_found_whatever_the_case_of_its_name() -> Tested<()> {
    let bytes = Files::new()
        .with("_rels/.rels", &rooted("ppt/presentation.xml"))
        .with("PPT/Presentation.xml", &presentation_xml(1))
        .with("ppt/_rels/presentation.xml.rels", &relationships(&slide_relation("slides/slide1.xml")))
        .with("ppt/slides/Slide1.XML", &slide_xml(&shown(SECOND)))
        .zipped()?;
    assert_eq!(convert("talk.pptx", bytes)?, seen());
    Ok(())
}

#[test]
fn two_parts_that_differ_only_in_case_are_refused() -> Tested<()> {
    let bytes = Files::new()
        .with("_rels/.rels", &rooted("ppt/presentation.xml"))
        .with("ppt/presentation.xml", &presentation_xml(1))
        .with("ppt/Presentation.xml", &presentation_xml(1))
        .zipped()?;
    assert_eq!(refusal(bytes)?, "the archive names one entry twice");
    Ok(())
}

#[test]
fn elements_are_known_by_their_namespace_not_their_prefix() -> Tested<()> {
    let presentation = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><deck:presentation \
         xmlns:deck=\"http://schemas.openxmlformats.org/presentationml/2006/main\" \
         xmlns:link=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
         <deck:sldIdLst><deck:sldId id=\"256\" link:id=\"rId1\"/></deck:sldIdLst></deck:presentation>";
    let slide = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><sld \
         xmlns=\"http://schemas.openxmlformats.org/presentationml/2006/main\" \
         xmlns:d=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><cSld><spTree><sp><txBody>\
         <d:p><d:r><d:t>Second slide paragraph</d:t></d:r></d:p></txBody></sp></spTree></cSld></sld>";
    let rels = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <pkg:Relationships xmlns:pkg=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <pkg:Relationship Id=\"rId1\" Type=\"{SLIDE_RELATION}\" Target=\"slides/slide1.xml\"/></pkg:Relationships>"
    );
    let bytes = Files::new()
        .with("_rels/.rels", &rooted("ppt/presentation.xml"))
        .with("ppt/presentation.xml", presentation)
        .with("ppt/_rels/presentation.xml.rels", &rels)
        .with("ppt/slides/slide1.xml", slide)
        .zipped()?;
    assert_eq!(convert("talk.pptx", bytes)?, seen());
    Ok(())
}

#[test]
fn a_file_in_the_strict_namespaces_is_read() -> Tested<()> {
    let presentation = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><p:presentation xmlns:p=\"{STRICT_DECK}\" \
         xmlns:r=\"{STRICT_LINK}\"><p:sldIdLst><p:sldId id=\"256\" r:id=\"rId1\"/></p:sldIdLst></p:presentation>"
    );
    let slide = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><p:sld xmlns:p=\"{STRICT_DECK}\" xmlns:a=\"{STRICT_DRAWING}\">\
         <p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>Second slide paragraph</a:t></a:r></a:p></p:txBody>\
         </p:sp></p:spTree></p:cSld></p:sld>"
    );
    let strict = "http://purl.oclc.org/ooxml/officeDocument/relationships/slide";
    let rels = relationships(&format!("<Relationship Id=\"rId1\" Type=\"{strict}\" Target=\"slides/slide1.xml\"/>"));
    let root = relationships(
        "<Relationship Id=\"rId1\" Type=\"http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument\" \
         Target=\"ppt/presentation.xml\"/>",
    );
    let bytes = Files::new()
        .with("_rels/.rels", &root)
        .with("ppt/presentation.xml", &presentation)
        .with("ppt/_rels/presentation.xml.rels", &rels)
        .with("ppt/slides/slide1.xml", &slide)
        .zipped()?;
    assert_eq!(convert("talk.pptx", bytes)?, seen());
    Ok(())
}

#[test]
fn a_slide_without_a_reference_is_refused() -> Tested<()> {
    assert_eq!(refusal(deck_listing("<p:sldId id=\"256\"/>")?)?, "the deck lists a slide without a reference");
    Ok(())
}

#[test]
fn a_slide_the_file_does_not_hold_is_refused() -> Tested<()> {
    let listed = refusal(deck_listing("<p:sldId id=\"256\" r:id=\"rId7\"/>")?)?;
    assert_eq!(listed, "the deck lists the slide `rId7`, which the file does not hold");
    let named = refusal(deck_with_rels(&slide_relation("slides/slide9.xml"))?)?;
    assert_eq!(named, "the office file names `ppt/slides/slide9.xml`, which it does not hold");
    Ok(())
}

#[test]
fn a_deck_with_too_many_slides_is_refused() -> Tested<()> {
    let ids = "<p:sldId id=\"256\" r:id=\"rId1\"/>".repeat(4097);
    assert_eq!(refusal(deck_listing(&ids)?)?, "the deck holds more than 4096 slides");
    Ok(())
}

#[test]
fn relationships_of_other_kinds_incomplete_ones_and_those_leading_outside_are_passed_over() -> Tested<()> {
    let theme = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme";
    let body = format!(
        "<Relationship Id=\"rId0\" Type=\"{theme}\" Target=\"theme/theme1.xml\"/>\
         <Relationship Id=\"rId1\" Type=\"{SLIDE_RELATION}\" Target=\"slides/slide1.xml\"/>\
         <Relationship Id=\"\" Type=\"{SLIDE_RELATION}\" Target=\"slides/slide1.xml\"/>\
         <Relationship Id=\"rId3\" Type=\"{SLIDE_RELATION}\" Target=\"\"/>\
         <Relationship Id=\"rId4\" Target=\"slides/other.xml\"/>\
         <Relationship Id=\"rId5\" Type=\"{SLIDE_RELATION}\" Target=\"https://deck.example/a:b\" TargetMode=\"External\"/>\
         <Other Id=\"rId1\" Type=\"{SLIDE_RELATION}\" Target=\"slides/slide1.xml\"/>"
    );
    assert_eq!(convert("talk.pptx", deck_with_rels(&body)?)?, seen());
    Ok(())
}

#[test]
fn relationships_with_too_many_entries_are_refused() -> Tested<()> {
    let mut body = String::new();
    for index in 0..=65_536 {
        write!(&mut body, "<Relationship Id=\"r{index}\" Type=\"{SLIDE_RELATION}\" Target=\"s/{index}.xml\"/>")?;
    }
    assert_eq!(refusal(deck_with_rels(&body)?)?, "the file names more references than the converter reads");
    let mut most = slide_relation("slides/slide1.xml");
    for index in 2..=65_536 {
        write!(&mut most, "<Relationship Id=\"r{index}\" Target=\"s.xml\"/>")?;
    }
    assert_eq!(convert("talk.pptx", deck_with_rels(&most)?)?, seen());
    Ok(())
}

#[test]
fn relationships_with_duplicate_ids_are_refused() -> Tested<()> {
    let body = format!("{}{}", slide_relation("slides/slide1.xml"), slide_relation("slides/slide2.xml"));
    assert_eq!(refusal(deck_with_rels(&body)?)?, "the file names the reference `rId1` twice");
    Ok(())
}

#[test]
fn references_outside_or_above_the_archive_are_refused() -> Tested<()> {
    let long = format!("slides/{}.xml", "a".repeat(512));
    for target in ["../../outside.xml", "..", "/..", "slides\\slide1.xml", "c:slide1.xml", long.as_str()] {
        let refused = refusal(deck_with_rels(&slide_relation(target))?)?;
        assert_eq!(refused, format!("the file references `{target}` outside its archive"));
    }
    Ok(())
}

#[test]
fn an_odd_reference_that_nothing_asks_for_costs_nothing() -> Tested<()> {
    for target in ["mailto:mara@example.org", "..\\custom\\item1.xml", "../../../outside.xml"] {
        let odd = format!("<Relationship Id=\"odd\" Type=\"http://example.org/other\" Target=\"{target}\"/>");
        let body = format!("{}{odd}", slide_relation("slides/slide1.xml"));
        assert_eq!(
            convert("talk.pptx", deck_with_rels(&body)?)?,
            convert("talk.pptx", deck_with_rels(&slide_relation("slides/slide1.xml"))?)?,
            "{target}"
        );
    }
    Ok(())
}

#[test]
fn references_from_the_root_and_with_empty_and_dot_components_resolve() -> Tested<()> {
    for target in ["./slides//slide1.xml", "/ppt/slides/slide1.xml", "../ppt/slides/./slide1.xml"] {
        assert_eq!(convert("talk.pptx", deck_with_rels(&slide_relation(target))?)?, seen(), "{target}");
    }
    Ok(())
}
