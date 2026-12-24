use std::error::Error;
use std::io::{Cursor, Write};

use sift_convert::{Unfolding, finish, serve};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::inside::ReadTerms;
use sift_proto::message::{Message, Sent, Ticket};
use sift_proto::readout::{Body, Readout};
use sift_proto::stream::{receive, send};
use sift_testkit::converter::readouts_of;

pub(crate) type Tested<T> = Result<T, Box<dyn Error + Send + Sync>>;

pub(crate) const WORD_NAMESPACE: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const WORD_OPEN: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
    "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" ",
    "xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" ",
    "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
    "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" ",
    "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" ",
    "xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\" ",
    "xmlns:v=\"urn:schemas-microsoft-com:vml\" mc:Ignorable=\"wps\">",
    "<w:body>",
);
const WORD_CLOSE: &str = "</w:body></w:document>";
pub(crate) const RELATION_KINDS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const XML_DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>";
const WORD_STYLES: &str = concat!(
    "<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>",
    "<w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/>",
    "<w:basedOn w:val=\"Normal\"/><w:pPr><w:keepNext/><w:outlineLvl w:val=\"0\"/></w:pPr></w:style>",
    "<w:style w:type=\"paragraph\" w:styleId=\"Heading2\"><w:name w:val=\"heading 2\"/>",
    "<w:basedOn w:val=\"Normal\"/><w:pPr><w:keepNext/><w:outlineLvl w:val=\"1\"/></w:pPr></w:style>",
    "<w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/></w:style>",
    "<w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/>",
    "<w:basedOn w:val=\"Normal\"/><w:pPr><w:ind w:left=\"720\"/></w:pPr></w:style>",
    "<w:style w:type=\"paragraph\" w:styleId=\"ListBullet\"><w:name w:val=\"List Bullet\"/>",
    "<w:basedOn w:val=\"Normal\"/><w:pPr><w:numPr><w:numId w:val=\"7\"/></w:numPr></w:pPr></w:style>",
);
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
pub(crate) const MAIN_RELATION: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
pub(crate) const SLIDE_RELATION: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
pub(crate) const NOTES_RELATION: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide";

struct Entry {
    name: String,
    body: Vec<u8>,
    method: zip::CompressionMethod,
}

pub(crate) struct Files {
    entries: Vec<Entry>,
}

impl Files {
    pub(crate) const fn new() -> Self {
        Self { entries: Vec::new() }
    }

    pub(crate) fn with(self, name: &str, body: &str) -> Self {
        self.holding(name, body.as_bytes())
    }

    pub(crate) fn holding(mut self, name: &str, bytes: &[u8]) -> Self {
        let method = zip::CompressionMethod::Deflated;
        self.entries.push(Entry { name: name.to_owned(), body: bytes.to_vec(), method });
        self
    }

    pub(crate) fn stored(mut self, name: &str, body: &str) -> Self {
        let method = zip::CompressionMethod::Stored;
        self.entries.push(Entry { name: name.to_owned(), body: body.as_bytes().to_vec(), method });
        self
    }

    pub(crate) fn zipped(self) -> Tested<Vec<u8>> {
        let mut cursor = Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(&mut cursor);
        for entry in self.entries {
            let options = zip::write::SimpleFileOptions::default().compression_method(entry.method);
            writer.start_file(entry.name, options)?;
            writer.write_all(&entry.body)?;
        }
        writer.finish()?;
        Ok(cursor.into_inner())
    }
}

pub(crate) fn joined<T>(items: impl IntoIterator<Item = T>, each: impl Fn(T) -> String) -> String {
    items.into_iter().fold(String::new(), |mut all, item| {
        all.push_str(&each(item));
        all
    })
}

pub(crate) fn document(body: &str) -> String {
    format!("{WORD_OPEN}{body}{WORD_CLOSE}")
}

pub(crate) fn rooted(main: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{MAIN_RELATION}\" Target=\"{main}\"/></Relationships>"
    )
}

pub(crate) fn word(body: &str) -> Tested<Vec<u8>> {
    Docx::new(body).zipped()
}

pub(crate) fn styled(body: &str) -> Tested<Vec<u8>> {
    Docx::new(body).linked("styles", "styles.xml", &styles(WORD_STYLES)).zipped()
}

pub(crate) fn placed(page: u32, kind: Kind, text: &str) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(Place::Page(page)), marked: false }
}

