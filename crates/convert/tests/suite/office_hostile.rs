use sift_core::num::far;
use sift_proto::block::fits;
use sift_testkit::seeded::Seeded;

use crate::office::{Docx, Files, Tested, convert, deck, document, notes, relationships, rooted, shown, styles, word};

const ROUNDS: usize = 300;
const XML_ROUNDS: usize = 300;
const DECLARED_BYTES: u32 = 513 << 20;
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
const HOSTILE_BODY: &str = concat!(
    "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t>Harbor</w:t></w:r></w:p>",
    "<w:p><w:pPr><w:numPr><w:numId w:val=\"1\"/></w:numPr><w:pageBreakBefore/></w:pPr>",
    "<w:r><w:t>amber</w:t><w:tab/><w:br w:type=\"page\"/></w:r><w:r><w:footnoteReference w:id=\"1\"/></w:r>",
    "<w:r><mc:AlternateContent><mc:Choice Requires=\"wps\"><w:drawing><wp:anchor><wp:docPr id=\"1\" descr=\"chart\"/>",
    "<w:txbxContent><w:p><w:r><w:t>boxed</w:t></w:r></w:p></w:txbxContent></wp:anchor></w:drawing></mc:Choice>",
    "<mc:Fallback><w:pict/></mc:Fallback></mc:AlternateContent></w:r></w:p>",
    "<w:tbl><w:tr><w:trPr><w:del/></w:trPr><w:tc><w:p/></w:tc></w:tr><w:tr><w:tc><w:tcPr><w:gridSpan w:val=\"2\"/>",
    "<w:vMerge w:val=\"restart\"/></w:tcPr><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr>",
    "<w:tr><w:tc><w:tcPr><w:gridSpan w:val=\"2\"/><w:vMerge/></w:tcPr><w:tbl><w:tr><w:tc><w:p><w:r>",
    "<w:lastRenderedPageBreak/><w:t>inner</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:tc></w:tr></w:tbl>",
    "<w:p><w:pPr><w:sectPr><w:type w:val=\"nextPage\"/></w:sectPr></w:pPr><w:del><w:r><w:t>gone</w:t></w:r></w:del>",
    "<w:r><w:rPr><w:vanish/></w:rPr><w:t>hidden</w:t></w:r></w:p>",
);
const HOSTILE_STYLES: &str = concat!(
    "<w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Base\"/>",
    "<w:pPr><w:outlineLvl w:val=\"0\"/><w:numPr><w:numId w:val=\"0\"/></w:numPr></w:pPr></w:style>",
    "<w:style w:type=\"paragraph\" w:styleId=\"Base\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Heading1\"/></w:style>",
);
const HOSTILE_NOTES: &str = concat!(
    "<w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>",
    "<w:footnote w:id=\"1\"><w:p><w:r><w:footnoteRef/><w:t>noted</w:t></w:r></w:p>",
    "<w:tbl><w:tr><w:tc><w:p><w:r><w:t>noted cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:footnote>",
);
const HEADERS: [Header; 2] = [
    Header { mark: b"PK\x03\x04", size_at: 22, name_at: 30 },
    Header { mark: b"PK\x01\x02", size_at: 24, name_at: 46 },
];
const FRAGMENTS: [&str; 22] = [
    "<w:p><w:r><w:t>loose</w:t></w:r></w:p>",
    "<w:r><w:t>run</w:t></w:r>",
    "<w:t>text</w:t>",
    "<w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>",
    "<w:tc><w:tcPr><w:vMerge/><w:gridSpan w:val=\"9\"/></w:tcPr><w:p/></w:tc>",
    "<w:tr><w:trPr><w:del/></w:trPr><w:tc><w:p/></w:tc></w:tr>",
    "<w:tcPr><w:vMerge w:val=\"restart\"/></w:tcPr>",
    "<w:br w:type=\"page\"/>",
    "<w:lastRenderedPageBreak/>",
    "<w:footnoteReference w:id=\"1\"/>",
    "<w:txbxContent><w:p><w:r><w:t>box</w:t></w:r></w:p></w:txbxContent>",
    "<w:rPr><w:vanish/></w:rPr>",
    "<w:pPr><w:pStyle w:val=\"Heading1\"/><w:pageBreakBefore/><w:sectPr/></w:pPr>",
    "<w:del><w:r><w:t>gone</w:t></w:r></w:del>",
    "<mc:Fallback><w:t>fallback</w:t></mc:Fallback>",
    "<w:style w:styleId=\"Base\"><w:basedOn w:val=\"Base\"/><w:pPr><w:outlineLvl w:val=\"0\"/></w:pPr></w:style>",
    "<w:footnote w:id=\"7\"><w:p><w:r><w:t>again</w:t></w:r></w:p></w:footnote>",
    "<wp:docPr id=\"9\" descr=\"picture\"/>",
    "<w:numPr><w:numId w:val=\"0\"/></w:numPr>",
    "<w:outlineLvl w:val=\"3\"/>",
    "<w:sdt><w:sdtContent><w:p><w:r><w:t>control</w:t></w:r></w:p></w:sdtContent></w:sdt>",
    "&amp;",
];
const BREAKAGES: [&str; 5] = ["<", "\"", "&bogus;", "</w:p>", "<w:p>"];

