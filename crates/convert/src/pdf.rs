use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

use pdfium_render::prelude::{
    PdfBitmapFormat, PdfBookmark, PdfDocument, PdfDocumentMetadataTagType, PdfPage, PdfPageObject, PdfPageObjectCommon,
    PdfPageObjectsCommon, PdfPageText, PdfPageTextChar, PdfPageTextRenderMode, PdfRect, PdfRenderConfig, Pdfium,
    PdfiumError, PdfiumInternalError,
};
use sift_core::fields::FieldValue;
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::page::{DrawnPage, MOST_PAGES, PageToRead, PagesWanted, ReadingCause};
use sift_proto::readout::{Body, Readout};

use crate::blocks::{Blocks, noted};
use crate::drawing::{GivePage, fitting, packed};
use crate::fault::{ConvertFault, LOCKED};
use crate::fields::{field, legible};
use crate::legibility::{LetterCount, PageLetter};
use crate::outline::{Titled, sectioned};
use crate::paragraphs::{LinePlace, parted};

const NO_LIBRARY: &str = "cannot be read without sift's PDF library: put it beside sift-convert";
const TOO_MANY_PAGES: &str = "holds more than 20,000 pages: split it";
const LINE_END_HYPHEN: char = '\u{2}';
const MOST_TITLES: usize = 1 << 12;
const DEEPEST: u8 = 6;
const NO_PAGE: i32 = -1;
const UNREADABLE: &str = "is not a PDF that can be read";
const NAMED_PAGES: usize = 10;
const MOST_SET_TEXT: usize = 1 << 16;
const FARTHEST_LETTER: usize = 64;
const MOST_TIMES_PAINTED: f32 = 1024.0;
const OVERPAINTED: &str = "paints its area more than 1,024 times over";
const UNDRAWN: &str = "cannot be drawn";

struct PdfHeading {
    tag: PdfDocumentMetadataTagType,
    name: &'static str,
    label: &'static str,
}

const PDF_HEADINGS: [PdfHeading; 2] = [
    PdfHeading { tag: PdfDocumentMetadataTagType::Title, name: "title", label: "Title" },
    PdfHeading { tag: PdfDocumentMetadataTagType::Author, name: "author", label: "Author" },
];

struct LostPage {
    number: u32,
    cause: PdfiumError,
}

struct PrintedLetter {
    sign: char,
    place: LinePlace,
}

struct PdfFile<'a> {
    document: PdfDocument<'a>,
    count: u32,
}

struct ReadPage {
    text: String,
    cause: Option<ReadingCause>,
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
    pub fn beside(program: io::Result<PathBuf>, named: Option<OsString>, file: &str) -> Self {
        let beside = |started: PathBuf| started.parent().map(|folder| folder.join(file));
        Self::at(named.map(PathBuf::from).or_else(|| program.map_or(None, beside)))
    }

    fn open(&mut self) -> Result<&Pdfium, ConvertFault> {
        if let Some(opened) = self.opened.take() {
            return Ok(self.opened.insert(opened));
        }
        let path = self.path.as_deref().ok_or_else(|| ConvertFault::Refused(NO_LIBRARY.to_owned()))?;
        let opened = match Pdfium::bind_to_library(path) {
            Ok(bound) => Pdfium::new(bound),
            Err(PdfiumError::PdfiumLibraryBindingsAlreadyInitialized) => Pdfium::default(),
            Err(error) => return Err(ConvertFault::Refused(format!("{NO_LIBRARY} ({error})"))),
        };
        Ok(self.opened.insert(opened))
    }

    fn document<'a>(&'a mut self, bytes: &'a [u8]) -> Result<PdfFile<'a>, ConvertFault> {
        let document = self.open()?.load_pdf_from_byte_slice(bytes, None).map_err(|error| unread(&error))?;
        let count = u32::try_from(document.pages().len()).unwrap_or(u32::MAX);
        if count > MOST_PAGES {
            return Err(ConvertFault::Refused(TOO_MANY_PAGES.to_owned()));
        }
        Ok(PdfFile { document, count })
    }

