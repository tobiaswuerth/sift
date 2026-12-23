use std::sync::Arc;

use sift_index::collection::Collection;
use sift_store::failure::Failure;
use sift_store::manifest::{Manifest, Segment, lex_name, text_name};

use crate::rig::{Rig, Tested, segment};

struct Replacement {
    rig: Rig,
    collection: Collection,
    old: Segment,
    new: Segment,
}

impl Replacement {
    fn new() -> Result<Self, Failure> {
        let rig = Rig::new();
        rig.files.faults.lose_unsettled_on_restart();
        let collection = rig.collection()?;
        let (old, new) = (segment(&collection, &["# One\nalpha"])?, segment(&collection, &["# Two\nbeta"])?);
        collection.turn().publish(state(&old))?;
        Ok(Self { rig, collection, old, new })
    }

    fn published(&self) -> Result<(), Failure> {
        self.collection.turn().publish(state(&self.new)).map(drop)
    }

    fn held(&self) -> Vec<u64> {
        ids(&self.collection)
    }
}

fn state(segment: &Segment) -> Manifest {
    Manifest { segments: vec![segment.clone()], ..Manifest::default() }
}

fn ids(collection: &Collection) -> Vec<u64> {
    collection.snapshot().manifest().segments.iter().map(|segment| segment.id).collect()
}

fn changes() -> Result<u64, Failure> {
    let whole = Replacement::new()?;
    let before = whole.rig.files.faults.changes();
    whole.published()?;
    Ok(whole.rig.files.faults.changes().saturating_sub(before))
}

fn refused(step: u64) -> Result<Replacement, Failure> {
    let replacement = Replacement::new()?;
    let faults = &replacement.rig.files.faults;
    faults.refuse_at(faults.changes().saturating_add(step));
    let reason = match replacement.published() {
        Err(Failure::Refused { reason, .. }) => reason,
        other => format!("{other:?}"),
    };
    assert_eq!(reason, "the fake files refused this write", "step {step}");
    Ok(replacement)
}

#[test]
fn whatever_change_of_a_publish_is_refused_the_collection_holds_the_state_that_stands_on_disk() -> Tested {
    for step in 0..changes()? {
        let replacement = refused(step)?;
        let Replacement { rig, collection, old, new } = &replacement;
        collection.files().discard(&[text_name(new.id), lex_name(new.id)])?;
        assert_eq!(replacement.held(), [if step < 2 { old.id } else { new.id }], "step {step}");
        assert_eq!(ids(&Rig::over(Arc::clone(&rig.files)).collection()?), replacement.held(), "step {step}");
    }
    Ok(())
}

#[test]
fn a_state_that_could_not_be_settled_costs_the_state_before_it_no_file() -> Tested {
    let replacement = refused(2)?;
    let restarted = Rig::over(Arc::new(replacement.rig.files.faults.restarted()));
    assert_eq!(ids(&restarted.collection()?), [replacement.old.id]);
    Ok(())
}

#[test]
fn a_publish_after_a_refused_one_succeeds() -> Tested {
    for step in 0..changes()? {
        let replacement = refused(step)?;
        assert_eq!(replacement.published(), Ok(()), "step {step}");
        let restarted = Rig::over(Arc::new(replacement.rig.files.faults.restarted()));
        assert_eq!(ids(&restarted.collection()?), [replacement.new.id], "step {step}");
    }
    Ok(())
}
