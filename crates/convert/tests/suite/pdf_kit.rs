use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use sift_convert::{PdfLibrary, serve_with};
use sift_core::fields::FieldValue;
use sift_core::page::PageView;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::inside::ReadTerms;
use sift_proto::page::{DrawnPage, PagesWanted};
use sift_proto::readout::{Body, Readout};
use sift_proto::stream::{receive, send};

use crate::office::{Tested, gathered, placed};

pub(crate) type Answer = Result<Vec<Readout>, String>;

const FIRST_PAGE_OBJECT: usize = 4;

pub(crate) struct Pdf {
    pages: Vec<Vec<String>>,
    title: Option<String>,
    author: Option<String>,
}

impl Pdf {
    pub(crate) const fn new() -> Self {
        Self { pages: Vec::new(), title: None, author: None }
    }

    pub(crate) fn page(mut self, lines: &[&str]) -> Self {
        self.pages.push(lines.iter().map(|line| (*line).to_owned()).collect());
        self
    }

    pub(crate) fn blank(mut self, count: usize) -> Self {
        self.pages.extend((0..count).map(|_| Vec::new()));
        self
    }

    pub(crate) fn described(mut self, title: &str, author: &str) -> Self {
        self.title = Some(title.to_owned());
        self.author = Some(author.to_owned());
        self
    }

    pub(crate) fn bytes(&self) -> Vec<u8> {
        let numbers = self.numbers();
        let kids: Vec<String> = numbers.iter().map(|number| format!("{number} 0 R")).collect();
        let mut objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len()).into_bytes(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        ];
        for (lines, number) in self.pages.iter().zip(&numbers) {
            let contents = (!lines.is_empty()).then(|| number.saturating_add(1));
            objects.push(page_dictionary(contents).into_bytes());
            if !lines.is_empty() {
                objects.push(stream("", &content(lines)));
            }
        }
        let trailer = if self.title.is_some() || self.author.is_some() {
            objects.push(self.information().into_bytes());
            format!("/Info {} 0 R", objects.len())
        } else {
            String::new()
        };
        assembled(&objects, &trailer)
    }

    fn numbers(&self) -> Vec<usize> {
        let mut next = FIRST_PAGE_OBJECT;
        let mut numbers = Vec::new();
        for lines in &self.pages {
            numbers.push(next);
            next = next.saturating_add(if lines.is_empty() { 1 } else { 2 });
        }
        numbers
    }

    fn information(&self) -> String {
        let title = self.title.as_deref().unwrap_or_default();
        let author = self.author.as_deref().unwrap_or_default();
        format!("<< /Title ({title}) /Author ({author}) >>")
    }
}

fn widening(spread: usize) -> Vec<u8> {
    let letters = "20AC".repeat(spread);
    format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Adobe-Identity-UCS def \
         /CMapType 2 def 1 begincodespacerange <00> <FF> endcodespacerange 1 beginbfchar <41> <{letters}> \
         endbfchar endcmap CMapName currentdict /CMap defineresource pop end end"
    )
    .into_bytes()
}

pub(crate) fn crowded(pages: usize, row: &str, rows: usize, spread: usize) -> Vec<u8> {
    let kids: Vec<String> = (0..pages).map(|index| format!("{} 0 R", index.saturating_add(6))).collect();
    let shown: Vec<String> = (0..rows).map(|_| format!("({row}) Tj 0 -1 Td")).collect();
    let text = format!("BT /F1 1 Tf 72 720 Td {} ET", shown.join(" "));
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{}] /Count {pages} >>", kids.join(" ")).into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding /ToUnicode 5 0 R >>".to_vec(),
        stream("", text.as_bytes()),
        stream("", &widening(spread)),
    ];
    objects.extend((0..pages).map(|_| page_dictionary(Some(4)).into_bytes()));
    assembled(&objects, "")
}

pub(crate) fn page_dictionary(contents: Option<usize>) -> String {
    let reference = contents.map_or_else(String::new, |number| format!(" /Contents {number} 0 R"));
    format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >>{reference} >>")
}