    pub(crate) fn read(&mut self, bytes: &[u8]) -> Result<Readout, ConvertFault> {
        let PdfFile { document, count } = self.document(bytes)?;
        let pages = document.pages();
        let (mut blocks, mut bare, mut lost, mut to_read) = (Blocks::default(), 0_u32, Vec::new(), Vec::new());
        let named = headings(&document, &mut blocks)?;
        let mut outline = outline(&document);
        for (number, index) in (1..=count).zip(0_i32..) {
            let ReadPage { text, cause } = match pages.get(index).and_then(|page| read_page(&page)) {
                Ok(page) => page,
                Err(cause) => {
                    lost.push(LostPage { number, cause });
                    ReadPage { text: String::new(), cause: None }
                }
            };
            to_read.extend(cause.map(|cause| PageToRead { number, cause }));
            for tract in sectioned(&text, &outline.remove(&number).unwrap_or_default()) {
                blocks.push(tract.kind, &tract.text, Place::Page(number))?;
            }
            bare = bare.saturating_add(u32::from(text.trim().is_empty()));
        }
        let gaps = gaps(&lost, count)?;
        let unread = if lost.is_empty() { String::new() } else { lost.len().to_string() };
        let counted =
            [("pages", count.to_string()), ("pages_without_text", bare.to_string()), ("pages_unread", unread)];
        let counted = counted.iter().filter_map(|(name, value)| field(name, value));
        Ok(Readout {
            name: String::new(),
            fields: named.into_iter().chain(counted).collect(),
            body: Body::Blocks(gaps.into_iter().chain(blocks.finish()).collect()),
            to_read,
        })
    }

    pub(crate) fn draw(
        &mut self,
        bytes: &[u8],
        wanted: &PagesWanted,
        give: &mut GivePage<'_>,
    ) -> Result<(), ConvertFault> {
        let PdfFile { document, .. } = self.document(bytes)?;
        for number in &wanted.pages {
            if give(*number, drawn(&document, *number, wanted.longest)).is_break() {
                break;
            }
        }
        Ok(())
    }
}

fn headings(document: &PdfDocument<'_>, blocks: &mut Blocks) -> Result<Vec<FieldValue>, ConvertFault> {
    let mut fields = Vec::new();
    for PdfHeading { tag, name, label } in &PDF_HEADINGS {
        let said = document.metadata().get(*tag).map_or_else(String::new, |held| legible(held.value()));
        match field(name, &said) {
            Some(field) => fields.push(field),
            None if said.is_empty() => {}
            None => drop(blocks.add(Kind::Paragraph, &format!("{label}: {said}"))?),
        }
    }
    Ok(fields)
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

fn gaps(lost: &[LostPage], count: u32) -> Result<Option<Piece>, ConvertFault> {
    let Some(first) = lost.first() else { return Ok(None) };
    let cause = &first.cause;
    if u32::try_from(lost.len()).is_ok_and(|lost| lost == count) {
        return Err(ConvertFault::Refused(format!(
            "{UNREADABLE}: none of its {count} pages can be loaded ({cause:?})"
        )));
    }
    let named: Vec<String> = lost.iter().take(NAMED_PAGES).map(|page| page.number.to_string()).collect();
    let more = if lost.len() > NAMED_PAGES { ", …" } else { "" };
    Ok(Some(noted(&format!(
        "{} of the {count} pages of this file cannot be loaded (page {}{more}: {cause:?}): open the file in a PDF \
         viewer to read it whole",
        lost.len(),
        named.join(", ")
    ))))
}

fn shown(text: &str) -> String {
    text.replace("\r\n", "\n").replace(LINE_END_HYPHEN, "-\n")
}

fn read_page(page: &PdfPage<'_>) -> Result<ReadPage, PdfiumError> {
    let text = page.text()?;
    let mut count = LetterCount::default();
    let written = written(page, &text, &mut count)?;
    let draws = || page.objects().iter().any(|object| object.as_text_object().is_none());
    let cause = count.cause().filter(|cause| *cause != ReadingCause::Wordless || draws());
    Ok(ReadPage { text: written, cause })
}

fn written(page: &PdfPage<'_>, text: &PdfPageText<'_>, count: &mut LetterCount) -> Result<String, PdfiumError> {
    let bounds = page.boundaries().bounding()?.bounds;
    let seen = shown(&text.inside_rect(bounds));
    let letters = letters(text, &bounds, count);
    if seen.is_empty() && !text.is_empty() {
        return Ok(shown(&text.chars().iter().filter_map(|letter| letter.unicode_char()).collect::<String>()));
    }
    Ok(if seen.len() > MOST_SET_TEXT { seen } else { parted(&seen, &places(&seen, &letters)) })
}

fn letters(text: &PdfPageText<'_>, bounds: &PdfRect, count: &mut LetterCount) -> Vec<PrintedLetter> {
    let mut printed = |letter: &PdfPageTextChar<'_>| {
        let sign = letter.unicode_char().map(|sign| if sign == LINE_END_HYPHEN { '-' } else { sign });
        let nameless = letter.has_unicode_map_error().is_ok_and(|named| !named);
        let unseen = letter.render_mode().is_ok_and(|mode| mode == PdfPageTextRenderMode::Invisible);
        count.add(&PageLetter { sign: sign.filter(|_| !nameless), unseen });
        let sign = sign.filter(|sign| !sign.is_whitespace())?;
        letter.origin().map_or(None, |(left, baseline)| {
            let place = LinePlace { left: left.value, baseline: baseline.value };
            bounds.contains(left, baseline).then_some(PrintedLetter { sign, place })
        })
    };
    text.chars().iter().filter_map(|letter| printed(&letter)).collect()
}

