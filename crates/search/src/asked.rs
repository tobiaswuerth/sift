use std::collections::BTreeSet;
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

use crate::answer::Scope;
use crate::lack::lack;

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

    pub(crate) fn incomplete(&self) -> bool {
        self.snapshot.manifest().number == 0 || lack(&self.snapshot).is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tardy;

pub(crate) struct AskedWithin {
    pub(crate) deadline: Deadline,
    pub(crate) phrase_checks: u32,
}

pub(crate) struct Asked<'a> {
    pub(crate) pool: &'a Pool,
    pub(crate) held: Vec<Pinned>,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) deadline: Deadline,
    pub(crate) filter: Option<Arc<Filter>>,
    pub(crate) survey: Arc<Survey>,
    pub(crate) phrase_checks: u32,
    wounds: Mutex<Vec<Failure>>,
    unread: Mutex<BTreeSet<u32>>,
}

impl<'a> Asked<'a> {
    pub(crate) fn new(
        pool: &'a Pool,
        scopes: &'a [Scope],
        clock: &'a dyn Clock,
        within: &AskedWithin,
        filter: Option<Filter>,
    ) -> Self {
        Self {
            pool,
            held: scopes.iter().map(Pinned::of).collect(),
            clock,
            deadline: within.deadline,
            phrase_checks: within.phrase_checks,
            filter: filter.map(Arc::new),
            survey: Arc::default(),
            wounds: Mutex::default(),
            unread: Mutex::default(),
        }
    }

    pub(crate) fn note_unread(&self, scope: u32, failure: Option<&Failure>) {
        locked(&self.unread).insert(scope);
        locked(&self.wounds).extend(failure.filter(|failure| failure.unusable().is_some()).cloned());
    }

    pub(crate) fn readable<T>(&self, scope: u32, read: Result<T, Failure>) -> Result<Option<T>, Tardy> {
        match read {
            Ok(value) => Ok(Some(value)),
            Err(Failure::Late(_)) => Err(Tardy),
            Err(failure) => {
                self.note_unread(scope, Some(&failure));
                Ok(None)
            }
        }
    }

    pub(crate) fn wounded(&self) -> Vec<Failure> {
        std::mem::take(&mut *locked(&self.wounds))
    }

    pub(crate) fn unread(&self) -> Vec<String> {
        let named = |scope: &u32| self.held.get(at(*scope)).map(|held| format!("{} {READ_IN_PART}", held.name));
        locked(&self.unread).iter().filter_map(named).collect()
    }

    pub(crate) fn damage(&self) -> Vec<String> {
        let noted = |pinned: &Pinned| Some(format!("{} {}", pinned.name, lack(&pinned.snapshot)?));
        self.held.iter().filter_map(noted).collect()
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
