use pdfium_render::prelude::{
    PdfBitmapFormat, PdfDocument, PdfMatrix, PdfPage, PdfPageObject, PdfPageObjectCommon, PdfPagePathObject,
    PdfPathFillMode, PdfPathSegmentType, PdfPathSegments, PdfPoints, PdfRect, PdfRenderConfig, PdfiumError,
};
use sift_core::page::PageView;
use sift_proto::page::DrawnPage;

use super::objects::{Sight, dot, place, visit_page, whole};
use super::reasons::reason;
use crate::drawing::{fitting, largest, packed};
use crate::fault::ConvertFault;
use crate::painting::{Contour, Patch};

const NO_INDEX: i32 = -1;
const MOST_TIMES_PAINTED: f32 = 1024.0;
const OVERPAINTED: &str = "paints its area more than 1,024 times over";
const UNDRAWN: &str = "cannot be drawn";
const FIGURE_DOTS: f32 = 200.0;
const POINTS_AN_INCH: f32 = 72.0;

pub(super) fn drawn(document: &PdfDocument<'_>, view: &PageView, longest: u16) -> Result<DrawnPage, ConvertFault> {
    let index = i32::try_from(view.page).map_or(NO_INDEX, |number| number.saturating_sub(1));
    let mut page = document.pages().get(index).map_err(|error| undrawn(&error))?;
    if view.part == 0 {
        return shown(&page, view, longest);
    }
    let all = whole(&page).map_err(|error| undrawn(&error))?.clip;
    page.boundaries_mut().set_crop(cut(&all.part(view.area))).map_err(|error| undrawn(&error))?;
    let part = shown(&page, view, sharp(&page, longest));
    page.boundaries_mut().set_crop(cut(&all)).map_err(|error| undrawn(&error))?;
    part
}

fn undrawn(error: &PdfiumError) -> ConvertFault {
    ConvertFault::Refused(format!("{UNDRAWN}: {}", reason(error)))
}

fn shown(page: &PdfPage<'_>, view: &PageView, longest: u16) -> Result<DrawnPage, ConvertFault> {
    let longest = fitting(page.width().value, page.height().value, longest)?;
    if times_painted(page).map_err(|error| undrawn(&error))? > MOST_TIMES_PAINTED {
        return Err(ConvertFault::Refused(OVERPAINTED.to_owned()));
    }
    let drawn = page.render_with_config(&setting(page, longest)).map_err(|error| undrawn(&error))?;
    let side = |pixels: i32| u32::try_from(pixels).unwrap_or_default();
    Ok(packed(view, side(drawn.width()), side(drawn.height()), &drawn.as_raw_bytes()))
}

fn cut(area: &Patch) -> PdfRect {
    let [bottom, left, top, right] = [area.bottom, area.left, area.top, area.right].map(PdfPoints::new);
    PdfRect::new(bottom, left, top, right)
}

fn sharp(page: &PdfPage<'_>, longest: u16) -> u16 {
    let wanted = page.width().value.max(page.height().value) * FIGURE_DOTS / POINTS_AN_INCH;
    largest(longest, |side| f32::from(side) <= wanted).max(1)
}

fn setting(page: &PdfPage<'_>, longest: u16) -> PdfRenderConfig {
    let setting = PdfRenderConfig::new()
        .set_format(PdfBitmapFormat::BGR)
        .set_reverse_byte_order(true)
        .limit_render_image_cache_size(true);
    let longest = i32::from(longest);
    if page.width() > page.height() { setting.set_target_width(longest) } else { setting.set_target_height(longest) }
}

fn times_painted(page: &PdfPage<'_>) -> Result<f32, PdfiumError> {
    let whole = whole(page)?;
    let mut drawn = 0.0;
    visit_page(page, &whole, &mut |object, sight| drawn += painted(object, sight));
    Ok(drawn / whole.clip.size())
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
