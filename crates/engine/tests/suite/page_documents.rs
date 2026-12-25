use std::fs;

use sift_core::page::{FOOTER_BEGIN, HEADER_END};
use sift_engine::call::Wait;
use sift_engine::reply::PagesWaiting;
use sift_testkit::reader::{PageLot, whole};

use crate::page_places::found;
use crate::rig::{Tested, read};
use crate::scans::{Scans, drawing_pdf, only, pdf_of};

const ROOM: usize = 1 << 12;
const SIDE: u32 = 200;
const BMP_HEAD: u32 = 54;
const CHECK_TERM: u32 = 0xEDB8_8320;
const RELATION: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const RELATIONS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const WORDS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const SLIDES: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const DRAWN: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const OASIS: &str = "urn:oasis:names:tc:opendocument:xmlns";

struct Held {
    name: &'static str,
    bytes: Vec<u8>,
}

fn text(name: &'static str, words: &str) -> Held {
    Held { name, bytes: words.as_bytes().to_vec() }
}

fn checked(bytes: &[u8]) -> u32 {
    let turned = |sum: u32| if sum & 1 == 1 { (sum >> 1) ^ CHECK_TERM } else { sum >> 1 };
    !bytes.iter().fold(u32::MAX, |sum, byte| (0..8).fold(sum ^ u32::from(*byte), |sum, _| turned(sum)))
}

fn stored(files: &[Held]) -> Result<Vec<u8>, std::num::TryFromIntError> {
    let (mut package, mut directory) = (Vec::new(), Vec::new());
    for Held { name, bytes } in files {
        let (length, named) = (u32::try_from(bytes.len())?, u16::try_from(name.len())?);
        let mut about = vec![20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0];
        about.extend([checked(bytes), length, length].iter().flat_map(|number| number.to_le_bytes()));
        about.extend(named.to_le_bytes());
        about.extend([0; 2]);
        directory.extend([b"PK\x01\x02\x14\0".as_slice(), &about, &[0; 10]].concat());
        directory.extend(u32::try_from(package.len())?.to_le_bytes());
        directory.extend(name.as_bytes());
        package.extend([b"PK\x03\x04".as_slice(), &about, name.as_bytes(), bytes].concat());
    }
    let (count, begins) = (u16::try_from(files.len())?, u32::try_from(package.len())?);
    let length = u32::try_from(directory.len())?;
    package.extend(directory);
    package.extend(b"PK\x05\x06\0\0\0\0");
    package.extend([count, count].iter().flat_map(|number| number.to_le_bytes()));
    package.extend([length, begins].iter().flat_map(|number| number.to_le_bytes()));
    package.extend([0; 2]);
    Ok(package)
}

fn photograph(shade: u8) -> Result<Vec<u8>, std::num::TryFromIntError> {
    let pixels: Vec<u8> = (0..SIDE.pow(2)).flat_map(|at| [if at % 7 < 3 { shade } else { u8::MAX }; 3]).collect();
    let length = u32::try_from(pixels.len())?;
    let mut picture = b"BM".to_vec();
    let head = [BMP_HEAD.saturating_add(length), 0, BMP_HEAD, 40, SIDE, SIDE, 0x0018_0001, 0, length, 0, 0, 0, 0];
    picture.extend(head.iter().flat_map(|number| number.to_le_bytes()));
    picture.extend(pixels);
    Ok(picture)
}

fn related(kind: &str, target: &str) -> String {
    let link = format!("<Relationship Id=\"rId1\" Type=\"{RELATION}/{kind}\" Target=\"{target}\"/>");
    format!("<Relationships xmlns=\"{RELATIONS}\">{link}</Relationships>")
}

fn letter() -> Result<Vec<u8>, std::num::TryFromIntError> {
    let blip = format!("<a:blip xmlns:a=\"{DRAWN}\" xmlns:r=\"{RELATION}\" r:embed=\"rId1\"/>");
    let body =
        format!("<w:p><w:r><w:t>Ferries leave at dawn.</w:t></w:r><w:r><w:drawing>{blip}</w:drawing></w:r></w:p>");
    let document = format!("<w:document xmlns:w=\"{WORDS}\"><w:body>{body}</w:body></w:document>");
    stored(&[
        text("_rels/.rels", &related("officeDocument", "word/document.xml")),
        text("word/document.xml", &document),
        text("word/_rels/document.xml.rels", &related("image", "media/image1.bmp")),
        Held { name: "word/media/image1.bmp", bytes: photograph(10)? },
    ])
}

