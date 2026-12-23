use std::path::Path;

use sift_convert::{ConvertFault, MEMORY_CAP, Process};
use sift_proto::block::Piece;
use sift_proto::readout::Readout;
use sift_testkit::converter::read_whole;

use crate::office::{Files, Tested, convert};
use crate::{PATIENCE, clock};

const OPEN_ROOT: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
    "<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" ",
    "xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" ",
    "xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" ",
    "xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" ",
    "xmlns:presentation=\"urn:oasis:names:tc:opendocument:xmlns:presentation:1.0\" ",
    "xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" ",
    "xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\">",
);

pub(crate) fn content(automatic: &str, body: &str) -> String {
    format!(
        "{OPEN_ROOT}<office:automatic-styles>{automatic}</office:automatic-styles>\
         <office:body>{body}</office:body></office:document-content>"
    )
}

pub(crate) fn archived(xml: &str) -> Tested<Vec<u8>> {
    Files::new().with("content.xml", xml).zipped()
}

pub(crate) fn body_of(kind: &str, automatic: &str, inner: &str) -> Tested<Vec<u8>> {
    archived(&content(automatic, &format!("<office:{kind}>{inner}</office:{kind}>")))
}

pub(crate) fn text_document(automatic: &str, inner: &str) -> Tested<Vec<Piece>> {
    convert("notes.odt", body_of("text", automatic, inner)?)
}

pub(crate) fn spreadsheet(automatic: &str, inner: &str) -> Tested<Vec<Piece>> {
    convert("ledger.ods", body_of("spreadsheet", automatic, inner)?)
}

pub(crate) fn slideshow(automatic: &str, inner: &str) -> Tested<Vec<Piece>> {
    convert("talk.odp", body_of("presentation", automatic, inner)?)
}

pub(crate) fn veil(family: &str, name: &str, properties: &str) -> String {
    format!("<style:style style:name=\"{name}\" style:family=\"{family}\"><style:{properties}/></style:style>")
}

pub(crate) fn words(text: &str) -> String {
    format!("<text:p>{text}</text:p>")
}

pub(crate) fn boxed(value: &str) -> String {
    format!("<table:table-cell>{}</table:table-cell>", words(value))
}

pub(crate) fn line(cells: &str) -> String {
    format!("<table:table-row>{cells}</table:table-row>")
}

pub(crate) fn grid(name: &str, inner: &str) -> String {
    format!("<table:table table:name=\"{name}\">{inner}</table:table>")
}

pub(crate) fn refusal_of(name: &str, bytes: Vec<u8>) -> Tested<String> {
    Ok(convert(name, bytes).err().ok_or("a refusal")?.to_string())
}

pub(crate) fn answered_by_the_worker(name: &str, bytes: Vec<u8>) -> Tested<Result<Vec<Readout>, ConvertFault>> {
    let program = Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let worker = Process::start(program, PATIENCE, Some(MEMORY_CAP), clock()).map_err(|fault| fault.to_string())?;
    Ok(read_whole(&worker, name, bytes))
}

pub(crate) fn refused_by_the_worker(name: &str, bytes: Vec<u8>) -> Tested<Option<ConvertFault>> {
    let refusal = answered_by_the_worker(name, bytes.clone())?.err();
    let Some(ConvertFault::Refused(said)) = &refusal else { return Ok(refusal) };
    let here = refusal_of(name, bytes)?;
    if here != *said {
        return Err(format!("the worker said `{said}` and the reader `{here}`").into());
    }
    Ok(refusal)
}
