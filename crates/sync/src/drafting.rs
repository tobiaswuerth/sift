use sift_convert::{ConvertFault, woven};
use sift_core::fields::{FieldValue, HeldFields};
use sift_core::front_matter::{self, FrontMatter};
use sift_core::hash::ContentHash;
use sift_core::page::PageToRead;
use sift_core::text::{Converted, decoded};
use sift_index::segment::Derived;
use sift_proto::block::Piece;
use sift_proto::readout::{Body, Readout};
use sift_store::manifest::Conversion;

use crate::convert::{Format, drafted_as, format, native_text};
use crate::noting::Noting;
use crate::page_texts::PageTexts;
use crate::run::{Run, note_fields, skip};

const NOT_TEXT: &str = "is not text in UTF-8 or UTF-16: convert it to UTF-8";
const INSIDE_UNREAD: &str = "is not a format sift reads inside another file: unpack it";
const PAGES_LEFT_OUT: &str = "of the pages a model read, as their text would pass 32 MiB: split the file";

pub(crate) struct Parts {
    pub(crate) content: ContentHash,
    pub(crate) convert: Option<Conversion>,
    pub(crate) blocks: Vec<Piece>,
    pub(crate) fields: Vec<FieldValue>,
}

pub(crate) struct Native<'a> {
    pub(crate) content: ContentHash,
    pub(crate) convert: Option<Conversion>,
    pub(crate) format: Format,
    pub(crate) bytes: &'a [u8],
}

pub(crate) struct Inner<'a> {
    pub(crate) address: &'a str,
    pub(crate) content: ContentHash,
    pub(crate) convert: Option<Conversion>,
}

pub(crate) struct PagedParts {
    pub(crate) parts: Parts,
    pub(crate) to_read: Vec<PageToRead>,
}

pub(crate) enum PartsLaid {
    Text { converted: Converted, parts: Parts },
    Blocks(PagedParts),
}

pub(crate) fn native(run: &Run, path: &str, native: Native<'_>) -> Result<PartsLaid, ConvertFault> {
    let Native { content, convert, format, bytes } = native;
    let text = decoded(bytes).ok_or_else(|| ConvertFault::Refused(NOT_TEXT.to_owned()))?;
    let front = if matches!(format, Format::Markdown) { front_matter::read(&text) } else { Ok(FrontMatter::default()) };
    let front = front.unwrap_or_else(|fault| {
        skip(run, path.to_owned(), fault.to_string());
        FrontMatter::default()
    });
    let fields = told(run, path, front.fields);
    let converted = native_text(format, &text);
    Ok(PartsLaid::Text { converted, parts: Parts { content, convert, blocks: Vec::new(), fields } })
}

pub(crate) fn laid(run: &Run, inner: &Inner<'_>, readout: Readout) -> Result<PartsLaid, ConvertFault> {
    let Inner { address, content, convert } = inner;
    match readout.body {
        Body::Blocks(blocks) => {
            let fields = told(run, address, kept(&readout.fields));
            let parts = Parts { content: *content, convert: convert.clone(), blocks, fields };
            Ok(PartsLaid::Blocks(PagedParts { parts, to_read: readout.to_read }))
        }
        Body::Raw(bytes) => match format(&readout.name) {
            Some(Format::Records) | None => Err(ConvertFault::Refused(INSIDE_UNREAD.to_owned())),
            Some(format) => {
                native(run, address, Native { content: *content, convert: convert.clone(), format, bytes: &bytes })
            }
        },
        Body::Refused(reason) | Body::Unread(reason) => Err(ConvertFault::Refused(reason)),
    }
}

pub(crate) fn plain_draft(run: &Run, converted: Converted, parts: Parts) -> Derived {
    let Parts { content, convert, fields, .. } = parts;
    run.notes.note(content, Noting { fields: &fields, convert: convert.as_ref(), ..Noting::default() });
    drafted_as(content, converted, &fields, run.plan.policy, convert)
}

pub(crate) fn woven_draft(run: &Run, address: &str, parts: Parts, texts: PageTexts) -> Derived {
    let Parts { content, convert, blocks, fields } = parts;
    let PageTexts { file, records, left_out, lacking, .. } = texts;
    if left_out > 0 {
        skip(run, address.to_owned(), format!("is left without {left_out} {PAGES_LEFT_OUT}"));
    }
    let converted = sift_convert::converted(&woven(blocks, &file));
    run.notes.note(content, Noting { fields: &fields, records, owed: lacking, convert: convert.as_ref() });
    drafted_as(content, converted, &fields, run.plan.policy, convert)
}

pub(crate) fn told(run: &Run, address: &str, fields: HeldFields) -> Vec<FieldValue> {
    note_fields(run, address, 1, fields.dropped(), fields.first_dropped());
    fields.into_values()
}

pub(crate) fn kept(given: &[FieldValue]) -> HeldFields {
    let mut fields = HeldFields::default();
    for field in given.iter().filter(|field| !field.value.trim().is_empty()) {
        fields.hold(&field.name, &field.value);
    }
    fields
}
