use sift_index::merge::{Target, merged};
use sift_index::segment::built;
use sift_store::failure::Failure;
use sift_store::manifest::Manifest;
use std::collections::BTreeSet;

use crate::rig::{Rig, Tested, derive, segment};

const CRASHED: &str = "the process crashed";

fn crash_reason(outcome: Result<u32, Failure>) -> Option<String> {
    match outcome {
        Err(Failure::Refused { reason, .. }) => Some(reason),
        Ok(_) | Err(_) => None,
    }
}

fn segment_written(crash_after: Option<u64>) -> Result<(u32, u64), Failure> {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let from = rig.files.faults.changes();
    rig.files.faults.crash_at(crash_after.map_or(u64::MAX, |steps| from.saturating_add(steps)));
    let rows = built(&collection, collection.fresh(), vec![derive("# One\nalpha\n")])?.rows;
    Ok((rows, rig.files.faults.changes().saturating_sub(from)))
}

#[test]
fn a_crash_at_any_step_of_writing_a_segment_is_an_error_and_the_last_step_succeeds() -> Tested {
    let (rows, total) = segment_written(None)?;
    assert_eq!(rows, 1);
    for step in 0..total {
        let outcome = segment_written(Some(step)).map(|(held, _)| held);
        assert_eq!(crash_reason(outcome), Some(CRASHED.to_owned()), "step {step}");
    }
    assert_eq!(segment_written(Some(total))?, (1, total));
    Ok(())
}

fn merge_written(crash_after: Option<u64>) -> Result<u64, Box<dyn std::error::Error>> {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let segments = vec![segment(&collection, &["# One\nalpha\n"])?, segment(&collection, &["# Two\nbeta\n", "gamma"])?];
    let snapshot = collection.turn().publish(Manifest { segments, ..Manifest::default() })?;
    let parts: Vec<_> = snapshot.parts().iter().collect();
    let from = rig.files.faults.changes();
    rig.files.faults.crash_at(crash_after.map_or(u64::MAX, |steps| from.saturating_add(steps)));
    let target = Target { segment: collection.fresh(), vectors: collection.fresh() };
    merged(&collection, &parts, target, &BTreeSet::new())?;
    Ok(rig.files.faults.changes().saturating_sub(from))
}

#[test]
fn a_crash_at_any_step_of_a_merge_is_an_error() -> Tested {
    let total = merge_written(None)?;
    for step in 0..total {
        let outcome = merge_written(Some(step));
        let reason = match outcome {
            Err(error) => match error.downcast_ref::<Failure>() {
                Some(Failure::Refused { reason, .. }) => Some(reason.clone()),
                _ => None,
            },
            Ok(_) => None,
        };
        assert_eq!(reason, Some(CRASHED.to_owned()), "step {step}");
    }
    assert_eq!(merge_written(Some(total))?, total);
    Ok(())
}
