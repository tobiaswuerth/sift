use sift_proto::readout::Readout;

use crate::codepage;
use crate::excel;
use crate::fault::ConvertFault;
use crate::html;
use crate::input::Input;
use crate::mail::eml;
use crate::notebook;
use crate::office::illustrations::{Illustrated, PICTURE_EXTENSIONS};
use crate::opendocument;
use crate::pdf::PdfLibrary;
use crate::picture;
use crate::plain;
use crate::powerpoint;
use crate::role::ConverterKind;
use crate::rtf;
use crate::word;

const PLAIN_VERSION: u64 = 3;
const WORD_VERSION: u64 = 7;
const POWERPOINT_VERSION: u64 = 6;
const EXCEL_VERSION: u64 = 5;
const HTML_VERSION: u64 = 9;
const OPEN_DOCUMENT_VERSION: u64 = 11;
const SAVED_PAGE_VERSION: u64 = 10;
const NOTEBOOK_VERSION: u64 = 9;
const RICH_TEXT_VERSION: u64 = 10;
const PDF_VERSION: u64 = 11;
const PICTURE_VERSION: u64 = 6;
const ZIP_VERSION: u64 = 4;
const TAR_VERSION: u64 = 4;
const GZIP_VERSION: u64 = 4;
const EML_VERSION: u64 = 12;
const MSG_VERSION: u64 = 13;
const WORD_EXTENSIONS: &[&str] = &["docx", "docm", "dotx", "dotm"];
const POWERPOINT_EXTENSIONS: &[&str] = &["pptx", "pptm", "ppsx", "ppsm", "potx", "potm"];
const EXCEL_EXTENSIONS: &[&str] = &["xlsx", "xlsm", "xltx", "xltm"];

#[derive(Clone, Copy)]
pub(crate) enum Drawable {
    Pdf,
    Picture,
}

#[derive(Clone, Copy)]
pub(crate) enum Sole {
    Plain,
    Html,
    SavedPage,
    Notebook,
    RichText,
    Excel,
    Paged(Drawable),
}

#[derive(Clone, Copy)]
pub(crate) enum OfficeFamily {
    Word,
    Powerpoint,
    OpenDocument,
}

#[derive(Clone, Copy)]
pub(crate) enum Holder {
    Office(OfficeFamily),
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

impl KindSpec {
    fn answered(&self) -> u64 {
        match self.reader {
            ReaderKind::Sole(_) => self.version,
            ReaderKind::Holder(Holder::Office(_)) => self.version.saturating_add(PICTURE_VERSION),
            ReaderKind::Holder(_) => SPECS.iter().fold(0, |total, held| total.saturating_add(held.version)),
        }
    }
}

const SPECS: &[KindSpec] = &[
    KindSpec { name: "plain", extensions: &["log"], version: PLAIN_VERSION, reader: ReaderKind::Sole(Sole::Plain) },
    KindSpec {
        name: "html",
        extensions: &["html", "htm"],
        version: HTML_VERSION,
        reader: ReaderKind::Sole(Sole::Html),
    },
    KindSpec {
        name: "saved-page",
        extensions: &["mhtml", "mht"],
        version: SAVED_PAGE_VERSION,
        reader: ReaderKind::Sole(Sole::SavedPage),
    },
    KindSpec {
        name: "notebook",
        extensions: &["ipynb"],
        version: NOTEBOOK_VERSION,
        reader: ReaderKind::Sole(Sole::Notebook),
    },
    KindSpec {
        name: "rich-text",
        extensions: &["rtf"],
        version: RICH_TEXT_VERSION,
        reader: ReaderKind::Sole(Sole::RichText),
    },
    KindSpec {
        name: "word",
        extensions: WORD_EXTENSIONS,
        version: WORD_VERSION,
        reader: ReaderKind::Holder(Holder::Office(OfficeFamily::Word)),
    },
    KindSpec {
        name: "powerpoint",
        extensions: POWERPOINT_EXTENSIONS,
        version: POWERPOINT_VERSION,
        reader: ReaderKind::Holder(Holder::Office(OfficeFamily::Powerpoint)),
    },
    KindSpec {
        name: "excel",
        extensions: EXCEL_EXTENSIONS,
        version: EXCEL_VERSION,
        reader: ReaderKind::Sole(Sole::Excel),
    },
    KindSpec {
        name: "open-text",
        extensions: &["odt", "ott", "fodt"],
        version: OPEN_DOCUMENT_VERSION,
        reader: ReaderKind::Holder(Holder::Office(OfficeFamily::OpenDocument)),
    },
    KindSpec {
        name: "open-sheet",
        extensions: &["ods", "ots", "fods"],
        version: OPEN_DOCUMENT_VERSION,
        reader: ReaderKind::Holder(Holder::Office(OfficeFamily::OpenDocument)),
    },
    KindSpec {
        name: "open-deck",
        extensions: &["odp", "otp", "fodp"],
        version: OPEN_DOCUMENT_VERSION,
        reader: ReaderKind::Holder(Holder::Office(OfficeFamily::OpenDocument)),
    },
    KindSpec {
        name: "pdf",
        extensions: &["pdf"],
        version: PDF_VERSION,
        reader: ReaderKind::Sole(Sole::Paged(Drawable::Pdf)),
    },
    KindSpec {
        name: "picture",
        extensions: PICTURE_EXTENSIONS,
        version: PICTURE_VERSION,
        reader: ReaderKind::Sole(Sole::Paged(Drawable::Picture)),
    },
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
        version: spec.answered(),
        nests: matches!(spec.reader, ReaderKind::Holder(_)),
    })
}

impl OfficeFamily {
    pub(crate) fn read(self, input: Input<'_>) -> Result<Illustrated<'_>, ConvertFault> {
        match self {
            Self::Word => word::parse(input),
            Self::Powerpoint => powerpoint::parse(input),
            Self::OpenDocument => opendocument::parse(input),
        }
    }
}

impl Drawable {
    fn read(self, bytes: &[u8], pdf: &mut PdfLibrary) -> Result<Readout, ConvertFault> {
        match self {
            Self::Pdf => pdf.read(bytes),
            Self::Picture => picture::read(bytes),
        }
    }
}

pub(crate) fn single(sole: Sole, input: Input<'_>, pdf: &mut PdfLibrary) -> Result<Readout, ConvertFault> {
    let blocks = match sole {
        Sole::Plain => plain::parse(&codepage::unstated(&input.whole()?)),
        Sole::Html => html::parse(&input.whole()?)?,
        Sole::SavedPage => eml::page(&input.whole()?)?,
        Sole::Notebook => notebook::parse(&input.whole()?)?,
        Sole::RichText => rtf::parse(&input.whole()?)?,
        Sole::Excel => excel::parse(input)?,
        Sole::Paged(drawable) => return drawable.read(&input.whole()?, pdf),
    };
    Ok(Readout::of(blocks))
}