pub(crate) fn content(lines: &[String]) -> Vec<u8> {
    let shown: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(index, line)| if index == 0 { format!("({line}) Tj") } else { format!("0 -20 Td ({line}) Tj") })
        .collect();
    format!("BT /F1 12 Tf 72 720 Td {} ET", shown.join(" ")).into_bytes()
}

pub(crate) fn with_content(object: Vec<u8>) -> Vec<u8> {
    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        page_dictionary(Some(5)).into_bytes(),
        object,
    ];
    assembled(&objects, "")
}

pub(crate) struct Sheet<'a> {
    pub(crate) boxes: &'a str,
    pub(crate) resources: &'a str,
    pub(crate) content: &'a str,
    pub(crate) more: Vec<Vec<u8>>,
}

impl Sheet<'_> {
    pub(crate) fn bytes(self) -> Vec<u8> {
        let Self { boxes, resources, content, more } = self;
        let page = format!(
            "<< /Type /Page /Parent 2 0 R {boxes} /Resources << /Font << /F1 3 0 R >> {resources} >> /Contents 5 0 R >>"
        );
        let mut objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
            page.into_bytes(),
            stream("", content.as_bytes()),
        ];
        objects.extend(more);
        assembled(&objects, "")
    }
}

pub(crate) fn stream(entries: &str, data: &[u8]) -> Vec<u8> {
    let head = format!("<< /Length {} {entries} >>\nstream\n", data.len());
    [head.as_bytes(), data, b"\nendstream"].concat()
}

pub(crate) fn assembled(objects: &[Vec<u8>], trailer: &str) -> Vec<u8> {
    let mut file = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (number, body) in (1_u32..).zip(objects) {
        offsets.push(file.len());
        file.extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        file.extend_from_slice(body);
        file.extend_from_slice(b"\nendobj\n");
    }
    let entries: Vec<String> = offsets.iter().map(|offset| format!("{offset:010} 00000 n \n")).collect();
    let table = entries.concat();
    let size = objects.len().saturating_add(1);
    let tail = format!(
        "xref\n0 {size}\n0000000000 65535 f \n{table}trailer\n<< /Size {size} /Root 1 0 R {trailer} >>\nstartxref\n{}\n%%EOF\n",
        file.len()
    );
    file.extend_from_slice(tail.as_bytes());
    file
}

pub(crate) fn fields(title: Option<&str>, author: Option<&str>, pages: u32, bare: u32) -> Vec<FieldValue> {
    let given = |name: &str, value: Option<&str>| {
        value.map(|held| FieldValue { name: name.to_owned(), value: held.to_owned() })
    };
    let counted = |name: &str, count: u32| FieldValue { name: name.to_owned(), value: count.to_string() };
    [given("title", title), given("author", author)]
        .into_iter()
        .flatten()
        .chain([counted("pages", pages), counted("pages_without_text", bare)])
        .collect()
}

pub(crate) fn paragraph_blocks(pages: &[&str]) -> Vec<Piece> {
    (1_u32..)
        .zip(pages)
        .filter(|(_, text)| !text.is_empty())
        .map(|(number, text)| placed(number, Kind::Paragraph, text))
        .collect()
}

pub(crate) fn readout(name: &str, fields: Vec<FieldValue>, blocks: Vec<Piece>) -> Readout {
    Readout { name: name.to_owned(), fields, body: Body::Blocks(blocks), to_read: Vec::new(), source: None }
}

pub(crate) fn asked(id: u64, name: &str, sent: Sent) -> Message {
    Message::Convert {
        call: Ticket { id, urgent: false, budget_ms: 0 },
        name: name.to_owned(),
        sent,
        terms: ReadTerms::default(),
    }
}