fn places(text: &str, letters: &[PrintedLetter]) -> Vec<Option<LinePlace>> {
    let mut rest = letters;
    let mut place = |sign: char| {
        let at = rest.iter().take(FARTHEST_LETTER).position(|letter| letter.sign == sign)?;
        let (_, from) = rest.split_at_checked(at)?;
        let (found, after) = from.split_first()?;
        rest = after;
        Some(found.place)
    };
    text.lines()
        .map(|line| {
            let mut found = line.chars().filter(|sign| !sign.is_whitespace()).map(&mut place);
            let first = found.next().flatten();
            found.for_each(drop);
            first
        })
        .collect()
}

fn drawn(document: &PdfDocument<'_>, number: u32, longest: u16) -> Result<DrawnPage, ConvertFault> {
    let undrawn = |error: PdfiumError| ConvertFault::Refused(format!("{UNDRAWN}: {error:?}"));
    let index = i32::try_from(number).map_or(NO_PAGE, |number| number.saturating_sub(1));
    let page = document.pages().get(index).map_err(undrawn)?;
    fitting(page.width().value, page.height().value, longest)?;
    if times_painted(&page) > MOST_TIMES_PAINTED {
        return Err(ConvertFault::Refused(OVERPAINTED.to_owned()));
    }
    let drawn = page.render_with_config(&setting(&page, longest)).map_err(undrawn)?;
    let side = |pixels: i32| u32::try_from(pixels).unwrap_or_default();
    Ok(packed(number, side(drawn.width()), side(drawn.height()), &drawn.as_raw_bytes()))
}

fn setting(page: &PdfPage<'_>, longest: u16) -> PdfRenderConfig {
    let setting = PdfRenderConfig::new()
        .set_format(PdfBitmapFormat::BGR)
        .set_reverse_byte_order(true)
        .limit_render_image_cache_size(true);
    let longest = i32::from(longest);
    if page.width() > page.height() { setting.set_target_width(longest) } else { setting.set_target_height(longest) }
}

fn times_painted(page: &PdfPage<'_>) -> f32 {
    let whole = page.width().value * page.height().value;
    page.objects().iter().map(|object| painted(&object, 1.0, whole)).sum::<f32>() / whole
}

fn painted(object: &PdfPageObject<'_>, scale: f32, whole: f32) -> f32 {
    if let Some(drawing) = object.as_x_object_form_object() {
        let scale = drawing.matrix().map_or(scale, |placed| scale * placed.determinant().abs());
        return drawing.iter().map(|inner| painted(&inner, scale, whole)).sum();
    }
    object.bounds().map_or(0.0, |bounds| (bounds.width().value * bounds.height().value * scale).min(whole))
}

fn unread(error: &PdfiumError) -> ConvertFault {
    if matches!(error, PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError)) {
        return ConvertFault::Refused(LOCKED.to_owned());
    }
    ConvertFault::Refused(format!("{UNREADABLE}: {error:?}"))
}