struct Header {
    mark: &'static [u8],
    size_at: usize,
    name_at: usize,
}

fn declared_larger(mut bytes: Vec<u8>, name: &str) -> Vec<u8> {
    let size = DECLARED_BYTES.to_le_bytes();
    for header in &HEADERS {
        let begins = |at: &usize| bytes.get(*at..).is_some_and(|rest| rest.starts_with(header.mark));
        let starts: Vec<usize> = (0..bytes.len()).filter(begins).collect();
        for start in starts {
            let named =
                bytes.get(start.saturating_add(header.name_at)..).is_some_and(|rest| rest.starts_with(name.as_bytes()));
            let field = start.saturating_add(header.size_at);
            if let Some(slot) = bytes.get_mut(field..field.saturating_add(size.len())).filter(|_| named) {
                slot.copy_from_slice(&size);
            }
        }
    }
    bytes
}

#[test]
fn an_unpacked_entry_beyond_the_limit_is_refused() -> Tested<()> {
    let bytes = declared_larger(word("<w:p><w:r><w:t>amber</w:t></w:r></w:p>")?, "word/document.xml");
    let refusal = convert("bomb.docx", bytes).err().ok_or("a refusal")?;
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
        .with("_rels/.rels", &rooted("ppt/presentation.xml"))
        .with("ppt/presentation.xml", &presentation)
        .with("ppt/_rels/presentation.xml.rels", &rels)
        .zipped()?;
    let refusal = convert("outside.pptx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("outside"), "{refusal}");
    Ok(())
}

#[test]
fn a_part_named_twice_is_refused() -> Tested<()> {
    let presentation = format!(
        "{PRESENTATION_OPEN}<p:sldIdLst><p:sldId id=\"256\" r:id=\"rId2\"/>\
         <p:sldId id=\"257\" r:id=\"rId3\"/></p:sldIdLst></p:presentation>"
    );
    let rels = relationships(&format!(
        "<Relationship Id=\"rId2\" Type=\"{RELATION_SLIDE}\" Target=\"slides/slide1.xml\"/>\
         <Relationship Id=\"rId3\" Type=\"{RELATION_SLIDE}\" Target=\"slides/slide1.xml\"/>"
    ));
    let bytes = Files::new()
        .with("_rels/.rels", &rooted("ppt/presentation.xml"))
        .with("ppt/presentation.xml", &presentation)
        .with("ppt/_rels/presentation.xml.rels", &rels)
        .with("ppt/slides/slide1.xml", SLIDE_EMPTY)
        .zipped()?;
    let refusal = convert("cycle.pptx", bytes).err().ok_or("a refusal")?;
    assert_eq!(refusal.to_string(), "the deck uses the part `ppt/slides/slide1.xml` twice");
    Ok(())
}

#[test]
fn xml_entities_and_doctypes_are_refused() -> Tested<()> {
    let doctype = "<?xml version=\"1.0\"?><!DOCTYPE w:document [<!ENTITY bomb \"&bomb;&bomb;\">]>\
         <w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
         <w:body><w:p><w:r><w:t>&bomb;</w:t></w:r></w:p></w:body></w:document>";
    let refusal = convert("entity.docx", Docx::at("word/document.xml", doctype).zipped()?).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("document type"), "{refusal}");
    let unknown = "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
                   <w:body><w:p><w:r><w:t>&secret;</w:t></w:r></w:p></w:body></w:document>";
    let refused = convert("entity.docx", Docx::at("word/document.xml", unknown).zipped()?).err().ok_or("a refusal")?;
    assert!(refused.to_string().contains("entity"), "{refused}");
    Ok(())
}

