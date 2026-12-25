use std::collections::BTreeMap;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::records::{PageOutcome, PagedDocument};
use sift_store::totals::{PageSum, PageTotals};
use sift_sync::PagesHeard;

use crate::reply::{
    MOST_DOCUMENTS_NAMED, ModelPages, PageCount, PagesByModel, PagesReading, PagesWaiting, Textless, TextlessDocument,
    UnreadDocument, UnreadPages,
};
use crate::turns::PagesTurn;

pub(crate) const NAMING_SPAN: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReaderChosen {
    None,
    One,
}

pub(crate) struct Naming<'a> {
    pub(crate) io: Io<'a>,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) until: Deadline,
}

pub(crate) struct PagesFound {
    pub(crate) textless: Textless,
    pub(crate) unread: UnreadPages,
}

pub(crate) fn pages_found(snapshot: &Snapshot, naming: &Naming<'_>) -> PagesFound {
    let (totals, whole) = (snapshot.manifest().totals, !snapshot.manifest().lacking);
    let mut found = PagesFound {
        textless: PageCount { whole, ..counted(totals.textless) },
        unread: PageCount { whole, ..counted(totals.unread) },
    };
    let fault = found.name(snapshot, naming).err().map(|failure| failure.to_string());
    found.textless.fault.clone_from(&fault);
    found.unread.fault = fault;
    found
}

pub(crate) fn pages_waiting(totals: &PageTotals, turn: Option<PagesTurn>, reader: ReaderChosen) -> PagesWaiting {
    let PageSum { documents, pages } = totals.waiting;
    let reading = match (reader, turn) {
        (ReaderChosen::None, _) if pages > 0 => PagesReading::Unset,
        (_, Some(PagesTurn::Underway(PagesHeard { at_work, tokens, .. }))) => {
            PagesReading::Underway { at_work, tokens }
        }
        (_, Some(PagesTurn::Due)) if pages > 0 => PagesReading::Next,
        (_, Some(PagesTurn::Over(Some(why)) | PagesTurn::Stepped { why: Some(why), .. }))
            if pages > 0 || totals.to_place.pages > 0 =>
        {
            PagesReading::Ended(why)
        }
        _ => PagesReading::Idle,
    };
    PagesWaiting { documents, pages, reading }
}

pub(crate) fn pages_by_model(snapshot: &Snapshot, naming: &Naming<'_>) -> PagesByModel {
    let PageTotals { read, cut, .. } = snapshot.manifest().totals;
    let mut counts: BTreeMap<ContentHash, u64> = BTreeMap::new();
    let walked = if read.saturating_add(cut) == 0 {
        Ok(())
    } else {
        snapshot.pages().documents(naming.io, &mut |document| {
            let records = snapshot.pages().records(naming.io, &document.content)?;
            for record in records.iter().filter(|record| matches!(record.outcome, PageOutcome::Read { .. })) {
                let count = counts.entry(record.by.model).or_default();
                *count = count.saturating_add(1);
            }
            Ok(!naming.until.passed(naming.clock))
        })
    };
    let whole = counts.values().copied().fold(0, u64::saturating_add) == read.saturating_add(cut);
    let models = counts.into_iter().map(|(model, pages)| ModelPages { model: model.to_string(), pages }).collect();
    let fault = walked.err().map(|failure| failure.to_string());
    PagesByModel { models, whole, fault }
}

const fn counted<D>(sum: PageSum) -> PageCount<D> {
    PageCount { documents: sum.documents, pages: sum.pages, named: Vec::new(), whole: true, fault: None }
}

fn unnamed<D>(count: &PageCount<D>) -> usize {
    let named = wide(count.named.len());
    if named < count.documents { MOST_DOCUMENTS_NAMED.saturating_sub(count.named.len()) } else { 0 }
}

impl PagesFound {
    fn name(&mut self, snapshot: &Snapshot, naming: &Naming<'_>) -> Result<(), Failure> {
        if unnamed(&self.textless) == 0 && unnamed(&self.unread) == 0 {
            return Ok(());
        }
        snapshot.pages().documents(naming.io, &mut |document| {
            self.name_holders(snapshot, naming.io, &document)?;
            let wanted = unnamed(&self.textless) > 0 || unnamed(&self.unread) > 0;
            Ok(wanted && !naming.until.passed(naming.clock))
        })
    }

    fn name_holders(&mut self, snapshot: &Snapshot, io: Io<'_>, document: &PagedDocument) -> Result<(), Failure> {
        let PagedDocument { content, pages, without, unread, ref cause, .. } = *document;
        let textless = if without > 0 { unnamed(&self.textless) } else { 0 };
        let missed = if unread > 0 { unnamed(&self.unread) } else { 0 };
        if textless.max(missed) == 0 {
            return Ok(());
        }
        let holders = snapshot.catalog().holders(io, &content, textless.max(missed))?;
        for path in holders.iter().take(textless) {
            self.textless.named.push(TextlessDocument { path: path.clone(), pages: pages.max(without), without });
        }
        for path in holders.into_iter().take(missed) {
            self.unread.named.push(UnreadDocument { path, pages: pages.max(unread), unread, cause: cause.clone() });
        }
        Ok(())
    }
}