pub(crate) fn told_back(library: &mut PdfLibrary, calls: &[Message]) -> Tested<Vec<Message>> {
    let mut wire = Vec::new();
    for call in calls {
        send(&mut wire, call)?;
    }
    let mut to = Vec::new();
    serve_with(&mut Cursor::new(wire), &mut to, library)?;
    let mut answers = Cursor::new(to);
    let mut found = Vec::new();
    while let Some(message) = receive(&mut answers)? {
        found.push(message);
    }
    Ok(found)
}

pub(crate) fn served(library: &mut PdfLibrary, calls: &[Message]) -> Tested<Vec<Answer>> {
    let mut found = Vec::new();
    let mut told = Vec::new();
    for message in told_back(library, calls)? {
        let ends = matches!(message, Message::Readouts { .. } | Message::Failed { .. } | Message::Refused { .. });
        told.push(message);
        if ends {
            found.push(gathered(std::mem::take(&mut told)));
        }
    }
    if told.is_empty() { Ok(found) } else { Err(format!("answers without an end: {told:?}").into()) }
}

pub(crate) fn read_via(library: &mut PdfLibrary, name: &str, sent: Sent) -> Tested<Vec<Readout>> {
    let first = served(library, &[asked(1, name, sent)])?.into_iter().next().ok_or("an answer")?;
    Ok(first?)
}

pub(crate) fn real_library() -> PdfLibrary {
    PdfLibrary::at(sift_testkit::pdfium::library())
}

pub(crate) fn read_pdf(name: &str, sent: Sent) -> Tested<Vec<Readout>> {
    read_via(&mut real_library(), name, sent)
}

pub(crate) fn wanted(within: &str, pages: &[u32], longest: u16) -> PagesWanted {
    PagesWanted { within: within.to_owned(), pages: pages.iter().copied().map(PageView::whole).collect(), longest }
}

pub(crate) fn drawn_via(library: &mut PdfLibrary, call: &Message) -> Tested<Vec<Message>> {
    let mut told = told_back(library, std::slice::from_ref(call))?;
    told.retain(|answer| !matches!(answer, Message::Reading { id: 7, .. }));
    Ok(told)
}

pub(crate) fn drawn_of(name: &str, sent: Sent, wanted: PagesWanted) -> Tested<Vec<Message>> {
    let call = Ticket { id: 7, urgent: false, budget_ms: 0 };
    drawn_via(&mut real_library(), &Message::Draw { call, name: name.to_owned(), sent, wanted })
}

pub(crate) fn undrawn(number: u32, reason: &str) -> Message {
    Message::Undrawn { id: 7, number, part: 0, reason: reason.to_owned() }
}

pub(crate) fn unanswered(reason: &str) -> Vec<Message> {
    vec![Message::Refused { id: 7, reason: reason.to_owned() }]
}

pub(crate) fn first_page(bytes: Vec<u8>, longest: u16) -> Tested<DrawnPage> {
    match drawn_of("quay.pdf", Sent::Bytes(bytes), wanted("", &[1], longest))?.as_slice() {
        [Message::Drawn { id: 7, page }] => Ok(page.clone()),
        other => Err(format!("one drawn page and no more: {other:?}").into()),
    }
}

pub(crate) fn refusal_via(library: &mut PdfLibrary, bytes: Vec<u8>) -> Tested<String> {
    Ok(read_via(library, "a.pdf", Sent::Bytes(bytes)).err().ok_or("a refusal")?.to_string())
}

pub(crate) fn library_name() -> String {
    format!("{DLL_PREFIX}pdfium{DLL_SUFFIX}")
}

pub(crate) fn library_path() -> Tested<PathBuf> {
    Ok(sift_testkit::pdfium::library().ok_or("PDFIUM_DYLIB_PATH names the PDF library")?)
}

pub(crate) fn installed(folder: &Path) -> Tested<PathBuf> {
    let program = Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let copy = folder.join(program.file_name().ok_or("a program name")?);
    fs::copy(program, &copy)?;
    fs::copy(library_path()?, folder.join(library_name()))?;
    Ok(copy)
}
