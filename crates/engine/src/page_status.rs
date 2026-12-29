use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_index::snapshot::Snapshot;
use sift_proto::reading::SCAN_LONGEST;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::records::{PageOutcome, PagedDocument, ReadBy};
use sift_store::totals::{PageSum, PageTotals};

use crate::fault::Fault;
use crate::job::{LivePages, Progress};
use crate::models::{PagesHindered, PagesRead};
use crate::page_reply::{ModelPages, PagesByModel, PagesKnown, PagesTold};
use crate::reading::{ReadingFacts, ReadingStage};
use crate::reply::{MOST_DOCUMENTS_NAMED, PageCount, Textless, TextlessDocument, UnreadDocument, UnreadPages};
use sift_search::answer::Scope;
use sift_sync::ReadingEnd;
use sift_sync::held_counted::{HeldCounted, HoldsCounting, held_counted};
use sift_sync::report::RecallCause;

pub(crate) const NAMING_SPAN: Duration = Duration::from_millis(250);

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

fn pages_by_model(snapshot: &Snapshot, naming: &Naming<'_>) -> PagesByModel {
    let PageTotals { read, cut, .. } = snapshot.manifest().totals;
    let mut counts: BTreeMap<ContentHash, u64> = BTreeMap::new();
    let walked = if read.saturating_add(cut) == 0 {
        Ok(())
    } else {
        snapshot.pages().documents(naming.io, &mut |document| {
            let records = snapshot.pages().records(naming.io, &document.content)?;
            for record in records.iter().filter(|record| matches!(record.outcome, PageOutcome::Read { .. })) {
                let count = counts.entry(record.by.readers).or_default();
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

pub(crate) struct PagesShown<'a> {
    pub(crate) scope: &'a Scope,
    pub(crate) readers: Option<&'a Result<Arc<PagesRead>, Fault>>,
    pub(crate) progress: &'a Progress,
    pub(crate) drawing: u64,
    pub(crate) hindrance: Option<&'a PagesHindered>,
}

pub(crate) fn pages_known(snapshot: &Snapshot, shown: &PagesShown<'_>, naming: &Naming<'_>) -> PagesKnown {
    let PageTotals { read, cut, refused, left_out, .. } = snapshot.manifest().totals;
    let mut by_model = pages_by_model(snapshot, naming);
    let told = if let LivePages::Heard(told) = &shown.progress.pages {
        PagesTold::clone(told)
    } else {
        let by = if let Some(Ok(pages)) = shown.readers { Some(pages) } else { None };
        let by = by.map(|pages| ReadBy { readers: pages.identity, longest: SCAN_LONGEST });
        let asked = HoldsCounting { by, drawing: shown.drawing, until: Some(naming.until) };
        let counted = held_counted(&shown.scope.collection, &asked);
        by_model.fault = by_model.fault.take().or_else(|| counted.as_ref().err().map(ToString::to_string));
        shown.between_syncs(counted.unwrap_or_default(), snapshot.manifest().totals.owed)
    };
    PagesKnown { told, read, cut, refused, left_out: left_out.pages, by_model }
}

impl PagesShown<'_> {
    fn ended_since(&self, set_now: ContentHash) -> Option<ReadingEnd> {
        let ReadingFacts { by, ended, .. } = &self.progress.settled;
        if (*by)? != set_now {
            return Some(ReadingEnd::Recalled(RecallCause::ModelReplaced));
        }
        ended.clone().filter(|end| *end != ReadingEnd::Recalled(RecallCause::ModelTakenOut))
    }

    fn between_syncs(&self, counted: HeldCounted, owed: PageSum) -> PagesTold {
        let HeldCounted { held, whole } = counted;
        let last = self.progress.last.as_ref().map_or_default(|last| last.pages.clone());
        let begins = matches!(self.progress.pages, LivePages::Unheard) && held.documents > 0;
        let (stage, ended) = match self.readers {
            None => (ReadingStage::Unset, None),
            Some(Err(why)) => (ReadingStage::Over, Some(ReadingEnd::Failed(why.to_string()))),
            Some(Ok(_)) if begins => (ReadingStage::Underway, None),
            Some(Ok(pages)) => (ReadingStage::Over, self.ended_since(pages.identity).filter(|_| held.documents > 0)),
        };
        let reading = ReadingFacts { stage, ended, hindrance: self.hindrance.cloned(), ..ReadingFacts::default() };
        let reading = reading.state(held, owed);
        PagesTold { held, at_most: !whole, owed, reading, taken_up: false, ..last }
    }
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
