use sift_proto::block::Piece;

use crate::excel;
use crate::fault::ConvertFault;
use crate::html;
use crate::input::Input;
use crate::plain;
use crate::powerpoint;
use crate::role::ConverterKind;
use crate::word;

const PLAIN_VERSION: u64 = 1;
const WORD_VERSION: u64 = 1;
const POWERPOINT_VERSION: u64 = 1;
const EXCEL_VERSION: u64 = 1;
const HTML_VERSION: u64 = 1;
const WORD_EXTENSIONS: &[&str] = &["docx", "docm", "dotx", "dotm"];
const POWERPOINT_EXTENSIONS: &[&str] = &["pptx", "pptm", "ppsx", "ppsm", "potx", "potm"];
const EXCEL_EXTENSIONS: &[&str] = &["xlsx", "xlsm", "xltx", "xltm"];

enum ReaderKind {
    Plain,
    Html,
    Word,
    Powerpoint,
    Excel,
}

struct KindSpec {
    name: &'static str,
    extensions: &'static [&'static str],
    version: u64,
    reader: ReaderKind,
}

const SPECS: &[KindSpec] = &[
    KindSpec { name: "plain", extensions: &["log"], version: PLAIN_VERSION, reader: ReaderKind::Plain },
    KindSpec { name: "html", extensions: &["html", "htm"], version: HTML_VERSION, reader: ReaderKind::Html },
    KindSpec { name: "word", extensions: WORD_EXTENSIONS, version: WORD_VERSION, reader: ReaderKind::Word },
    KindSpec {
        name: "powerpoint",
        extensions: POWERPOINT_EXTENSIONS,
        version: POWERPOINT_VERSION,
        reader: ReaderKind::Powerpoint,
    },
    KindSpec { name: "excel", extensions: EXCEL_EXTENSIONS, version: EXCEL_VERSION, reader: ReaderKind::Excel },
];

fn spec(name: &str) -> Option<&'static KindSpec> {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase())?;
    SPECS.iter().find(|spec| spec.extensions.contains(&extension.as_str()))
}

#[must_use]
pub fn kind(name: &str) -> Option<ConverterKind> {
    spec(name).map(|spec| ConverterKind { name: spec.name.to_owned(), version: spec.version })
}

pub(crate) fn parse(name: &str, input: Input<'_>) -> Result<Vec<Piece>, ConvertFault> {
    let found =
        spec(name).ok_or_else(|| ConvertFault::Refused(format!("`{name}` is not a kind the converter reads")))?;
    match found.reader {
        ReaderKind::Plain => Ok(plain::parse(&input.whole()?)),
        ReaderKind::Html => html::parse(&input.whole()?),
        ReaderKind::Word => word::parse(input),
        ReaderKind::Powerpoint => powerpoint::parse(input),
        ReaderKind::Excel => excel::parse(input),
    }
}
