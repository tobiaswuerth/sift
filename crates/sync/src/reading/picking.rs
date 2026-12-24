use std::collections::{HashSet, VecDeque};
use std::ops::RangeInclusive;
use std::sync::atomic::AtomicU32;
use std::sync::{Arc, Mutex};

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::page::PageView;
use sift_index::collection::Collection;
use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::pages::shortest;
use sift_store::records::{PageOutcome, PagedDocument, ReadBy};

use crate::placing::{PageHolder, holders};

const PICKED_AT_ONCE: usize = 1 << 10;
const MOST_WINDOW: usize = 8;

pub(super) struct PageFile {
    pub(super) content: ContentHash,
    pub(super) holders: Vec<PageHolder>,
    pub(super) stops: AtomicU32,
}

pub(super) struct PlannedFile {
    pub(super) file: Arc<PageFile>,
    waiting: VecDeque<RangeInclusive<u32>>,
    figures: VecDeque<PageView>,
}

impl PlannedFile {
    pub(super) fn window(&mut self) -> VecDeque<PageView> {
        let mut pages = VecDeque::new();
        while pages.len() < MOST_WINDOW
            && let Some(span) = self.waiting.front_mut()
        {
            match span.next() {
                Some(number) => pages.push_back(PageView::whole(number)),
                None => {
                    self.waiting.pop_front();
                }
            }
        }
        if pages.is_empty() {
            pages.extend(self.figures.drain(..self.figures.len().min(MOST_WINDOW)));
        }
        pages
    }

    pub(super) fn rest(self) -> Vec<PageView> {
        self.waiting.into_iter().flatten().map(PageView::whole).chain(self.figures).collect()
    }
}

struct ToPlan {
    content: ContentHash,
    waiting: Vec<RangeInclusive<u32>>,
    figures: Vec<PageView>,
}

pub(super) struct Picker<'a> {
    pub(super) collection: &'a Collection,
    pub(super) by: ReadBy,
    pub(super) taken: Mutex<HashSet<ContentHash>>,
}

impl Picker<'_> {
    pub(super) fn planned(&self) -> Result<Vec<PlannedFile>, Failure> {
        let (snapshot, io) = (self.collection.snapshot(), self.collection.working());
        loop {
            let mut to_plan = self.waiting(&snapshot, io)?;
            if to_plan.is_empty() {
                to_plan = self.refused_elsewhere(&snapshot, io)?;
            }
            locked(&self.taken).extend(to_plan.iter().map(|picked| picked.content));
            let (picked, mut planned) = (to_plan.len(), Vec::new());
            for ToPlan { content, waiting, figures } in to_plan {
                let holders = holders(&snapshot, io, &content)?;
                let file = Arc::new(PageFile { content, holders, stops: AtomicU32::new(0) });
                planned.push(PlannedFile { file, waiting: waiting.into(), figures: figures.into() });
            }
            planned.retain(|planned| !planned.file.holders.is_empty());
            if picked == 0 || !planned.is_empty() {
                return Ok(planned);
            }
        }
    }

    fn waiting(&self, snapshot: &Snapshot, io: Io<'_>) -> Result<Vec<ToPlan>, Failure> {
        let taken = locked(&self.taken);
        let rows = shortest(snapshot.pages(), io, PICKED_AT_ONCE, &|content| taken.contains(content))?;
        let to_plan = rows.into_iter().map(|row| {
            let mut waiting: Vec<_> = row.waiting.iter().map(|span| span.first..=span.last).collect();
            if row.refused > 0 {
                waiting.extend(self.refused_by_another(snapshot, io, &row)?);
                waiting.sort_unstable_by_key(|span| *span.start());
            }
            Ok(ToPlan { content: row.content, waiting, figures: row.figures })
        });
        to_plan.collect()
    }

    fn refused_elsewhere(&self, snapshot: &Snapshot, io: Io<'_>) -> Result<Vec<ToPlan>, Failure> {
        let (taken, mut refused) = (locked(&self.taken), Vec::new());
        snapshot.pages().documents(io, &mut |row| {
            refused.extend(Some(row).filter(|row| row.refused > 0 && !taken.contains(&row.content)));
            Ok(refused.len() < PICKED_AT_ONCE)
        })?;
        let again = refused.into_iter().map(|row| {
            let waiting = self.refused_by_another(snapshot, io, &row)?;
            Ok(ToPlan { content: row.content, waiting, figures: Vec::new() })
        });
        again.collect()
    }

    fn refused_by_another(
        &self,
        snapshot: &Snapshot,
        io: Io<'_>,
        row: &PagedDocument,
    ) -> Result<Vec<RangeInclusive<u32>>, Failure> {
        let records = snapshot.pages().records(io, &row.content)?;
        let elsewhere = records.iter().filter(|record| {
            let by_a_model = record.by.model != ContentHash::default() && record.by.model != self.by.model;
            let of_a_page = record.key.part == 0 && !record.key.awaited_by(row);
            by_a_model && of_a_page && matches!(record.outcome, PageOutcome::Refused { .. })
        });
        Ok(elsewhere.map(|record| record.key.page..=record.key.page).collect())
    }
}
