use pdfium_render::prelude::{PdfFormField, PdfPage, PdfPageAnnotation, PdfPageAnnotationCommon};

use super::objects::{Sight, patch};
use crate::blocks::too_much_text;
use crate::fault::ConvertFault;
use crate::legibility::shown;
use crate::painting::Patch;

const MOST_FILLED: usize = 4 << 20;

struct FilledText {
    place: Patch,
    typed: String,
}

pub(super) fn filled(page: &PdfPage<'_>, whole: &Sight) -> Result<Vec<String>, ConvertFault> {
    let (mut found, mut bytes) = (Vec::new(), 0_usize);
    for filled in page.annotations().iter().filter_map(|annotation| seen(&annotation, whole)) {
        bytes = bytes.saturating_add(filled.typed.len());
        if bytes > MOST_FILLED {
            return Err(too_much_text());
        }
        found.push(filled);
    }
    found.sort_by(|one, other| {
        other.place.top.total_cmp(&one.place.top).then_with(|| one.place.left.total_cmp(&other.place.left))
    });
    Ok(found.iter().map(|filled| lines(&filled.typed)).filter(|text| !text.is_empty()).collect())
}

fn seen(annotation: &PdfPageAnnotation<'_>, whole: &Sight) -> Option<FilledText> {
    let place = annotation.bounds().map_or(None, |bounds| Some(whole.clip.shared(&patch(&bounds))))?;
    let hidden = annotation.is_hidden() || annotation.is_printable_but_not_viewable();
    let visible = !hidden && place.left < place.right && place.bottom < place.top;
    if visible { typed(annotation).map(|typed| FilledText { place, typed }) } else { None }
}

fn lines(typed: &str) -> String {
    let lines: Vec<&str> = typed.split(['\r', '\n']).map(str::trim).filter(|line| !line.is_empty()).collect();
    shown(&lines.join("\n"))
}

fn typed(annotation: &PdfPageAnnotation<'_>) -> Option<String> {
    if annotation.as_free_text_annotation().is_some() {
        return annotation.contents();
    }
    match annotation.as_widget_annotation()?.form_field()? {
        PdfFormField::Text(field) if field.is_password() => None,
        PdfFormField::Text(field) => field.value(),
        PdfFormField::ComboBox(field) => field.value(),
        PdfFormField::ListBox(field) => field.value(),
        PdfFormField::PushButton(_)
        | PdfFormField::Checkbox(_)
        | PdfFormField::RadioButton(_)
        | PdfFormField::Signature(_)
        | PdfFormField::Unknown(_) => None,
    }
}
