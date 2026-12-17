use std::collections::{BTreeMap, HashSet};

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::at;
use sift_core::rows::RowSet;
use sift_index::snapshot::Snapshot;
use sift_store::catalog::{self, Entry, State};
use sift_store::container::packed;
use sift_store::failure::Failure;
use sift_store::manifest::{Manifest, catalog_name, dead_name};

use crate::run::Run;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tally {
    pub(crate) added: u64,
    pub(crate) changed: u64,
    pub(crate) removed: u64,
}

pub(crate) fn published(run: &Run, last: bool) -> Result<Tally, Failure> {
    let before = run.collection.snapshot();
    let mut done = locked(&run.done);
    let sealed = std::mem::take(&mut done.sealed);
    let mut entries = std::mem::take(&mut done.entries);
    if last {
        entries.append(&mut done.finals);
        entries.extend(run.unseen());
    }
    let fresh: HashSet<ContentHash> = sealed.iter().flat_map(|sealed| sealed.contents.iter().copied()).collect();
    let stored = |content: &ContentHash| fresh.contains(content) || before.place(content).is_some();
    let (now, later): (Vec<Entry>, Vec<Entry>) =
        entries.into_iter().partition(|entry| entry.state.content().is_none_or(stored));
    done.entries = later;
    drop(done);
    if now.is_empty() && sealed.is_empty() {
        return Ok(Tally::default());
    }
    let mut manifest = before.manifest().clone();
    manifest.source.clone_from(&run.plan.source);
    manifest.segments.extend(sealed.into_iter().map(|sealed| sealed.segment));
    let id = run.collection.fresh();
    run.collection.place(&catalog_name(id), &catalog::encode(&now))?;
    manifest.catalogs.push(id);
    let merged = catalog::merged([before.catalog().to_vec(), now.clone()]);
    buried(run, &before, &now, &merged, &mut manifest)?;
    run.collection.publish(manifest, merged)?;
    Ok(tallied(&before, &now))
}

fn tallied(before: &Snapshot, now: &[Entry]) -> Tally {
    let mut tally = Tally::default();
    for entry in now {
        let known = before.position(&entry.path).and_then(|place| before.catalog().get(place));
        let was = known.and_then(|known| known.state.content());
        match (was, entry.state.content()) {
            (None, Some(_)) => tally.added += 1,
            (Some(was), Some(content)) if was != content => tally.changed += 1,
            (Some(_), None) if entry.state == State::Gone => tally.removed += 1,
            _ => {}
        }
    }
    tally
}

fn buried(
    run: &Run,
    before: &Snapshot,
    now: &[Entry],
    merged: &[Entry],
    manifest: &mut Manifest,
) -> Result<(), Failure> {
    let held: HashSet<&ContentHash> = merged.iter().filter_map(|entry| entry.state.content()).collect();
    let was = now.iter().filter_map(|entry| before.position(&entry.path));
    let replaced = was.filter_map(|place| before.catalog().get(place)?.state.content());
    let touched = replaced.chain(now.iter().filter_map(|entry| entry.state.content()));
    let mut dead: BTreeMap<u32, RowSet> = BTreeMap::new();
    for content in touched {
        let place = before.place(content);
        let part = place.and_then(|(part, number)| Some((part, before.parts().get(at(part))?, number)));
        if let Some((number, part, content_number)) = part {
            let rows = dead.entry(number).or_insert_with(|| part.dead.as_ref().clone());
            for row in part.opened.lexicon.rows_of(content_number) {
                if held.contains(content) {
                    rows.remove(row);
                } else {
                    rows.insert(row);
                }
            }
        }
    }
    for (number, rows) in dead {
        let unchanged = before.parts().get(at(number)).is_some_and(|part| *part.dead == rows);
        if let Some(segment) = manifest.segments.get_mut(at(number)).filter(|_| !unchanged) {
            let version = run.collection.fresh();
            run.collection.place(&dead_name(segment.id, version), &packed(&[("rows", &rows.encode())]))?;
            segment.dead = Some(version);
        }
    }
    Ok(())
}
