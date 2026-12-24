use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

use pdfium_render::prelude::{
    PdfBitmapFormat, PdfBookmark, PdfClipPathSegments, PdfDocument, PdfDocumentMetadataTagType, PdfMatrix, PdfPage,
    PdfPageAnnotation, PdfPageAnnotationCommon, PdfPageObject, PdfPageObjectCommon, PdfPageObjectsCommon,
    PdfPagePathObject, PdfPageTextChar, PdfPageTextRenderMode, PdfPathFillMode, PdfPathSegment, PdfPathSegmentType,
    PdfPathSegments, PdfRect, PdfRenderConfig, Pdfium, PdfiumError, PdfiumInternalError,
};
use sift_core::fields::FieldValue;
use sift_core::num::thin;
use sift_core::page::{PageToRead, ReadingCause};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::page::{DrawnPage, MOST_PAGES, PagesWanted};
use sift_proto::readout::{Body, Readout};

use crate::blocks::Blocks;
use crate::covering::PictureCover;
use crate::drawing::{GivePage, fitting, give_each, packed};
use crate::fault::{ConvertFault, LOCKED};
use crate::fields::{field, legible};
use crate::legibility::{Doubt, LINE_END_HYPHEN, LetterCount, PageLetter, no_writing, sampled, shown};
use crate::outline::{Titled, sectioned};
use crate::pages::{LostPage, TOO_MANY_PAGES, counted, gap};
use crate::painting::{Contour, Dot, Fit, Patch};
use crate::paragraphs::{LinePlace, PrintedLetter, parted, places};

const NO_LIBRARY: &str = "cannot be read without sift's PDF library: put it beside sift-convert";
const MOST_TITLES: usize = 1 << 12;
const DEEPEST: u8 = 6;
const NO_PAGE: i32 = -1;
const UNEXPLAINED: &str = "the PDF library gives no reason";
const UNREADABLE: &str = "is not a PDF that can be read";
const MOST_SET_TEXT: usize = 1 << 16;
const MOST_TIMES_PAINTED: f32 = 1024.0;
const MOST_CLIPS: usize = 16;
const MOST_CORNERS: u32 = 64;
const OVERPAINTED: &str = "paints its area more than 1,024 times over";
const UNDRAWN: &str = "cannot be drawn";

