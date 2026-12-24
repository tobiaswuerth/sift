mod reasons;
mod objects;
mod drawing;
mod marking;
mod filled;

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

use pdfium_render::prelude::{
    PdfBookmark, PdfDocument, PdfDocumentMetadataTagType, PdfPage, PdfPageAnnotationCommon, PdfPageObjectsCommon,
    PdfPageTextChar, PdfPageTextRenderMode, PdfRect, Pdfium, PdfiumError,
};
use sift_core::fields::{FieldValue, PICTURES_LEFT_OUT};
use sift_core::num::{at, thin};
use sift_core::page::{PageArea, PageToRead, PageView, ReadingCause};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::page::{MOST_FIGURES_A_FILE, MOST_PAGES, PagesWanted};
use sift_proto::readout::{Body, Readout};

use self::drawing::drawn;
use self::filled::{boxes, filled};
use self::marking::{KnownPictures, figures, pictured};
use self::objects::whole;
use self::reasons::{UNREADABLE, reason, unread};
use crate::blocks::Blocks;
use crate::captions::{lines_above, tracts_above};
use crate::drawing::{GivePage, give_each};
use crate::fault::ConvertFault;
use crate::fields::{field, legible};
use crate::legibility::{Doubt, LINE_END_HYPHEN, LetterCount, PageLetter, no_writing, sampled, shown};
use crate::outline::{Titled, Tract, sectioned};
use crate::pages::{LostPage, TOO_MANY_PAGES, counted, gap};
use crate::paragraphs::{LinePlace, PrintedLetter, parted, printed_lines};
use crate::ticks::ticked;

const NO_LIBRARY: &str = "cannot be read without sift's PDF library: put it beside sift-convert";
const MOST_TITLES: usize = 1 << 12;
const DEEPEST: u8 = 6;
const NO_PAGE: i32 = -1;
const MOST_SET_TEXT: usize = 1 << 16;
const MOST_FIGURES_A_PAGE: usize = 8;

struct PdfFile<'a> {
    document: PdfDocument<'a>,
    count: u32,
}

struct ReadPage {
    text: String,
    filled: Result<Vec<String>, ConvertFault>,
    cause: Option<ReadingCause>,
    figures: Vec<StandingFigure>,
}

struct StandingFigure {
    area: PageArea,
    lines_above: usize,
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
        let path = self.path.as_deref().ok_or_else(|| ConvertFault::Unreachable(NO_LIBRARY.to_owned()))?;
        let opened = match Pdfium::bind_to_library(path) {
            Ok(bound) => Pdfium::new(bound),
            Err(PdfiumError::PdfiumLibraryBindingsAlreadyInitialized) => Pdfium::default(),
            Err(error) => return Err(ConvertFault::Unreachable(format!("{NO_LIBRARY} ({error})"))),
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
        let (mut blocks, mut bare, mut lost) = (Blocks::default(), 0_u32, Vec::new());
        let (mut wanted, mut known) = (FileToRead::default(), KnownPictures::default());
        let named = headings(&document, &mut blocks)?;
        let mut outline = outline(&document);
        for (number, index) in (1..=count).zip(0_i32..) {
            let read = match pages.get(index).and_then(|page| read_page(&page, &mut known)) {
                Ok(page) => page,
                Err(cause) => {
                    lost.push(LostPage { number, cause: reason(&cause) });
                    ReadPage { text: String::new(), filled: Ok(Vec::new()), cause: None, figures: Vec::new() }
                }
            };
            let tracts = sectioned(&read.text, &outline.remove(&number).unwrap_or_default());
            wanted.page(number, &read, &tracts);
            for tract in tracts {
                blocks.push(tract.kind, &tract.text, Place::Page(number))?;
            }
            let filled = read.filled?;
            for text in &filled {
                blocks.push(Kind::Paragraph, text, Place::Page(number))?;
            }
            bare = bare.saturating_add(u32::from(read.text.trim().is_empty() && filled.is_empty()));
        }
        if let Some(first) = lost.first().filter(|_| thin(lost.len()) == count) {
            let told = format!("{UNREADABLE}: none of its {count} pages can be loaded ({})", first.cause);
            return Err(ConvertFault::Refused(told));
        }
        let without_text = bare.saturating_sub(thin(lost.len()));
        Ok(Readout {
            name: String::new(),
            fields: named.into_iter().chain(counted(count, without_text, &lost)).chain(wanted.told()).collect(),
            body: Body::Blocks(gap(&lost, count, "PDF").into_iter().chain(blocks.finish()).collect()),
            to_read: wanted.views,
            source: None,
        })
    }

    pub(crate) fn draw(
        &mut self,
        bytes: &[u8],
        wanted: &PagesWanted,
        give: &mut GivePage<'_>,
    ) -> Result<(), ConvertFault> {
        let PdfFile { document, .. } = self.document(bytes)?;
        give_each(wanted, give, |view| drawn(&document, view, wanted.longest));
        Ok(())
    }
}

#[derive(Default)]
struct FileToRead {
    views: Vec<PageToRead>,
    figures: u32,
    left_out: u32,
}

