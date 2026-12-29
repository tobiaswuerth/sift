use std::time::Duration;

use sift_core::time::Deadline;
use sift_index::collection::forsaken;
use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;

use crate::answer::{LACKING, Scope};
use crate::refusal::Refusal;

const PROVING: Duration = Duration::from_secs(10);

#[must_use]
pub fn lack(snapshot: &Snapshot) -> Option<String> {
    let unusable = snapshot.damaged().iter().any(|failure| failure.unusable().is_some());
    (unusable || snapshot.manifest().lacking).then(|| LACKING.to_owned())
}

pub(crate) struct Blamed<'a> {
    pub(crate) scopes: &'a [Scope],
}

impl Blamed<'_> {
    pub(crate) fn forsaken(&self, failures: &[Failure]) -> bool {
        let mut any = false;
        for failure in failures {
            let Some(path) = failure.unusable() else { continue };
            let mut owners = self.scopes.iter().filter(|scope| path.starts_with(scope.collection.folder()));
            any |= owners.any(|scope| {
                let proving = Deadline::within(scope.collection.clock(), PROVING);
                forsaken(&scope.collection, failure, proving)
            });
        }
        any
    }
}

pub(crate) fn refused<T>(attempt: &Result<T, Refusal>) -> Vec<Failure> {
    attempt.as_ref().err().and_then(Refusal::store).cloned().into_iter().collect()
}
