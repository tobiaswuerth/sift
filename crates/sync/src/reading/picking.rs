use std::collections::{HashSet, VecDeque};
use std::ops::RangeInclusive;
use std::sync::atomic::AtomicU32;
use std::sync::{Arc, Mutex};

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_index::collection::Collection;
use sift_index::snapshot::Snapshot;
use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::pages::shortest;
use sift_store::records::{PageOutcome, ReadBy};

use crate::converting::unescaped;
use crate::run::{file_of, of_record};

const PICKED_AT_ONCE: usize = 1 << 10;
const MOST_HOLDERS: usize = 4;
const MOST_WINDOW: usize = 8;

pub(super) struct PageHolder {
    pub(super) path: String,
    pub(super) within: String,
    pub(super) stamp: Stamp,
}

pub(super) struct PageFile {
    pub(super) content: ContentHash,
    pub(super) holders: Vec<PageHolder>,
    pub(super) stops: AtomicU32,
}

pub(super) struct PlannedFile {
    pub(super) file: Arc<PageFile>,
    waiting: VecDeque<RangeInclusive<u32>>,
}

impl PlannedFile {
    pub(super) fn window(&mut self) -> Vec<u32> {
        let mut pages = Vec::new();
        while pages.len() < MOST_WINDOW
            && let Some(span) = self.waiting.front_mut()
        {
            match span.next() {
                Some(number) => pages.push(number),
                None => {
                    self.waiting.pop_front();
                }
            }
        }
        pages
    }

    pub(super) fn rest(self) -> Vec<u32> {
        self.waiting.into_iter().flatten().collect()
    }
}

struct ToPlan {
    content: ContentHash,
    waiting: Vec<RangeInclusive<u32>>,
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
            for ToPlan { content, waiting } in to_plan {
                let holders = holders(&snapshot, io, &content)?;
                let file = Arc::new(PageFile { content, holders, stops: AtomicU32::new(0) });
                planned.push(PlannedFile { file, waiting: waiting.into() });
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
            let waiting = row.waiting.iter().map(|span| span.first..=span.last).collect();
            ToPlan { content: row.content, waiting }
        });
        Ok(to_plan.collect())
    }

    fn refused_elsewhere(&self, snapshot: &Snapshot, io: Io<'_>) -> Result<Vec<ToPlan>, Failure> {
        let (taken, mut refused) = (locked(&self.taken), Vec::new());
        snapshot.pages().documents(io, &mut |row| {
            refused.extend(Some(row.content).filter(|content| row.refused > 0 && !taken.contains(content)));
            Ok(refused.len() < PICKED_AT_ONCE)
        })?;
        let again = refused.into_iter().map(|content| {
            let records = snapshot.pages().records(io, &content)?;
            let elsewhere = records.iter().filter(|record| {
                let by_a_model = record.by.model != ContentHash::default() && record.by.model != self.by.model;
                by_a_model && record.key.part == 0 && matches!(record.outcome, PageOutcome::Refused { .. })
            });
            let waiting = elsewhere.map(|record| record.key.page..=record.key.page).collect();
            Ok(ToPlan { content, waiting })
        });
        again.collect()
    }
}

fn holders(snapshot: &Snapshot, io: Io<'_>, content: &ContentHash) -> Result<Vec<PageHolder>, Failure> {
    let mut holders = Vec::new();
    for address in snapshot.catalog().holders(io, content, MOST_HOLDERS)? {
        let Some(entry) = snapshot.catalog().get(io, &address)? else { continue };
        let path = file_of(&entry).to_owned();
        let file = if of_record(&entry) { snapshot.catalog().get(io, &path)? } else { Some(entry) };
        let within = address.get(path.len().saturating_add(1)..).map_or_else(String::new, unescaped);
        let stamp = file.and_then(|file| file.state.stamp());
        holders.extend(stamp.map(|stamp| PageHolder { path, within, stamp }));
    }
    Ok(holders)
}