impl FileToRead {
    fn page(&mut self, page: u32, read: &ReadPage, tracts: &[Tract]) {
        self.views.extend(read.cause.map(|cause| PageToRead::whole(page, cause)));
        let room = at(MOST_FIGURES_A_FILE.saturating_sub(self.figures)).min(MOST_FIGURES_A_PAGE);
        for (part, figure) in (1..).zip(read.figures.iter().take(room)) {
            let view = PageView { page, part, area: figure.area };
            let above = tracts_above(tracts, figure.lines_above);
            self.views.push(PageToRead { view, cause: ReadingCause::Figure, above });
        }
        let found = read.figures.len();
        self.figures = self.figures.saturating_add(thin(found.min(room)));
        self.left_out = self.left_out.saturating_add(thin(found.saturating_sub(room)));
    }

    fn told(&self) -> Option<FieldValue> {
        field(PICTURES_LEFT_OUT, &self.left_out.to_string()).filter(|_| self.left_out > 0)
    }
}

fn headings(document: &PdfDocument<'_>, blocks: &mut Blocks) -> Result<Vec<FieldValue>, ConvertFault> {
    let mut fields = Vec::new();
    let (title, author) = (PdfDocumentMetadataTagType::Title, PdfDocumentMetadataTagType::Author);
    for (tag, name, label) in [(title, "title", "Title"), (author, "author", "Author")] {
        let said = document.metadata().get(tag).map_or_else(String::new, |held| legible(held.value()));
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

fn read_page(page: &PdfPage<'_>, known: &mut KnownPictures) -> Result<ReadPage, PdfiumError> {
    let text = page.text()?;
    let (bounds, whole) = (page.boundaries().bounding()?.bounds, whole(page)?);
    let seen = shown(&text.inside_rect(bounds));
    let chars = text.chars();
    let letters: Vec<PdfPageTextChar<'_>> = chars.iter().collect();
    let doubt = doubted(&letters, &seen);
    let mut count = LetterCount::among(letters.len());
    let set = doubt.any() || seen.len() <= MOST_SET_TEXT;
    let printed = if set { printed(&letters, &bounds, &doubt, &mut count) } else { Vec::new() };
    let cause = cause(page, &if doubt.any() { count } else { LetterCount::of(&seen) })?;
    let boxes = if seen.len() > MOST_SET_TEXT { Vec::new() } else { boxes(page, &whole) };
    let lines = printed_lines(&seen, &printed);
    let seen = ticked(seen, &printed, &boxes);
    let standing = |area| StandingFigure { area, lines_above: lines_above(area, &whole.clip, &seen, &lines) };
    let figures =
        if cause.is_some() { Vec::new() } else { figures(page, &printed, known)?.into_iter().map(standing).collect() };
    let written = if seen.is_empty() {
        shown(&letters.iter().filter_map(PdfPageTextChar::unicode_char).collect::<String>())
    } else if seen.len() > MOST_SET_TEXT {
        seen
    } else {
        parted(&seen, &lines)
    };
    Ok(ReadPage { text: written, filled: filled(page, &whole), cause, figures })
}

fn cause(page: &PdfPage<'_>, letters: &LetterCount) -> Result<Option<ReadingCause>, PdfiumError> {
    match letters.cause() {
        Some(ReadingCause::Wordless) if !draws(page) => Ok(None),
        None if letters.are_hardly_any() && pictured(page)? => Ok(Some(ReadingCause::Pictured)),
        found => Ok(found),
    }
}

fn doubted(letters: &[PdfPageTextChar<'_>], seen: &str) -> Doubt {
    let cropped = letters.len() > seen.chars().count().saturating_mul(2);
    Doubt {
        garbled: cropped || sampled(letters).flatten().any(garbled),
        unseen: cropped || sampled(letters).filter_map(<[_]>::first).any(unseen),
    }
}

fn garbled(letter: &PdfPageTextChar<'_>) -> bool {
    sign(letter).is_some_and(no_writing) || letter.has_unicode_map_error().is_ok_and(|named| !named)
}

fn unseen(letter: &PdfPageTextChar<'_>) -> bool {
    letter.render_mode().is_ok_and(|mode| mode == PdfPageTextRenderMode::Invisible)
}

fn sign(letter: &PdfPageTextChar<'_>) -> Option<char> {
    letter.unicode_char().map(|sign| if sign == LINE_END_HYPHEN { '-' } else { sign })
}

fn draws(page: &PdfPage<'_>) -> bool {
    page.objects().iter().any(|object| object.as_text_object().is_none())
        || page.annotations().iter().any(|annotation| !annotation.is_hidden() && !annotation.objects().is_empty())
}

fn printed(
    letters: &[PdfPageTextChar<'_>],
    bounds: &PdfRect,
    doubt: &Doubt,
    count: &mut LetterCount,
) -> Vec<PrintedLetter> {
    let mut printed = |letter: &PdfPageTextChar<'_>| {
        let sign = sign(letter);
        if sign.is_some_and(char::is_whitespace) {
            return None;
        }
        letter.origin().map_or(None, |(left, baseline)| {
            if !bounds.contains(left, baseline) {
                return None;
            }
            if doubt.any() {
                let unseen = doubt.unseen && !count.surely_unseen() && unseen(letter);
                count.add(&PageLetter { garbled: doubt.garbled && garbled(letter), unseen });
            }
            sign.map(|sign| PrintedLetter { sign, place: LinePlace { left: left.value, baseline: baseline.value } })
        })
    };
    letters.iter().filter_map(&mut printed).collect()
}
