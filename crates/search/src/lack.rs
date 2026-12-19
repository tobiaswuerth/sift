use sift_core::time::Deadline;
use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;

use crate::answer::{LACKING, Refusal, Scope};

#[must_use]
pub fn lack(snapshot: &Snapshot) -> Option<String> {
    let damaged = snapshot.damaged();
    let Some(first) = damaged.first().and_then(Failure::unusable) else {
        return snapshot.manifest().lacking.then(|| LACKING.to_owned());
    };
    let more = match damaged.len().saturating_sub(1) {
        0 => String::new(),
        rest => format!(" and {rest} more"),
    };
    Some(format!("{LACKING}: {}{more}", first.display()))
}

pub(crate) struct Blamed<'a> {
    pub(crate) scopes: &'a [Scope],
    pub(crate) deadline: Deadline,
}

impl Blamed<'_> {
    pub(crate) fn forsaken(&self, failures: &[Failure]) -> bool {
        let mut any = false;
        for failure in failures {
            any |= self.scopes.iter().any(|scope| scope.collection.turn().forsake(failure, self.deadline));
        }
        any
    }
}

pub(crate) fn refused<T>(attempt: &Result<T, Refusal>) -> Vec<Failure> {
    attempt.as_ref().err().and_then(Refusal::store).cloned().into_iter().collect()
}