fn index(random: &mut Seeded, length: usize) -> usize {
    far(random.below(u64::try_from(length).unwrap_or(u64::MAX).saturating_add(1)))
}

fn mutated(random: &mut Seeded, base: &[u8]) -> Vec<u8> {
    let mut bytes = base.to_vec();
    let position = index(random, bytes.len().saturating_sub(1));
    let change = u8::try_from(random.below(255)).unwrap_or(0);
    if let Some(byte) = bytes.get_mut(position) {
        *byte ^= change;
    }
    bytes
}

fn mangled(random: &mut Seeded, xml: &str) -> String {
    let mut text = xml.to_owned();
    for _ in 0..=random.below(3) {
        text = if random.below(4) == 0 { broken(random, &text) } else { grafted(random, &text) };
    }
    text
}

fn grafted(random: &mut Seeded, text: &str) -> String {
    let tags: Vec<usize> = text.match_indices('<').map(|found| found.0).skip(1).collect();
    let at = tags.get(index(random, tags.len().saturating_sub(1))).copied().unwrap_or_default();
    let fragment = FRAGMENTS.get(index(random, FRAGMENTS.len().saturating_sub(1))).copied().unwrap_or_default();
    format!("{}{fragment}{}", text.get(..at).unwrap_or_default(), text.get(at..).unwrap_or_default())
}

fn broken(random: &mut Seeded, text: &str) -> String {
    let start = index(random, text.len());
    let end = start.saturating_add(index(random, 40)).min(text.len());
    let head = text.get(..start).unwrap_or_default();
    let tail = text.get(end..).unwrap_or_default();
    let span = text.get(start..end).unwrap_or_default();
    let breakage = BREAKAGES.get(index(random, BREAKAGES.len().saturating_sub(1))).copied().unwrap_or_default();
    match random.below(3) {
        0 => format!("{head}{breakage}{span}{tail}"),
        1 => format!("{head}{tail}"),
        _ => format!("{head}{span}{span}{tail}"),
    }
}

fn hostile_word(random: &mut Seeded) -> Tested<Vec<u8>> {
    let mut parts = [document(HOSTILE_BODY), styles(HOSTILE_STYLES), notes("footnote", HOSTILE_NOTES)];
    if let Some(part) = parts.get_mut(index(random, 2)) {
        *part = mangled(random, part);
    }
    let [body, table, footnotes] = parts;
    Docx::at("word/document.xml", &body)
        .linked("styles", "styles.xml", &table)
        .linked("footnotes", "footnotes.xml", &footnotes)
        .zipped()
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
    for round in 0..ROUNDS.saturating_add(XML_ROUNDS) {
        let bytes = match round.checked_rem(5) {
            Some(0) => mutated(&mut random, &valid_word),
            Some(1) => mutated(&mut random, &valid_deck),
            Some(2) => {
                let length = index(&mut random, 128);
                random.bytes(length)
            }
            Some(3) => {
                let mut cut = valid_word.clone();
                cut.truncate(index(&mut random, cut.len()));
                cut
            }
            _ => hostile_word(&mut random)?,
        };
        let name = if round.checked_rem(5) == Some(1) { "hostile.pptx" } else { "hostile.docx" };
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
