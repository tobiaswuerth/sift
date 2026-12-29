use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use sift_convert::ConverterKind;
use sift_core::fields::{
    FieldValue, PAGES, PAGES_UNREAD, PAGES_WITHOUT_TEXT, PICTURES_LEFT_OUT, UNREAD_CAUSE, counted,
};
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::wide;
use sift_index::snapshot::{Part, Snapshot};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::Conversion;
use sift_store::records::{PageOutcome, PageRecord, PagedDocument};

use crate::trials::conversion;

pub(crate) struct NotedPages {
    pub(crate) document: PagedDocument,
    pub(crate) records: Vec<PageRecord>,
}

#[derive(Default)]
pub(crate) struct Noting<'a> {
    pub(crate) fields: &'a [FieldValue],
    pub(crate) records: Vec<PageRecord>,
    pub(crate) owed: u64,
    pub(crate) convert: Option<&'a Conversion>,
}

#[derive(Default)]
pub(crate) struct PageNotes {
    held: Mutex<HashMap<ContentHash, NotedPages>>,
}

fn paged(content: ContentHash, fields: &[FieldValue], convert: Option<&Conversion>) -> Option<PagedDocument> {
    let [pages, without, unread] = [PAGES, PAGES_WITHOUT_TEXT, PAGES_UNREAD].map(|name| counted(fields, name));
    let converted = if convert.is_some() { pages } else { 0 };
    if converted.max(without).max(unread) == 0 {
        return None;
    }
    let cause = fields.iter().find(|field| field.name == UNREAD_CAUSE).filter(|_| unread > 0);
    let cause = cause.map_or_else(String::new, |field| field.value.clone());
    let left_out = counted(fields, PICTURES_LEFT_OUT);
    Some(PagedDocument { content, pages, without, unread, cause, left_out, ..PagedDocument::default() })
}

impl PageNotes {
    pub(crate) fn note(&self, content: ContentHash, noting: Noting<'_>) {
        let Noting { fields, records, owed, convert } = noting;
        let bare = (owed > 0 || !records.is_empty()).then(|| PagedDocument { content, ..PagedDocument::default() });
        let Some(document) = paged(content, fields, convert).or(bare) else { return };
        let refused = records.iter().filter(|record| matches!(record.outcome, PageOutcome::Refused { .. }));
        let refused_by = refused.map(|record| record.by.readers).find(|readers| *readers != ContentHash::default());
        let document = PagedDocument { owed, refused_by, ..document.told(&records) };
        locked(&self.held).insert(content, NotedPages { document, records });
    }

    pub(crate) fn take(&self, contents: &HashSet<ContentHash>) -> Vec<NotedPages> {
        let mut held = locked(&self.held);
        contents.iter().filter_map(|content| held.remove(content)).collect()
    }
}

pub(crate) fn accounted(
    io: Io<'_>,
    snapshot: &Snapshot,
    part: &Part,
    number: u32,
    kind: Option<&ConverterKind>,
) -> Result<bool, Failure> {
    let texts = &part.opened.texts;
    let Some(content) = texts.content(io, number)?.filter(|content| !content.fields.is_empty()) else {
        return Ok(true);
    };
    if paged(content.hash, &texts.fields(io, &content)?, kind.map(conversion).as_ref()).is_none() {
        return Ok(true);
    }
    let Some(document) = snapshot.pages().document(io, &content.hash)? else { return Ok(false) };
    let told = document.read.saturating_add(document.cut).saturating_add(document.refused);
    let records = snapshot.pages().records(io, &content.hash)?;
    Ok(wide(records.len()) >= told)
}
