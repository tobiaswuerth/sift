use std::collections::{BTreeMap, HashSet};

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::at;
use sift_core::rows::RowSet;
use sift_index::snapshot::Snapshot;
use sift_store::catalog::{self, Catalog, Entry, State};
use sift_store::container::packed;
use sift_store::failure::Failure;
use sift_store::files::Io;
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
    let io = run.collection.patient();
    let mut done = locked(&run.done);
    let sealed = std::mem::take(&mut done.sealed);
    let mut entries = std::mem::take(&mut done.entries);
    if last {
        entries.append(&mut done.finals);
        entries.extend(run.unseen()?);
    }
    let fresh: HashSet<ContentHash> = sealed.iter().flat_map(|sealed| sealed.contents.iter().copied()).collect();
    let stored = |content: &ContentHash| fresh.contains(content) || before.place(content).is_some();
    let (mut now, later): (Vec<Entry>, Vec<Entry>) =
        entries.into_iter().partition(|entry| entry.state.content().is_none_or(stored));
    done.entries = later;
    drop(done);
    if now.is_empty() && sealed.is_empty() {
        return Ok(Tally::default());
    }
    now.reverse();
    now.sort_by(|one, other| one.path.cmp(&other.path));
    now.dedup_by(|later, earlier| later.path == earlier.path);
    let mut manifest = before.manifest().clone();
    manifest.source.clone_from(&run.plan.source);
    manifest.segments.extend(sealed.into_iter().map(|sealed| sealed.segment));
    let (tally, documents) = tallied(io, &before, &now)?;
    manifest.documents = manifest.documents.saturating_add_signed(documents);
    if !now.is_empty() {
        let id = run.collection.fresh();
        run.collection.place(&catalog_name(id), &catalog::encode(&now))?;
        manifest.catalogs.push(id);
    }
    let after = Catalog::open(io, run.collection.folder(), &manifest.catalogs, before.catalog())?;
    buried(run, (io, &before, &after), &now, &mut manifest)?;
    folded(run, io, after, &mut manifest)?;
    run.collection.publish(manifest)?;
    Ok(tally)
}

fn tallied(io: Io<'_>, before: &Snapshot, now: &[Entry]) -> Result<(Tally, i64), Failure> {
    let mut tally = Tally::default();
    let mut documents = 0_i64;
    for entry in now {
        let known = before.catalog().get(io, &entry.path)?;
        let was = known.as_ref().and_then(|known| known.state.content());
        documents += i64::from(entry.state.content().is_some()) - i64::from(was.is_some());
        match (was, entry.state.content()) {
            (None, Some(_)) => tally.added += 1,
            (Some(was), Some(content)) if was != content => tally.changed += 1,
            (Some(_), None) if entry.state == State::Gone => tally.removed += 1,
            _ => {}
        }
    }
    Ok((tally, documents))
}

type States<'a> = (Io<'a>, &'a Snapshot, &'a Catalog);

fn buried(run: &Run, states: States<'_>, now: &[Entry], manifest: &mut Manifest) -> Result<(), Failure> {
    let (io, before, after) = states;
    let mut touched: HashSet<ContentHash> = now.iter().filter_map(|entry| entry.state.content().copied()).collect();
    for entry in now {
        touched.extend(before.catalog().get(io, &entry.path)?.and_then(|known| known.state.content().copied()));
    }
    let mut dead: BTreeMap<u32, RowSet> = BTreeMap::new();
    for content in touched {
        let placed = before.place(&content);
        let Some((number, part, content_number)) =
            placed.and_then(|(part, number)| Some((part, before.parts().get(at(part))?, number)))
        else {
            continue;
        };
        let held = !after.holders(io, &content, 1)?.is_empty();
        let rows = dead.entry(number).or_insert_with(|| part.dead.as_ref().clone());
        for row in part.opened.lexicon.rows_of(content_number) {
            if held {
                rows.remove(row);
            } else {
                rows.insert(row);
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

fn folded(run: &Run, io: Io<'_>, mut catalog: Catalog, manifest: &mut Manifest) -> Result<(), Failure> {
    while let Some(from) = catalog.due() {
        let entries = catalog.folded(io, from)?;
        manifest.catalogs.truncate(from);
        if !entries.is_empty() {
            let id = run.collection.fresh();
            run.collection.place(&catalog_name(id), &catalog::encode(&entries))?;
            manifest.catalogs.push(id);
        }
        catalog = Catalog::open(io, run.collection.folder(), &manifest.catalogs, &catalog)?;
    }
    Ok(())
}