fn deck() -> Result<Vec<u8>, std::num::TryFromIntError> {
    let named = format!("xmlns:p=\"{SLIDES}\" xmlns:a=\"{DRAWN}\" xmlns:r=\"{RELATION}\"");
    let shown = "<p:sldIdLst><p:sldId id=\"256\" r:id=\"rId1\"/></p:sldIdLst>";
    let words = "<p:sp><p:txBody><a:p><a:r><a:t>Harbor fees</a:t></a:r></a:p></p:txBody></p:sp>";
    let picture = "<p:pic><p:blipFill><a:blip r:embed=\"rId1\"/></p:blipFill></p:pic>";
    let slide = format!("<p:sld {named}><p:cSld><p:spTree>{words}{picture}</p:spTree></p:cSld></p:sld>");
    stored(&[
        text("_rels/.rels", &related("officeDocument", "ppt/presentation.xml")),
        text("ppt/presentation.xml", &format!("<p:presentation {named}>{shown}</p:presentation>")),
        text("ppt/_rels/presentation.xml.rels", &related("slide", "slides/slide1.xml")),
        text("ppt/slides/slide1.xml", &slide),
        text("ppt/slides/_rels/slide1.xml.rels", &related("image", "../media/image1.bmp")),
        Held { name: "ppt/media/image1.bmp", bytes: photograph(20)? },
    ])
}

fn quay() -> Result<Vec<u8>, std::num::TryFromIntError> {
    let named = format!(
        "xmlns:office=\"{OASIS}:office:1.0\" xmlns:text=\"{OASIS}:text:1.0\" xmlns:draw=\"{OASIS}:drawing:1.0\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\""
    );
    let picture = "<draw:frame><draw:image xlink:href=\"Pictures/quay.bmp\"/></draw:frame>";
    let words = format!("<office:text><text:p>The quay is closed.{picture}</text:p></office:text>");
    let content = format!("<office:body>{words}</office:body>");
    stored(&[
        text("mimetype", "application/vnd.oasis.opendocument.text"),
        text("content.xml", &format!("<office:document-content {named}>{content}</office:document-content>")),
        Held { name: "Pictures/quay.bmp", bytes: photograph(30)? },
    ])
}

#[test]
fn a_picture_in_a_word_a_powerpoint_and_an_open_document_file_is_read_and_found_at_its_own_address() -> Tested {
    let scans = Scans::new()?;
    let folder = scans.collection("scans", &[])?;
    for (file, bytes) in [("letter.docx", letter()?), ("deck.pptx", deck()?), ("quay.odt", quay()?)] {
        fs::write(folder.join(file), bytes)?;
    }
    scans.fake.stranger(PageLot::Read(whole("a lighthouse in fog")));
    scans.reader()?;
    let engine = scans.engine()?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    assert_eq!((synced.added, synced.failures, synced.pages), (6, 0, PagesWaiting::default()));
    let mut hits = found(&engine, "lighthouse")?;
    hits.sort();
    let expected = [
        "scans/deck.pptx#ppt/media/image1.bmp:1-1 p1 true",
        "scans/letter.docx#word/media/image1.bmp:1-1 p1 true",
        "scans/quay.odt#Pictures/quay.bmp:1-1 p1 true",
    ];
    assert_eq!(hits, expected);
    assert_eq!(found(&engine, "ferries")?, ["scans/letter.docx:1-1 p1 false"]);
    Ok(())
}

fn scanned_report() -> String {
    let page =
        |content: u32| format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {content} 0 R >>");
    let drawn = |side: u32| {
        let shapes = format!("0.2 0.4 0.8 rg 90 90 {side} 400 re f");
        format!("<< /Length {} >>\nstream\n{shapes}\nendstream", shapes.len())
    };
    pdf_of(vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>".to_owned(),
        page(6),
        page(7),
        page(8),
        drawn(100),
        drawn(200),
        drawn(300),
    ])
}

#[test]
fn a_header_and_a_footer_on_every_page_of_a_scan_are_in_its_document_once() -> Tested {
    let scans = Scans::new()?;
    let folder = scans.collection("scans", &[])?;
    fs::write(folder.join("report.pdf"), scanned_report())?;
    let page = format!("Harbor report{HEADER_END}the tide rose at noon{FOOTER_BEGIN}Quay office");
    scans.fake.stranger(PageLot::Read(whole(&page)));
    scans.reader()?;
    let engine = scans.engine_with(drawing_pdf(&scans)?)?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    assert_eq!((synced.failures, synced.pages), (0, PagesWaiting::default()));
    assert_eq!(scans.fake.asked(3).len(), 3);
    let text = read(&engine, &["scans/report.pdf"], ROOM)?.read.pop().ok_or("a document")?.text;
    let expected = "~ Harbor report\n\n~ the tide rose at noon\n\n~ Quay office\n\n~ the tide rose at noon\n\n\
                    ~ the tide rose at noon";
    assert_eq!(text, expected);
    Ok(())
}
