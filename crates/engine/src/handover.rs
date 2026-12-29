use std::collections::BTreeMap;

use sift_core::num::wide;
use sift_sync::numberless::MOST_NUMBERLESS;
use sift_sync::report::{MOST_NAMED, NamedUpTo};
use sift_sync::{EnteredLate, PagesEntered, Report};

use crate::page_reply::PagesTold;
use crate::reply::Synced;

pub const MOST_ROUNDS_KEPT: usize = 16;
const JOINT: &str = "; ";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoundTold {
    pub synced: Synced,
    pub late: EnteredLate,
    pub counted: bool,
}

#[derive(Clone)]
pub enum RoundEnd {
    Settled(RoundTold),
    PassedOn(RoundTold),
}

impl RoundEnd {
    const fn settled(&self) -> Option<&RoundTold> {
        match self {
            Self::Settled(told) => Some(told),
            Self::PassedOn(_) => None,
        }
    }
}

#[derive(Clone, Default)]
pub struct RoundEnds {
    rounds: BTreeMap<u64, RoundEnd>,
}

impl RoundEnds {
    pub fn note(&mut self, round: u64, ending: RoundEnd) {
        self.rounds.insert(round, ending);
        let last = self.rounds.iter().rev().find(|(_, kept)| kept.settled().is_some()).map(|(number, _)| *number);
        while self.rounds.len() > MOST_ROUNDS_KEPT {
            let Some(first) = self.rounds.keys().copied().find(|number| Some(*number) != last) else { return };
            self.rounds.remove(&first);
        }
    }

    #[must_use]
    pub fn of(&self, round: u64) -> Option<RoundEnd> {
        self.rounds.get(&round).cloned()
    }

    #[must_use]
    pub fn last(&self) -> Option<&Synced> {
        self.rounds.values().rev().find_map(RoundEnd::settled).map(|told| &told.synced)
    }

    pub(crate) fn blame(&mut self, round: u64, fault: String) {
        if let Some(RoundEnd::Settled(RoundTold { synced, .. })) = self.rounds.get_mut(&round) {
            synced.fault = Some(further(synced.fault.take(), fault));
        }
    }
}

pub(crate) fn further(told: Option<String>, more: String) -> String {
    match told {
        Some(told) => format!("{told}{JOINT}{more}"),
        None => more,
    }
}

fn both(done: Option<String>, later: Option<String>) -> Option<String> {
    let Some(told) = done else { return later };
    let known: Vec<&str> = told.split(JOINT).collect();
    let fresh = later.iter().flat_map(|more| more.split(JOINT)).filter(|clause| !known.contains(clause));
    Some(fresh.fold(told.clone(), |all, clause| further(Some(all), clause.to_owned())))
}

fn carried(done: PagesTold, later: PagesTold) -> PagesTold {
    let (one, other) = (done.entered, later.entered);
    let entered = PagesEntered {
        read: one.read.saturating_add(other.read),
        cut: one.cut.saturating_add(other.cut),
        refused: one.refused.saturating_add(other.refused),
    };
    let NamedAmong { count, named } =
        NamedAmong::from(done.lost_readings).united(NamedAmong::from(later.lost_readings));
    let lost_readings = NamedUpTo { count, named: named.into_iter().collect() };
    PagesTold { entered, lost_readings, taken_up: done.taken_up || later.taken_up, ..later }
}

struct NamedAmong<T> {
    count: u64,
    named: Vec<T>,
}

impl<T> From<NamedUpTo<T>> for NamedAmong<T> {
    fn from(told: NamedUpTo<T>) -> Self {
        Self { count: told.count, named: told.named.into_iter().collect() }
    }
}

impl<T: PartialEq> NamedAmong<T> {
    fn whole(&self) -> bool {
        self.count <= wide(self.named.len())
    }

    fn united(self, later: Self) -> Self {
        let all_named = self.whole() && later.whole();
        let (first, second) = (self.count, later.count);
        let mut named = self.named;
        let (again, fresh): (Vec<T>, Vec<T>) = later.named.into_iter().partition(|one| named.contains(one));
        named.extend(fresh);
        let repeated = wide(again.len());
        let count = if all_named || repeated == 0 {
            first.saturating_add(second).saturating_sub(repeated)
        } else {
            first.max(second)
        };
        named.truncate(MOST_NAMED);
        Self { count, named }
    }
}

fn standing_as(done: Synced, later: &Synced) -> Synced {
    let later = later.clone();
    let skipped = NamedAmong { count: done.skipped, named: done.skipped_files }
        .united(NamedAmong { count: later.skipped, named: later.skipped_files });
    let lost = NamedAmong { count: done.losses, named: done.lost }
        .united(NamedAmong { count: later.losses, named: later.lost });
    let dropped = NamedAmong { count: done.dropped, named: done.dropped_fields }
        .united(NamedAmong { count: later.dropped, named: later.dropped_fields });
    let long = NamedAmong { count: 0, named: done.long_files }.united(NamedAmong { count: 0, named: later.long_files });
    Synced {
        removed: done.removed.saturating_add(later.removed),
        skipped: skipped.count,
        skipped_files: skipped.named,
        failed: later.failed,
        failures: later.failures,
        lost: lost.named,
        losses: lost.count,
        dropped: dropped.count,
        dropped_fields: dropped.named,
        long_files: long.named,
        pages: carried(done.pages, later.pages),
        ..done
    }
}

#[must_use]
pub fn completed(done: Option<Synced>, round: RoundTold) -> Synced {
    let RoundTold { synced: later, late, counted } = round;
    let Some(done) = done else { return later };
    let taken_up = done.pages.taken_up || later.pages.taken_up;
    let done = if counted { standing_as(done, &later) } else { done };
    let mut numberless_files = done.numberless_files;
    numberless_files.extend(later.numberless_files);
    numberless_files.truncate(MOST_NUMBERLESS);
    Synced {
        phase: later.phase,
        added: done.added.saturating_add(late.added),
        changed: done.changed.saturating_add(late.changed),
        passages: done.passages.saturating_add(late.passages),
        encoded: done.encoded.saturating_add(later.encoded),
        restarts: done.restarts.saturating_add(later.restarts),
        retaken: done.retaken.saturating_add(later.retaken),
        numberless: done.numberless.saturating_add(later.numberless),
        numberless_files,
        note: both(done.note, later.note),
        fault: both(done.fault, later.fault),
        pages: PagesTold { taken_up, ..done.pages },
        elapsed_ms: done.elapsed_ms.saturating_add(later.elapsed_ms),
        ..done
    }
}

pub(crate) fn take_counts(synced: &mut Synced, report: &Report) {
    synced.added = report.added;
    synced.changed = report.changed;
    synced.removed = report.removed;
    synced.unchanged = report.unchanged;
    synced.skipped = report.skipped;
    synced.skipped_files.clone_from(&report.skipped_files);
    synced.passages = report.passages;
    synced.failed.clone_from(&report.failed);
    synced.failures = report.failures;
    synced.lost.clone_from(&report.lost);
    synced.losses = report.losses;
    synced.dropped = report.dropped;
    synced.dropped_fields.clone_from(&report.dropped_fields);
    synced.long_files.clone_from(&report.long_files);
}
