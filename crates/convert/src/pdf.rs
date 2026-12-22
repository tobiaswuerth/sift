use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

use pdfium_render::prelude::{
    PdfBookmark, PdfDocument, PdfDocumentMetadataTagType, PdfPageText, Pdfium, PdfiumError, PdfiumInternalError,
};
use sift_core::fields::FieldValue;
use sift_core::place::Place;
use sift_proto::readout::{Body, Readout};

use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::outline::{Titled, sectioned};

const MOST_PAGES: u32 = 20_000;
const NO_LIBRARY: &str = "cannot be read without sift's PDF library: put it beside sift-convert";
const LOCKED: &str = "is protected by a password: save it without one";
const TOO_MANY_PAGES: &str = "holds more than 20,000 pages: split it";
const LINE_END_HYPHEN: char = '\u{2}';
const MOST_TITLES: usize = 1 << 12;
const DEEPEST: u8 = 6;
const NO_PAGE: i32 = -1;

#[cfg(windows)]
const fn pdf_library_name() -> &'static str {
    "pdfium.dll"
}

#[cfg(not(windows))]
const fn pdf_library_name() -> &'static str {
    "libpdfium.so"
}

pub struct PdfLibrary {
    path: Option<PathBuf>,
    opened: Option<Pdfium>,
}

impl PdfLibrary {
    #[must_use]
    pub const fn at(path: Option<PathBuf>) -> Self {
        Self { path, opened: None }
    }

    #[must_use]
    pub fn beside(program: io::Result<PathBuf>, named: Option<OsString>) -> Self {
        let beside = |started: PathBuf| started.parent().map(|folder| folder.join(pdf_library_name()));
        Self::at(named.map(PathBuf::from).or_else(|| program.map_or(None, beside)))
    }

    fn open(&mut self) -> Result<&Pdfium, ConvertFault> {
        if let Some(opened) = self.opened.take() {
            return Ok(self.opened.insert(opened));
        }
        let path = self.path.as_deref().ok_or_else(|| ConvertFault::Refused(NO_LIBRARY.to_owned()))?;
        let bound = Pdfium::bind_to_library(path);
        let opened = Pdfium::new(bound.map_err(|error| ConvertFault::Refused(format!("{NO_LIBRARY} ({error})")))?);
        Ok(self.opened.insert(opened))
    }

    pub(crate) fn read(&mut self, bytes: &[u8]) -> Result<Readout, ConvertFault> {
        let document = self.open()?.load_pdf_from_byte_slice(bytes, None).map_err(|error| unread(&error))?;
        let pages = document.pages();
        let count = u32::try_from(pages.len()).unwrap_or(u32::MAX);
        if count > MOST_PAGES {
            return Err(ConvertFault::Refused(TOO_MANY_PAGES.to_owned()));
        }
        let (mut blocks, mut bare, mut outline) = (Blocks::default(), 0_u32, outline(&document));
        for (number, index) in (1..=count).zip(0_i32..) {
            let read = pages.get(index).and_then(|page| page.text().map(|text| shown(&written(&text))));
            let text = read.unwrap_or_default();
            for tract in sectioned(&text, &outline.remove(&number).unwrap_or_default()) {
                blocks.push(tract.kind, &tract.text, Place::Page(number))?;
            }
            bare = bare.saturating_add(u32::from(text.trim().is_empty()));
        }
        let said = |tag| document.metadata().get(tag).map(|held| held.value().trim().to_owned());
        let named =
            [("title", said(PdfDocumentMetadataTagType::Title)), ("author", said(PdfDocumentMetadataTagType::Author))];
        let counted = [("pages", Some(count.to_string())), ("pages_without_text", Some(bare.to_string()))];
        let held = named.into_iter().chain(counted).filter_map(|(name, value)| {
            value.filter(|value| !value.is_empty()).map(|value| FieldValue { name: name.to_owned(), value })
        });
        Ok(Readout { name: String::new(), fields: held.collect(), body: Body::Blocks(blocks.finish()) })
    }
}

fn outline(document: &PdfDocument<'_>) -> BTreeMap<u32, Vec<Titled>> {
    let mut levels: HashMap<PdfBookmark<'_>, u8> = HashMap::new();
    let mut found: BTreeMap<u32, Vec<Titled>> = BTreeMap::new();
    for bookmark in document.bookmarks().iter().take(MOST_TITLES) {
        let above = bookmark.parent().and_then(|parent| levels.get(&parent).copied()).unwrap_or(0);
        let level = above.saturating_add(1).min(DEEPEST);
        if let Some(page) = page_of(&bookmark) {
            found.entry(page).or_default().push(Titled { level, title: bookmark.title().unwrap_or_default() });
        }
        levels.insert(bookmark, level);
    }
    found
}

fn page_of(bookmark: &PdfBookmark<'_>) -> Option<u32> {
    let index = bookmark.destination()?.page_index().unwrap_or(NO_PAGE);
    u32::try_from(index).map_or(None, |index| index.checked_add(1))
}

fn shown(text: &str) -> String {
    text.replace("\r\n", "\n").replace(LINE_END_HYPHEN, "-\n")
}

fn written(text: &PdfPageText<'_>) -> String {
    let whole = text.all();
    if !whole.is_empty() || text.is_empty() {
        return whole;
    }
    text.chars().iter().filter_map(|letter| letter.unicode_char()).collect()
}

fn unread(error: &PdfiumError) -> ConvertFault {
    if matches!(error, PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError)) {
        return ConvertFault::Refused(LOCKED.to_owned());
    }
    ConvertFault::Refused(format!("is not a PDF that can be read: {error:?}"))
}