type ObjectVisit<'f> = &'f mut dyn FnMut(&PdfPageObject<'_>, &Sight);

struct Sight {
    placed: PdfMatrix,
    clip: Patch,
    page: f32,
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
                    lost.push(LostPage { number, cause: reason(&cause) });
                    ReadPage { text: String::new(), cause: None }
                }
            };
            to_read.extend(cause.map(|cause| PageToRead { number, cause }));
            for tract in sectioned(&text, &outline.remove(&number).unwrap_or_default()) {
                blocks.push(tract.kind, &tract.text, Place::Page(number))?;
            }
            bare = bare.saturating_add(u32::from(text.trim().is_empty()));
        }
        if let Some(first) = lost.first().filter(|_| thin(lost.len()) == count) {
            let told = format!("{UNREADABLE}: none of its {count} pages can be loaded ({})", first.cause);
            return Err(ConvertFault::Refused(told));
        }
        let without_text = bare.saturating_sub(thin(lost.len()));
        Ok(Readout {
            name: String::new(),
            fields: named.into_iter().chain(counted(count, without_text, &lost)).collect(),
            body: Body::Blocks(gap(&lost, count, "PDF").into_iter().chain(blocks.finish()).collect()),
            to_read,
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
        give_each(wanted, give, |number| drawn(&document, number, wanted.longest));
        Ok(())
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

fn read_page(page: &PdfPage<'_>) -> Result<ReadPage, PdfiumError> {
    let text = page.text()?;
    let bounds = page.boundaries().bounding()?.bounds;
    let seen = shown(&text.inside_rect(bounds));
    let chars = text.chars();
    let letters: Vec<PdfPageTextChar<'_>> = chars.iter().collect();
    let doubt = doubted(&letters, &seen);
    let mut count = LetterCount::among(letters.len());
    let set = doubt.any() || seen.len() <= MOST_SET_TEXT;
    let printed = if set { printed(&letters, &bounds, &doubt, &mut count) } else { Vec::new() };
    let cause = cause(page, &if doubt.any() { count } else { LetterCount::of(&seen) })?;
    let written = if seen.is_empty() {
        shown(&letters.iter().filter_map(PdfPageTextChar::unicode_char).collect::<String>())
    } else if seen.len() > MOST_SET_TEXT {
        seen
    } else {
        parted(&seen, &places(&seen, &printed))
    };
    Ok(ReadPage { text: written, cause })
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

fn drawn(document: &PdfDocument<'_>, number: u32, longest: u16) -> Result<DrawnPage, ConvertFault> {
    let undrawn = |error: PdfiumError| ConvertFault::Refused(format!("{UNDRAWN}: {}", reason(&error)));
    let index = i32::try_from(number).map_or(NO_PAGE, |number| number.saturating_sub(1));
    let page = document.pages().get(index).map_err(undrawn)?;
    fitting(page.width().value, page.height().value, longest)?;
    if times_painted(&page).map_err(undrawn)? > MOST_TIMES_PAINTED {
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

fn pictured(page: &PdfPage<'_>) -> Result<bool, PdfiumError> {
    let whole = whole(page)?;
    let mut covering = PictureCover::of(whole.clip);
    visit_page(page, &whole, &mut |object, sight| {
        if object.as_image_object().is_some() {
            covering.cover(&place(object, sight));
        }
    });
    Ok(covering.mostly())
}

fn times_painted(page: &PdfPage<'_>) -> Result<f32, PdfiumError> {
    let whole = whole(page)?;
    let mut drawn = 0.0;
    visit_page(page, &whole, &mut |object, sight| drawn += painted(object, sight));
    Ok(drawn / whole.clip.size())
}

fn whole(page: &PdfPage<'_>) -> Result<Sight, PdfiumError> {
    let clip = patch(&page.boundaries().bounding()?.bounds);
    Ok(Sight { placed: PdfMatrix::IDENTITY, clip, page: clip.longer() })
}

fn visit_page(page: &PdfPage<'_>, whole: &Sight, found: ObjectVisit<'_>) {
    page.objects().iter().for_each(|object| visit(&object, whole, found));
    page.annotations().iter().for_each(|annotation| visit_stamp(&annotation, whole, found));
}

fn visit(object: &PdfPageObject<'_>, sight: &Sight, found: ObjectVisit<'_>) {
    let clip = clipped(object, sight);
    let Some(drawing) = object.as_x_object_form_object() else { return found(object, &Sight { clip, ..*sight }) };
    let placed = drawing.matrix().map_or(sight.placed, |matrix| matrix.multiply(sight.placed));
    drawing.iter().for_each(|held| visit(&held, &Sight { placed, clip, ..*sight }, found));
}

fn place(object: &PdfPageObject<'_>, sight: &Sight) -> Patch {
    let bounds = object.bounds().map_or(sight.clip, |bounds| patch(&bounds.to_rect().transform(sight.placed)));
    sight.clip.shared(&bounds)
}

fn painted(object: &PdfPageObject<'_>, sight: &Sight) -> f32 {
    let covered = place(object, sight).size();
    object.as_path_object().map_or(covered, |path| outlined(path, covered, sight))
}

fn outlined(path: &PdfPagePathObject<'_>, covered: f32, sight: &Sight) -> f32 {
    let placed = path.matrix().map_or(sight.placed, |matrix| matrix.multiply(sight.placed));
    let filled = path.fill_mode().is_ok_and(|mode| mode != PdfPathFillMode::None);
    let edge = Contour::edge(&sight.clip, sight.page);
    let inside = if filled { covered.max(traced(path, placed, edge)) } else { 0.0 };
    if !path.is_stroked().unwrap_or(true) {
        return inside;
    }
    let stretched = placed.a().hypot(placed.b()).max(placed.c().hypot(placed.d()));
    let width = path.stroke_width().map_or(0.0, |width| width.value * stretched);
    inside + traced(path, placed, Contour::line(&sight.clip, width, sight.page))
}

fn traced(path: &PdfPagePathObject<'_>, placed: PdfMatrix, mut contour: Contour) -> f32 {
    let segments = path.segments();
    for segment in segments.iter() {
        let to = dot(&segment, placed);
        if segment.segment_type() == PdfPathSegmentType::MoveTo {
            contour.begin(to);
        } else {
            contour.draw(to);
        }
        if segment.is_close() {
            contour.close();
        }
    }
    contour.painted()
}

fn clipped(object: &PdfPageObject<'_>, sight: &Sight) -> Patch {
    let Some(clip) = object.get_clip_path() else { return sight.clip };
    let innermost = clip.iter().skip(usize::from(clip.len()).saturating_sub(MOST_CLIPS));
    let boxes = innermost.filter(|path| path.len() <= MOST_CORNERS).filter_map(|path| boxed(&path, sight.placed));
    boxes.fold(sight.clip, |left, boxed| left.shared(&boxed))
}

fn boxed(path: &PdfClipPathSegments<'_>, placed: PdfMatrix) -> Option<Patch> {
    path.iter().map(|corner| Patch::at(dot(&corner, placed))).reduce(|all, corner| all.around(&corner))
}

fn visit_stamp(annotation: &PdfPageAnnotation<'_>, page: &Sight, found: ObjectVisit<'_>) {
    let objects = annotation.objects();
    let bounds = |object: PdfPageObject<'_>| object.bounds().map_or(None, |bounds| Some(patch(&bounds.to_rect())));
    let frame = objects.iter().filter_map(bounds).reduce(|all, one| all.around(&one));
    let (Some(frame), Ok(place), false) = (frame, annotation.bounds(), annotation.is_hidden()) else { return };
    let place = patch(&place);
    let Fit { across, up, right, higher } = frame.fitted(&place);
    let placed = PdfMatrix::new(across, 0.0, 0.0, up, right, higher);
    let sight = Sight { placed, clip: page.clip.shared(&place), page: page.page };
    objects.iter().for_each(|object| visit(&object, &sight, found));
}

const fn patch(rect: &PdfRect) -> Patch {
    Patch { left: rect.left().value, bottom: rect.bottom().value, right: rect.right().value, top: rect.top().value }
}

fn dot(segment: &PdfPathSegment<'_>, placed: PdfMatrix) -> Dot {
    let (x, y) = segment.point();
    let (x, y) = placed.apply_to_points(x, y);
    Dot { x: x.value, y: y.value }
}

fn unread(error: &PdfiumError) -> ConvertFault {
    if matches!(error, PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError)) {
        return ConvertFault::Refused(LOCKED.to_owned());
    }
    ConvertFault::Refused(format!("{UNREADABLE}: {}", reason(error)))
}

fn reason(error: &PdfiumError) -> String {
    if matches!(error, PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::Unknown)) {
        return UNEXPLAINED.to_owned();
    }
    format!("{error:?}")
}
