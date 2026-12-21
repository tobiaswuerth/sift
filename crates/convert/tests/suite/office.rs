use std::error::Error;
use std::io::{Cursor, Write};

use sift_convert::serve;
use sift_proto::block::Piece;
use sift_proto::message::{Message, Ticket};
use sift_proto::stream::{receive, send};

pub(crate) type Tested<T> = Result<T, Box<dyn Error + Send + Sync>>;

const WORD_OPEN: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
    "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" ",
    "xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\">",
    "<w:body>",
);
const WORD_CLOSE: &str = "</w:body></w:document>";
pub(crate) const SLIDE_OPEN: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
    "<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" ",
    "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
    "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"",
);
pub(crate) const NOTES_OPEN: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
    "<p:notes xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" ",
    "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"",
);
pub(crate) const SLIDE_RELATION: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
pub(crate) const NOTES_RELATION: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide";

struct Entry {
    name: String,
    body: Vec<u8>,
}

pub(crate) struct Files {
    entries: Vec<Entry>,
}

impl Files {
    pub(crate) const fn new() -> Self {
        Self { entries: Vec::new() }
    }

    pub(crate) fn with(mut self, name: &str, body: &str) -> Self {
        self.entries.push(Entry { name: name.to_owned(), body: body.as_bytes().to_vec() });
        self
    }

    pub(crate) fn zipped(self) -> Tested<Vec<u8>> {
        let mut cursor = Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for entry in self.entries {
            writer.start_file(entry.name, options)?;
            writer.write_all(&entry.body)?;
        }
        writer.finish()?;
        Ok(cursor.into_inner())
    }
}

pub(crate) fn document(body: &str) -> String {
    format!("{WORD_OPEN}{body}{WORD_CLOSE}")
}

pub(crate) fn word(body: &str) -> Tested<Vec<u8>> {
    Files::new().with("word/document.xml", &document(body)).zipped()
}

pub(crate) struct Slide<'a> {
    pub(crate) body: &'a str,
    pub(crate) notes: Option<&'a str>,
    pub(crate) hidden: bool,
}

pub(crate) const fn shown(body: &str) -> Slide<'_> {
    Slide { body, notes: None, hidden: false }
}

pub(crate) const fn noted<'a>(body: &'a str, notes: &'a str) -> Slide<'a> {
    Slide { body, notes: Some(notes), hidden: false }
}

pub(crate) fn slide_xml(slide: &Slide<'_>) -> String {
    let hide = if slide.hidden { " show=\"0\"" } else { "" };
    format!("{SLIDE_OPEN}{hide}><p:cSld><p:spTree>{}</p:spTree></p:cSld></p:sld>", slide.body)
}

pub(crate) fn notes_xml(body: &str) -> String {
    format!("{NOTES_OPEN}><p:cSld><p:spTree>{body}</p:spTree></p:cSld></p:notes>")
}

pub(crate) fn presentation_xml(count: usize) -> String {
    let mut ids = String::new();
    for number in 1..=count {
        let id = number.saturating_add(255);
        ids = format!("{ids}<p:sldId id=\"{id}\" r:id=\"rId{number}\"/>");
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <p:presentation xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
         <p:sldIdLst>{ids}</p:sldIdLst></p:presentation>"
    )
}

pub(crate) fn presentation_rels(count: usize) -> String {
    let mut rels = String::new();
    for number in 1..=count {
        rels = format!(
            "{rels}<Relationship Id=\"rId{number}\" Type=\"{SLIDE_RELATION}\" Target=\"slides/slide{number}.xml\"/>"
        );
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}</Relationships>"
    )
}

pub(crate) fn slide_rels(number: usize) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{NOTES_RELATION}\" Target=\"../notesSlides/notesSlide{number}.xml\"/>\
         </Relationships>"
    )
}

pub(crate) fn deck(slides: &[Slide<'_>]) -> Tested<Vec<u8>> {
    let mut files = Files::new()
        .with("ppt/presentation.xml", &presentation_xml(slides.len()))
        .with("ppt/_rels/presentation.xml.rels", &presentation_rels(slides.len()));
    for (number, slide) in (1_usize..).zip(slides) {
        files = files.with(&format!("ppt/slides/slide{number}.xml"), &slide_xml(slide));
        if let Some(notes) = slide.notes {
            files = files
                .with(&format!("ppt/slides/_rels/slide{number}.xml.rels"), &slide_rels(number))
                .with(&format!("ppt/notesSlides/notesSlide{number}.xml"), &notes_xml(notes));
        }
    }
    files.zipped()
}

pub(crate) fn convert(name: &str, bytes: Vec<u8>) -> Tested<Vec<Piece>> {
    let request =
        Message::Convert { call: Ticket { id: 1, urgent: false, budget_ms: 0 }, name: name.to_owned(), bytes };
    let mut wire = Vec::new();
    send(&mut wire, &request)?;
    let mut from = Cursor::new(wire);
    let mut to = Vec::new();
    serve(&mut from, &mut to)?;
    let mut answers = Cursor::new(to);
    match receive(&mut answers)? {
        Some(Message::Blocks { blocks, .. }) => Ok(blocks),
        Some(Message::Failed { reason, .. }) => Err(reason.into()),
        other => Err(format!("an unexpected answer: {other:?}").into()),
    }
}
