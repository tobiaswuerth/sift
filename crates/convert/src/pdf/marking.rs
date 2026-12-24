use std::collections::HashSet;

use pdfium_render::prelude::{
    PdfColor, PdfPage, PdfPageObject, PdfPageObjectCommon, PdfPageObjectsCommon, PdfPagePathObject, PdfPathFillMode,
    PdfPathSegments, PdfiumError,
};
use sift_core::hash::{ContentHash, Hashing};
use sift_core::num::wide;
use sift_core::page::PageArea;

use super::objects::{place, visit_page, whole};
use crate::covering::PictureCover;
use crate::figures::{DrawnMark, FigureSheet};
use crate::painting::Patch;
use crate::paragraphs::PrintedLetter;

const MOST_COMPARED: u64 = 256 << 20;
const MOST_DRAWN_APART: usize = 1 << 14;
const THIN_SHARE: f32 = 0.004;
const GROUND_SHARE: f32 = 0.75;
const BOX_SEGMENTS: u32 = 5;
const SHAPE_SEGMENTS: u32 = 32;
const NEAR_WHITE: u8 = 250;
const PALE: u8 = 200;

#[derive(Default)]
pub(super) struct KnownPictures {
    known: HashSet<ContentHash>,
    compared: u64,
}

impl KnownPictures {
    fn holds(&mut self, object: &PdfPageObject<'_>, patch: &Patch) -> bool {
        let Some(image) = object.as_image_object().filter(|_| self.compared < MOST_COMPARED) else { return false };
        let data = image.get_raw_image_data().unwrap_or_default();
        self.compared = self.compared.saturating_add(wide(data.len()));
        let mut hashing = Hashing::default();
        for edge in [patch.left, patch.bottom, patch.right, patch.top] {
            hashing.add(&edge.round().to_le_bytes());
        }
        hashing.add(&data);
        !self.known.insert(hashing.done())
    }
}

pub(super) fn pictured(page: &PdfPage<'_>) -> Result<bool, PdfiumError> {
    let whole = whole(page)?;
    let mut covering = PictureCover::of(whole.clip);
    visit_page(page, &whole, &mut |object, sight| {
        if object.as_image_object().is_some() {
            covering.cover(&place(object, sight));
        }
    });
    Ok(covering.mostly())
}

pub(super) fn figures(
    page: &PdfPage<'_>,
    letters: &[PrintedLetter],
    known: &mut KnownPictures,
) -> Result<Vec<PageArea>, PdfiumError> {
    if page.objects().len() > MOST_DRAWN_APART {
        return Ok(vec![PageArea::WHOLE]);
    }
    let whole = whole(page)?;
    let mut sheet = FigureSheet::of(whole.clip);
    for letter in letters {
        sheet.write(letter.place);
    }
    visit_page(page, &whole, &mut |object, sight| {
        let patch = place(object, sight);
        if let Some(mark) = mark(object, &patch, &whole.clip).filter(|_| !known.holds(object, &patch)) {
            sheet.mark(mark, &patch);
        }
    });
    Ok(sheet.figures())
}

fn mark(object: &PdfPageObject<'_>, patch: &Patch, page: &Patch) -> Option<DrawnMark> {
    if object.as_image_object().is_some() || object.as_shading_object().is_some() {
        return Some(DrawnMark::Picture);
    }
    let path_drawn = object.as_path_object().filter(|path| patch.size() <= page.size() * GROUND_SHARE && shows(path));
    let thin = patch.wide().min(patch.high()) <= page.longer() * THIN_SHARE;
    path_drawn.map(|path| if thin { DrawnMark::Plain } else { shaped(path) })
}

fn shaped(path: &PdfPagePathObject<'_>) -> DrawnMark {
    match path.segments().len() {
        segments if segments <= BOX_SEGMENTS && fills(path, PALE) => DrawnMark::Block,
        segments if segments <= BOX_SEGMENTS => DrawnMark::Plain,
        segments if segments <= SHAPE_SEGMENTS => DrawnMark::Shape,
        _ => DrawnMark::Trace,
    }
}

fn shows(path: &PdfPagePathObject<'_>) -> bool {
    path.is_stroked().unwrap_or(false) || fills(path, NEAR_WHITE)
}

fn fills(path: &PdfPagePathObject<'_>, pale: u8) -> bool {
    let coloured = |colour: PdfColor| colour.alpha() > 0 && colour.red().min(colour.green()).min(colour.blue()) < pale;
    path.fill_mode().is_ok_and(|mode| mode != PdfPathFillMode::None) && path.fill_color().is_ok_and(coloured)
}