pub(crate) fn paragraph(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

pub(crate) fn styled_paragraph(style: &str, text: &str) -> String {
    format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
}

pub(crate) fn styles(body: &str) -> String {
    format!("{XML_DECLARATION}<w:styles xmlns:w=\"{WORD_NAMESPACE}\">{body}</w:styles>")
}

pub(crate) fn style(id: &str, name: &str, rest: &str) -> String {
    format!("<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/>{rest}</w:style>")
}

pub(crate) fn notes(kind: &str, body: &str) -> String {
    format!("{XML_DECLARATION}<w:{kind}s xmlns:w=\"{WORD_NAMESPACE}\">{body}</w:{kind}s>")
}

pub(crate) fn relationships(body: &str) -> String {
    format!(
        "{XML_DECLARATION}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         {body}</Relationships>"
    )
}

pub(crate) struct Docx {
    files: Files,
    main: String,
    links: String,
}

impl Docx {
    pub(crate) fn new(body: &str) -> Self {
        Self::at("word/document.xml", &document(body))
    }

    pub(crate) fn at(main: &str, xml: &str) -> Self {
        let files = Files::new().with("_rels/.rels", &rooted(main)).with(main, xml);
        Self { files, main: main.to_owned(), links: String::new() }
    }

    pub(crate) fn linked(self, kind: &str, target: &str, xml: &str) -> Self {
        let folder = self.main.rsplit_once('/').map_or("", |(folder, _)| folder);
        let separator = if folder.is_empty() { "" } else { "/" };
        let name = format!("{folder}{separator}{target}");
        self.link(kind, target).with(&name, xml)
    }

    pub(crate) fn link(mut self, kind: &str, target: &str) -> Self {
        let number = self.links.matches("<Relationship ").count().saturating_add(1);
        self.links = format!(
            "{}<Relationship Id=\"rId{number}\" Type=\"{RELATION_KINDS}{kind}\" Target=\"{target}\"/>",
            self.links
        );
        self
    }

    pub(crate) fn with(self, name: &str, xml: &str) -> Self {
        self.holding(name, xml.as_bytes())
    }

    pub(crate) fn holding(mut self, name: &str, bytes: &[u8]) -> Self {
        self.files = self.files.holding(name, bytes);
        self
    }

    pub(crate) fn zipped(self) -> Tested<Vec<u8>> {
        let (folder, file) = self.main.rsplit_once('/').unwrap_or(("", &self.main));
        let separator = if folder.is_empty() { "" } else { "/" };
        let rels = format!("{folder}{separator}_rels/{file}.rels");
        self.files.with(&rels, &relationships(&self.links)).zipped()
    }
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
    deck_files(slides).zipped()
}

pub(crate) fn deck_files(slides: &[Slide<'_>]) -> Files {
    let mut files = Files::new()
        .with("_rels/.rels", &rooted("ppt/presentation.xml"))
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
    files
}

pub(crate) fn convert(name: &str, bytes: Vec<u8>) -> Tested<Vec<Piece>> {
    convert_sent(name, Sent::Bytes(bytes))
}

pub(crate) fn convert_sent(name: &str, sent: Sent) -> Tested<Vec<Piece>> {
    match read_sent(name, sent)?.into_iter().next().map(|readout| readout.body) {
        Some(Body::Blocks(blocks)) => Ok(blocks),
        other => Err(format!("the file itself gave no blocks: {other:?}").into()),
    }
}

pub(crate) fn answers_to(name: &str, sent: Sent, terms: ReadTerms) -> Tested<Vec<Message>> {
    let call = Ticket { id: 1, urgent: false, budget_ms: 0 };
    let request = Message::Convert { call, name: name.to_owned(), sent, terms };
    let mut wire = Vec::new();
    send(&mut wire, &request)?;
    let mut from = Cursor::new(wire);
    let mut to = Vec::new();
    serve(&mut from, &mut to)?;
    let mut answers = Cursor::new(to);
    let mut found = Vec::new();
    while let Some(answer) = receive(&mut answers)? {
        found.push(answer);
    }
    Ok(found)
}

pub(crate) fn hear(unfolding: &mut Unfolding, answer: Message) -> Result<(), String> {
    let heard = match answer {
        Message::Reading { path, place, .. } => {
            unfolding.enters(path, place);
            Ok(())
        }
        Message::Part { place, readout, .. } => unfolding.hold(place, readout),
        Message::Readouts { readouts, .. } => finish(unfolding, readouts),
        Message::Failed { reason, .. } | Message::Refused { reason, .. } => return Err(reason),
        other @ (Message::Hello { .. }
        | Message::Ready(_)
        | Message::Encode { .. }
        | Message::Vectors { .. }
        | Message::Rank { .. }
        | Message::Scores { .. }
        | Message::Convert { .. }
        | Message::Draw { .. }
        | Message::Drawn { .. }
        | Message::Undrawn { .. }
        | Message::Page(_)
        | Message::Bye) => return Err(format!("an unexpected answer: {other:?}")),
    };
    heard.map_err(|fault| fault.to_string())
}

pub(crate) fn gathered(answers: Vec<Message>) -> Result<Vec<Readout>, String> {
    let mut unfolding = Unfolding::default();
    answers.into_iter().try_for_each(|answer| hear(&mut unfolding, answer))?;
    Ok(readouts_of(unfolding))
}

pub(crate) fn read_sent(name: &str, sent: Sent) -> Tested<Vec<Readout>> {
    Ok(gathered(answers_to(name, sent, ReadTerms::default())?)?)
}
