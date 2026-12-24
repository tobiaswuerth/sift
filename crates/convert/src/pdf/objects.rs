use pdfium_render::prelude::{
    PdfClipPathSegments, PdfMatrix, PdfPage, PdfPageAnnotation, PdfPageAnnotationCommon, PdfPageObject,
    PdfPageObjectCommon, PdfPageObjectsCommon, PdfPathSegment, PdfPathSegments, PdfRect, PdfiumError,
};

use crate::painting::{Dot, Fit, Patch};

const MOST_CLIPS: usize = 16;
const MOST_CORNERS: u32 = 64;

pub(super) type ObjectVisit<'f> = &'f mut dyn FnMut(&PdfPageObject<'_>, &Sight);

pub(super) struct Sight {
    pub(super) placed: PdfMatrix,
    pub(super) clip: Patch,
    pub(super) page: f32,
}

pub(super) fn whole(page: &PdfPage<'_>) -> Result<Sight, PdfiumError> {
    let clip = patch(&page.boundaries().bounding()?.bounds);
    Ok(Sight { placed: PdfMatrix::IDENTITY, clip, page: clip.longer() })
}

pub(super) fn visit_page(page: &PdfPage<'_>, whole: &Sight, found: ObjectVisit<'_>) {
    page.objects().iter().for_each(|object| visit(&object, whole, found));
    page.annotations().iter().for_each(|annotation| visit_stamp(&annotation, whole, found));
}

fn visit(object: &PdfPageObject<'_>, sight: &Sight, found: ObjectVisit<'_>) {
    let clip = clipped(object, sight);
    let Some(drawing) = object.as_x_object_form_object() else { return found(object, &Sight { clip, ..*sight }) };
    let placed = drawing.matrix().map_or(sight.placed, |matrix| matrix.multiply(sight.placed));
    drawing.iter().for_each(|held| visit(&held, &Sight { placed, clip, ..*sight }, found));
}

pub(super) fn place(object: &PdfPageObject<'_>, sight: &Sight) -> Patch {
    let bounds = object.bounds().map_or(sight.clip, |bounds| patch(&bounds.to_rect().transform(sight.placed)));
    sight.clip.shared(&bounds)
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

pub(super) const fn patch(rect: &PdfRect) -> Patch {
    Patch { left: rect.left().value, bottom: rect.bottom().value, right: rect.right().value, top: rect.top().value }
}

pub(super) fn dot(segment: &PdfPathSegment<'_>, placed: PdfMatrix) -> Dot {
    let (x, y) = segment.point();
    let (x, y) = placed.apply_to_points(x, y);
    Dot { x: x.value, y: y.value }
}
