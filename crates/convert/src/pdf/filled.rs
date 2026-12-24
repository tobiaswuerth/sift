use pdfium_render::prelude::{
    PdfFormField, PdfFormFieldCommon, PdfFormFieldOption, PdfFormFieldOptions, PdfPage, PdfPageAnnotation,
    PdfPageAnnotationCommon, PdfPageRenderRotation,
};

use super::objects::{Sight, patch};
use crate::blocks::too_much_text;
use crate::fault::ConvertFault;
use crate::legibility::shown;
use crate::painting::Patch;
use crate::ticks::TickBox;

const MOST_FILLED: usize = 4 << 20;
const MOST_BOXES: usize = 1 << 10;
const MOST_OPTIONS: usize = 1 << 14;
const NOT_TICKED: &str = "Off";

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

pub(super) fn boxes(page: &PdfPage<'_>, whole: &Sight) -> Vec<TickBox> {
    if page.rotation().is_ok_and(|turn| turn != PdfPageRenderRotation::None) {
        return Vec::new();
    }
    let annotations = page.annotations().iter();
    annotations.filter_map(|annotation| tick(&annotation, whole)).take(MOST_BOXES).collect()
}

fn tick(annotation: &PdfPageAnnotation<'_>, whole: &Sight) -> Option<TickBox> {
    let field = annotation.as_widget_annotation()?.form_field()?;
    match field {
        PdfFormField::Checkbox(_) | PdfFormField::RadioButton(_) => {
            let ticked = field.appearance_stream()? != NOT_TICKED;
            visible(annotation, whole).map(|place| TickBox { place, ticked })
        }
        PdfFormField::PushButton(_)
        | PdfFormField::Text(_)
        | PdfFormField::ComboBox(_)
        | PdfFormField::ListBox(_)
        | PdfFormField::Signature(_)
        | PdfFormField::Unknown(_) => None,
    }
}

fn chosen(options: &PdfFormFieldOptions<'_>) -> Option<String> {
    let mut said = String::new();
    for option in options.iter().take(MOST_OPTIONS).filter(PdfFormFieldOption::is_set) {
        if !said.is_empty() {
            said.push_str(", ");
        }
        said.push_str(option.label().map_or("", String::as_str));
        if said.len() > MOST_FILLED {
            break;
        }
    }
    Some(said).filter(|said| !said.is_empty())
}

fn seen(annotation: &PdfPageAnnotation<'_>, whole: &Sight) -> Option<FilledText> {
    let place = visible(annotation, whole)?;
    typed(annotation).map(|typed| FilledText { place, typed })
}

fn visible(annotation: &PdfPageAnnotation<'_>, whole: &Sight) -> Option<Patch> {
    let place = annotation.bounds().map_or(None, |bounds| Some(whole.clip.shared(&patch(&bounds))))?;
    let hidden = annotation.is_hidden() || annotation.is_printable_but_not_viewable();
    let visible = !hidden && place.left < place.right && place.bottom < place.top;
    visible.then_some(place)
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
        PdfFormField::ListBox(field) => chosen(field.options()),
        PdfFormField::PushButton(_)
        | PdfFormField::Checkbox(_)
        | PdfFormField::RadioButton(_)
        | PdfFormField::Signature(_)
        | PdfFormField::Unknown(_) => None,
    }
}
