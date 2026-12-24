use std::collections::HashSet;

use sift_core::time::Deadline;
use sift_index::collection::turn_within;
use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;

use crate::answer::{LACKING, Refusal, Scope};

#[must_use]
pub fn lack(snapshot: &Snapshot) -> Option<String> {
    let unusable = snapshot.damaged().iter().any(|failure| failure.unusable().is_some());
    (unusable || snapshot.manifest().lacking).then(|| LACKING.to_owned())
}

pub(crate) struct Blamed<'a> {
    pub(crate) scopes: &'a [Scope],
    pub(crate) deadline: Deadline,
}

impl Blamed<'_> {
    pub(crate) fn forsaken(&self, failures: &[Failure]) -> bool {
        let mut any = false;
        let mut met = HashSet::new();
        for failure in failures {
            let Some(path) = failure.unusable().filter(|path| met.insert(*path)) else { continue };
            let mut owners = self.scopes.iter().filter(|scope| path.starts_with(scope.collection.folder()));
            any |= owners.any(|scope| {
                let turn = turn_within(&scope.collection, self.deadline);
                turn.is_some_and(|turn| turn.forsake(failure, self.deadline))
            });
        }
        any
    }
}

pub(crate) fn refused<T>(attempt: &Result<T, Refusal>) -> Vec<Failure> {
    attempt.as_ref().err().and_then(Refusal::store).cloned().into_iter().collect()
}
