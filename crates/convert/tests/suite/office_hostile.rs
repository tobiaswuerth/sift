use sift_proto::block::fits;
use sift_testkit::seeded::Seeded;

use crate::office::{Files, Tested, convert, deck, shown, word};

const ROUNDS: usize = 300;
const BOMB_BYTES: usize = 33 << 20;
const RELATION_SLIDE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
const PRESENTATION_OPEN: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
    "<p:presentation xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" ",
    "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">",
);
const SLIDE_EMPTY: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
    "<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">",
    "<p:cSld><p:spTree/></p:cSld></p:sld>",
);

fn relationships(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships \
         xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{body}</Relationships>"
    )
}

#[test]
fn an_unpacked_entry_beyond_the_limit_is_refused() -> Tested<()> {
    let huge = "a".repeat(BOMB_BYTES);
    let body = format!("<w:p><w:r><w:t>{huge}</w:t></w:r></w:p>");
    let refusal = convert("bomb.docx", word(&body)?).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("larger than"), "{refusal}");
    Ok(())
}

#[test]
fn an_entry_outside_the_archive_is_refused() -> Tested<()> {
    let bytes = Files::new().with("../outside.xml", "<x/>").with("word/document.xml", "<w:document/>").zipped()?;
    let refusal = convert("outside.docx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("outside"), "{refusal}");
    Ok(())
}

#[test]
fn a_reference_outside_the_archive_is_refused() -> Tested<()> {
    let presentation =
        format!("{PRESENTATION_OPEN}<p:sldIdLst><p:sldId id=\"256\" r:id=\"rId2\"/></p:sldIdLst></p:presentation>");
    let rels = relationships(&format!(
        "<Relationship Id=\"rId2\" Type=\"{RELATION_SLIDE}\" Target=\"../../../outside.xml\"/>"
    ));
    let bytes = Files::new()
        .with("ppt/presentation.xml", &presentation)
        .with("ppt/_rels/presentation.xml.rels", &rels)
        .zipped()?;
    let refusal = convert("outside.pptx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("outside"), "{refusal}");
    Ok(())
}

#[test]
fn a_cycle_of_references_is_refused() -> Tested<()> {
    let presentation = format!(
        "{PRESENTATION_OPEN}<p:sldIdLst><p:sldId id=\"256\" r:id=\"rId2\"/>\
         <p:sldId id=\"257\" r:id=\"rId3\"/></p:sldIdLst></p:presentation>"
    );
    let rels = relationships(&format!(
        "<Relationship Id=\"rId2\" Type=\"{RELATION_SLIDE}\" Target=\"slides/slide1.xml\"/>\
         <Relationship Id=\"rId3\" Type=\"{RELATION_SLIDE}\" Target=\"slides/slide1.xml\"/>"
    ));
    let bytes = Files::new()
        .with("ppt/presentation.xml", &presentation)
        .with("ppt/_rels/presentation.xml.rels", &rels)
        .with("ppt/slides/slide1.xml", SLIDE_EMPTY)
        .zipped()?;
    let refusal = convert("cycle.pptx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("cycle"), "{refusal}");
    Ok(())
}

#[test]
fn xml_entities_and_doctypes_are_refused() -> Tested<()> {
    let doctype = "<?xml version=\"1.0\"?><!DOCTYPE w:document [<!ENTITY bomb \"&bomb;&bomb;\">]>\
         <w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
         <w:body><w:p><w:r><w:t>&bomb;</w:t></w:r></w:p></w:body></w:document>";
    let bytes = Files::new().with("word/document.xml", doctype).zipped()?;
    let refusal = convert("entity.docx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("document type"), "{refusal}");
    let unknown = "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
                   <w:body><w:p><w:r><w:t>&secret;</w:t></w:r></w:p></w:body></w:document>";
    let other = Files::new().with("word/document.xml", unknown).zipped()?;
    let refused = convert("entity.docx", other).err().ok_or("a refusal")?;
    assert!(refused.to_string().contains("entity"), "{refused}");
    Ok(())
}

fn mutated(random: &mut Seeded, base: &[u8]) -> Vec<u8> {
    let mut bytes = base.to_vec();
    if bytes.is_empty() {
        return bytes;
    }
    let position = usize::try_from(random.below(u64::try_from(bytes.len()).unwrap_or(1))).unwrap_or(0);
    let change = u8::try_from(random.below(255)).unwrap_or(0);
    if let Some(byte) = bytes.get_mut(position) {
        *byte ^= change;
    }
    bytes
}

#[test]
fn hostile_office_archives_are_read_or_refused() -> Tested<()> {
    let valid_word = word("<w:p><w:r><w:t>amber</w:t></w:r></w:p>")?;
    let picture = concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Body\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"body\"/></p:nvPr></p:nvSpPr>",
        "<p:txBody><a:p><a:r><a:t>amber</a:t></a:r></a:p></p:txBody></p:sp>",
    );
    let valid_deck = deck(&[shown(picture)])?;
    let mut random = Seeded::new(0x51f7_0217);
    let mut violations = Vec::new();
    for round in 0..ROUNDS {
        let bytes = match round.checked_rem(4) {
            Some(0) => mutated(&mut random, &valid_word),
            Some(1) => mutated(&mut random, &valid_deck),
            Some(2) => {
                let length = usize::try_from(random.below(128)).unwrap_or(0);
                random.bytes(length)
            }
            _ => {
                let mut cut = valid_word.clone();
                let length = usize::try_from(random.below(u64::try_from(cut.len()).unwrap_or(1))).unwrap_or(0);
                cut.truncate(length);
                cut
            }
        };
        let name = if round.checked_rem(2) == Some(0) { "hostile.docx" } else { "hostile.pptx" };
        let sound = match convert(name, bytes) {
            Ok(blocks) => fits(&blocks),
            Err(reason) => !reason.to_string().is_empty(),
        };
        if !sound {
            violations.push(round);
        }
    }
    assert_eq!(violations, Vec::<usize>::new());
    Ok(())
}
