use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use sift_core::filter::Filter;
use sift_core::held::{Asker, locked};
use sift_core::num::at;
use sift_core::time::Clock;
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
const READ_LATE: &str = "was searched in part, as reading some of its store took too long: search again";
const READ_DENIED: &str =
    "was searched in part, as sift may not read some of its store: see who may read the folder of the store";
const READ_BARRED: &str = "was searched in part, as another program held a file of its store: search again";

#[derive(Clone, Copy)]
enum UnreadCause {
    Late,
    Denied,
    Barred,
    Otherwise,
}

impl UnreadCause {
    const fn of(failure: &Failure) -> Self {
        match failure {
            Failure::Late(_) => Self::Late,
            Failure::Denied(_) => Self::Denied,
            Failure::Barred { .. } => Self::Barred,
            Failure::Missing(_)
            | Failure::Exists(_)
            | Failure::Owned(_)
            | Failure::Damaged(_)
            | Failure::Refused { .. } => Self::Otherwise,
        }
    }

    const fn said(self, reasons: Reasons) -> &'static str {
        match (self, reasons) {
            (Self::Late, Reasons::Told) => READ_LATE,
            (Self::Denied, Reasons::Told) => READ_DENIED,
            (Self::Barred, Reasons::Told) => READ_BARRED,
            (Self::Otherwise, _) | (_, Reasons::Withheld) => READ_IN_PART,
        }
    }
}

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

    pub(crate) fn io(&self) -> Io<'_> {
        self.collection.working()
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

pub(crate) struct AskedWithin {
    pub(crate) phrase_checks: u32,
    pub(crate) reasons: Reasons,
    pub(crate) asker: Asker,
}

pub(crate) struct Asked<'a> {
    pub(crate) pool: &'a Pool,
    pub(crate) held: Vec<Pinned>,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) filter: Option<Arc<Filter>>,
    pub(crate) survey: Arc<Survey>,
    pub(crate) phrase_checks: u32,
    pub(crate) reasons: Reasons,
    pub(crate) asker: Asker,
    pub(crate) lacking: bool,
    wounds: Mutex<BTreeMap<PathBuf, Failure>>,
    unread: Mutex<BTreeMap<u32, UnreadCause>>,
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
            phrase_checks: within.phrase_checks,
            reasons: within.reasons,
            asker: within.asker.clone(),
            filter: filter.map(Arc::new),
            survey: Arc::default(),
            wounds: Mutex::default(),
            unread: Mutex::default(),
            broken: Mutex::default(),
        }
    }

    pub(crate) fn note_unread(&self, scope: u32, failure: &Failure) {
        locked(&self.unread).entry(scope).or_insert_with(|| UnreadCause::of(failure));
        let Some(path) = failure.unusable() else { return };
        locked(&self.wounds).entry(path.to_owned()).or_insert_with(|| failure.clone());
    }

    pub(crate) fn note_break(&self, scope: u32) {
        locked(&self.broken).insert(scope);
    }

    pub(crate) fn readable<T>(&self, scope: u32, read: Result<T, Failure>) -> Option<T> {
        match read {
            Ok(value) => Some(value),
            Err(failure) => {
                self.note_unread(scope, &failure);
                None
            }
        }
    }

    pub(crate) fn wounded(&self) -> Vec<Failure> {
        std::mem::take(&mut *locked(&self.wounds)).into_values().collect()
    }

    pub(crate) fn unread(&self) -> Vec<String> {
        let named = |scope: &u32, told: &str| Some(format!("{} {told}", self.held.get(at(*scope))?.name));
        let unread = locked(&self.unread);
        let in_part = unread.iter().filter_map(|(scope, why)| named(scope, why.said(self.reasons)));
        let broken = locked(&self.broken);
        in_part.chain(broken.iter().filter_map(|scope| named(scope, STEP_BROKE))).collect()
    }

    pub(crate) fn standing(&self) -> Vec<String> {
        self.held.iter().filter_map(Pinned::standing).collect()
    }

    pub(crate) fn part(&self, scope: u32, part: u32) -> Option<&Part> {
        self.held.get(at(scope))?.snapshot.parts().get(at(part))
    }
}
