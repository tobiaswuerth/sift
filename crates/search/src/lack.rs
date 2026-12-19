use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;

use crate::answer::LACKING;

#[must_use]
pub fn lack(snapshot: &Snapshot) -> Option<String> {
    let damaged = snapshot.damaged();
    let first = damaged.first().and_then(Failure::unusable)?;
    let more = match damaged.len().saturating_sub(1) {
        0 => String::new(),
        rest => format!(" and {rest} more"),
    };
    Some(format!("{LACKING}: {}{more}", first.display()))
}
