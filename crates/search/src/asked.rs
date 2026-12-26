use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use sift_core::filter::Filter;
use sift_core::held::locked;
use sift_core::num::at;
use sift_core::time::{Clock, Deadline};
use sift_encode::Urgency;
use sift_index::collection::Collection;
use sift_index::snapshot::{Part, Snapshot};
use sift_index::words::Survey;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::answer::{Reasons, Scope};
use crate::lack::lack;

const UNSYNCED: &str = "holds nothing yet: sync fills it";
const STEP_BROKE: &str = "was searched in part, as a step of the search broke off by a fault of sift: search again, and report it if it stays";
const READ_IN_PART: &str =
    "was searched in part, as some of its store could not be read: search again, and sync it if this stays";

pub(crate) struct Pinned {
    pub(crate) name: String,
    pub(crate) collection: Arc<Collection>,
    pub(crate) snapshot: Arc<Snapshot>,
}

impl Pinned {
    pub(crate) fn of(scope: &Scope) -> Self {
        Self {
            name: scope.name.clone(),
            collection: Arc::clone(&scope.collection),
            snapshot: scope.collection.snapshot(),
        }
    }

    pub(crate) fn io(&self, deadline: Deadline) -> Io<'_> {
        self.collection.io(deadline)
    }

    pub(crate) fn empty(&self) -> bool {
        self.snapshot.manifest().number == 0
    }

    pub(crate) fn incomplete(&self) -> bool {
        self.empty() || lack(&self.snapshot).is_some()
    }

    fn standing(&self) -> Option<String> {
        let told = if self.empty() { Some(UNSYNCED.to_owned()) } else { lack(&self.snapshot) };
        told.map(|told| format!("{} {told}", self.name))
    }
}

const LEG_SHARE: f64 = 0.75;
const FIRST_STEP_SHARE: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tardy;

fn sooner(clock: &dyn Clock, deadline: Deadline, share: f64) -> Deadline {
    Deadline::within(clock, deadline.left(clock).mul_f64(share))
}

pub(crate) fn end_of_leg(asked: &Asked<'_>) -> Deadline {
    sooner(asked.clock, asked.deadline, LEG_SHARE)
}

pub(crate) fn halfway(clock: &dyn Clock, deadline: Deadline) -> Deadline {
    sooner(clock, deadline, FIRST_STEP_SHARE)
}

pub(crate) struct AskedWithin {
    pub(crate) deadline: Deadline,
    pub(crate) phrase_checks: u32,
    pub(crate) reasons: Reasons,
}

pub(crate) struct Asked<'a> {
    pub(crate) pool: &'a Pool,
    pub(crate) held: Vec<Pinned>,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) deadline: Deadline,
    pub(crate) filter: Option<Arc<Filter>>,
    pub(crate) survey: Arc<Survey>,
    pub(crate) phrase_checks: u32,
    pub(crate) reasons: Reasons,
    pub(crate) lacking: bool,
    wounds: Mutex<BTreeMap<PathBuf, Failure>>,
    unread: Mutex<BTreeSet<u32>>,
    broken: Mutex<BTreeSet<u32>>,
}

impl<'a> Asked<'a> {
    pub(crate) fn new(
        pool: &'a Pool,
        scopes: &'a [Scope],
        clock: &'a dyn Clock,
        within: &AskedWithin,
        filter: Option<Filter>,
    ) -> Self {
        let held: Vec<Pinned> = scopes.iter().map(Pinned::of).collect();
        Self {
            pool,
            lacking: held.iter().any(|pinned| lack(&pinned.snapshot).is_some()),
            held,
            clock,
            deadline: within.deadline,
            phrase_checks: within.phrase_checks,
            reasons: within.reasons,
            filter: filter.map(Arc::new),
            survey: Arc::default(),
            wounds: Mutex::default(),
            unread: Mutex::default(),
            broken: Mutex::default(),
        }
    }

    pub(crate) fn note_unread(&self, scope: u32, failure: &Failure) {
        locked(&self.unread).insert(scope);
        let Some(path) = failure.unusable() else { return };
        locked(&self.wounds).entry(path.to_owned()).or_insert_with(|| failure.clone());
    }

    pub(crate) fn note_break(&self, scope: u32) {
        locked(&self.broken).insert(scope);
    }

    pub(crate) fn readable<T>(&self, scope: u32, read: Result<T, Failure>) -> Result<Option<T>, Tardy> {
        match read {
            Ok(value) => Ok(Some(value)),
            Err(Failure::Late(_)) => Err(Tardy),
            Err(failure) => {
                self.note_unread(scope, &failure);
                Ok(None)
            }
        }
    }

    pub(crate) fn wounded(&self) -> Vec<Failure> {
        std::mem::take(&mut *locked(&self.wounds)).into_values().collect()
    }

    pub(crate) fn unread(&self) -> Vec<String> {
        let named = |scopes: &Mutex<BTreeSet<u32>>, told: &str| -> Vec<String> {
            let scopes = locked(scopes);
            let held = scopes.iter().filter_map(|scope| self.held.get(at(*scope)));
            held.map(|held| format!("{} {told}", held.name)).collect()
        };
        [named(&self.unread, READ_IN_PART), named(&self.broken, STEP_BROKE)].concat()
    }

    pub(crate) fn standing(&self) -> Vec<String> {
        self.held.iter().filter_map(Pinned::standing).collect()
    }

    pub(crate) fn late(&self) -> bool {
        self.deadline.passed(self.clock)
    }

    pub(crate) fn urgency(&self) -> Urgency {
        Urgency::Within(self.deadline.left(self.clock).div_f64(2.0))
    }

    pub(crate) fn part(&self, scope: u32, part: u32) -> Option<&Part> {
        self.held.get(at(scope))?.snapshot.parts().get(at(part))
    }
}

pub(crate) fn in_time(asked: &Asked<'_>) -> Result<(), Tardy> {
    if asked.late() { Err(Tardy) } else { Ok(()) }
}
