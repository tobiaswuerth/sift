use std::collections::BTreeMap;

use sift_sched::chain::StageReport;
use sift_sync::numberless::MOST_NUMBERLESS;
use sift_sync::{AgentLosses, Report};

use crate::reply::Synced;

pub const MOST_ROUNDS_KEPT: usize = 16;
const JOINT: &str = "; ";

#[derive(Clone)]
pub enum RoundEnd {
    Settled(Synced),
    PassedOn(Synced),
}

impl RoundEnd {
    const fn settled(&self) -> Option<&Synced> {
        match self {
            Self::Settled(synced) => Some(synced),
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
        self.rounds.values().rev().find_map(RoundEnd::settled)
    }

    pub(crate) fn blame(&mut self, round: u64, fault: String) {
        if let Some(RoundEnd::Settled(synced)) = self.rounds.get_mut(&round) {
            synced.fault = Some(further(synced.fault.take(), fault));
        }
    }
}

#[derive(Default)]
pub(crate) struct Progress {
    pub(crate) stages: Vec<StageReport>,
    pub(crate) last: Option<Synced>,
    pub(crate) losses: Option<AgentLosses>,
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

#[must_use]
pub fn completed(done: Option<Synced>, later: Synced) -> Synced {
    let Some(done) = done else { return later };
    let mut numberless_files = done.numberless_files;
    numberless_files.extend(later.numberless_files);
    numberless_files.truncate(MOST_NUMBERLESS);
    Synced {
        phase: later.phase,
        encoded: done.encoded.saturating_add(later.encoded),
        restarts: done.restarts.saturating_add(later.restarts),
        retaken: done.retaken.saturating_add(later.retaken),
        numberless: done.numberless.saturating_add(later.numberless),
        numberless_files,
        note: both(done.note, later.note),
        fault: both(done.fault, later.fault),
        pages: later.pages,
        elapsed_ms: done.elapsed_ms.saturating_add(later.elapsed_ms),
        ..done
    }
}

pub(crate) fn count(synced: &mut Synced, report: &Report) {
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
