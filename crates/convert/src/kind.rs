use sift_proto::readout::Readout;

use crate::excel;
use crate::fault::ConvertFault;
use crate::html;
use crate::input::Input;
use crate::pdf::PdfLibrary;
use crate::plain;
use crate::powerpoint;
use crate::role::ConverterKind;
use crate::word;

const PLAIN_VERSION: u64 = 1;
const WORD_VERSION: u64 = 1;
const POWERPOINT_VERSION: u64 = 1;
const EXCEL_VERSION: u64 = 1;
const HTML_VERSION: u64 = 1;
const PDF_VERSION: u64 = 2;
const ZIP_VERSION: u64 = 1;
const TAR_VERSION: u64 = 1;
const GZIP_VERSION: u64 = 1;
const EML_VERSION: u64 = 1;
const MSG_VERSION: u64 = 1;
const WORD_EXTENSIONS: &[&str] = &["docx", "docm", "dotx", "dotm"];
const POWERPOINT_EXTENSIONS: &[&str] = &["pptx", "pptm", "ppsx", "ppsm", "potx", "potm"];
const EXCEL_EXTENSIONS: &[&str] = &["xlsx", "xlsm", "xltx", "xltm"];

#[derive(Clone, Copy)]
pub(crate) enum Sole {
    Plain,
    Html,
    Word,
    Powerpoint,
    Excel,
    Pdf,
}

#[derive(Clone, Copy)]
pub(crate) enum Holder {
    Zip,
    Tar,
    Gzip,
    Eml,
    Msg,
}

#[derive(Clone, Copy)]
pub(crate) enum ReaderKind {
    Sole(Sole),
    Holder(Holder),
}

pub(crate) struct KindSpec {
    name: &'static str,
    extensions: &'static [&'static str],
    version: u64,
    pub(crate) reader: ReaderKind,
}

const SPECS: &[KindSpec] = &[
    KindSpec { name: "plain", extensions: &["log"], version: PLAIN_VERSION, reader: ReaderKind::Sole(Sole::Plain) },
    KindSpec {
        name: "html",
        extensions: &["html", "htm"],
        version: HTML_VERSION,
        reader: ReaderKind::Sole(Sole::Html),
    },
    KindSpec { name: "word", extensions: WORD_EXTENSIONS, version: WORD_VERSION, reader: ReaderKind::Sole(Sole::Word) },
    KindSpec {
        name: "powerpoint",
        extensions: POWERPOINT_EXTENSIONS,
        version: POWERPOINT_VERSION,
        reader: ReaderKind::Sole(Sole::Powerpoint),
    },
    KindSpec {
        name: "excel",
        extensions: EXCEL_EXTENSIONS,
        version: EXCEL_VERSION,
        reader: ReaderKind::Sole(Sole::Excel),
    },
    KindSpec { name: "pdf", extensions: &["pdf"], version: PDF_VERSION, reader: ReaderKind::Sole(Sole::Pdf) },
    KindSpec { name: "zip", extensions: &["zip"], version: ZIP_VERSION, reader: ReaderKind::Holder(Holder::Zip) },
    KindSpec { name: "tar", extensions: &["tar"], version: TAR_VERSION, reader: ReaderKind::Holder(Holder::Tar) },
    KindSpec {
        name: "gzip",
        extensions: &["gz", "tgz"],
        version: GZIP_VERSION,
        reader: ReaderKind::Holder(Holder::Gzip),
    },
    KindSpec { name: "mail", extensions: &["eml"], version: EML_VERSION, reader: ReaderKind::Holder(Holder::Eml) },
    KindSpec { name: "outlook", extensions: &["msg"], version: MSG_VERSION, reader: ReaderKind::Holder(Holder::Msg) },
];

pub(crate) fn spec(name: &str) -> Option<&'static KindSpec> {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase())?;
    SPECS.iter().find(|spec| spec.extensions.contains(&extension.as_str()))
}

#[must_use]
pub fn kind(name: &str) -> Option<ConverterKind> {
    spec(name).map(|spec| ConverterKind {
        name: spec.name.to_owned(),
        version: spec.version,
        nests: matches!(spec.reader, ReaderKind::Holder(_)),
    })
}

pub(crate) fn single(sole: Sole, input: Input<'_>, pdf: &mut PdfLibrary) -> Result<Readout, ConvertFault> {
    let blocks = match sole {
        Sole::Plain => plain::parse(&input.whole()?),
        Sole::Html => html::parse(&input.whole()?)?,
        Sole::Word => word::parse(input)?,
        Sole::Powerpoint => powerpoint::parse(input)?,
        Sole::Excel => excel::parse(input)?,
        Sole::Pdf => return pdf.read(&input.whole()?),
    };
    Ok(Readout::of(blocks))
}
