use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::at;
use sift_core::rows::RowSet;
use sift_index::lex::RULES;
use sift_index::snapshot::Snapshot;
use sift_store::catalog::{self, Catalog, Entry, State};
use sift_store::container::{Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::{Buried, Layered, Manifest, Segment, catalog_name, dead_name};

use crate::plan::MOST_LIVE;
use crate::run::{Run, Sealed};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Changes {
    pub(crate) added: u64,
    pub(crate) changed: u64,
    pub(crate) removed: u64,
}

pub(crate) struct Issued {
    pub(crate) changes: Changes,
    pub(crate) segments: Vec<u64>,
    pub(crate) more: bool,
}

impl Changes {
    pub(crate) const fn plus(self, other: Self) -> Self {
        Self {
            added: self.added.saturating_add(other.added),
            changed: self.changed.saturating_add(other.changed),
            removed: self.removed.saturating_add(other.removed),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Round {
    Midway,
    Final,
}

struct Publishing<'a> {
    run: &'a Run,
    io: Io<'a>,
    before: Arc<Snapshot>,
    sealed: Vec<Segment>,
    fresh: HashSet<ContentHash>,
    rows: Vec<Entry>,
}

pub(crate) fn publish(run: &Run, round: Round) -> Result<Issued, Failure> {
    let turn = run.collection.turn();
    let before = turn.snapshot();
    let room = MOST_LIVE.saturating_sub(before.manifest().segments.len());
    let final_round = round == Round::Final && locked(&run.done).sealed.len() <= room;
    let gathered = if final_round { Round::Final } else { Round::Midway };
    let mut publishing = Publishing::gather(run, before, gathered, room)?;
    let unbroken = run.losses == turn.losses() && !run.stopped();
    let healed = final_round && publishing.before.manifest().lacking && unbroken;
    let more = !locked(&run.done).sealed.is_empty();
    if publishing.rows.is_empty() && publishing.sealed.is_empty() && !healed {
        return Ok(Issued { changes: Changes::default(), segments: Vec::new(), more });
    }
    let mut manifest = publishing.before.manifest().clone();
    manifest.lacking = manifest.lacking && !healed;
    manifest.source.clone_from(&run.plan.source);
    let segments: Vec<u64> = publishing.sealed.iter().map(|sealed| sealed.id).collect();
    manifest.segments.append(&mut publishing.sealed);
    let changes = publishing.count(&mut manifest)?;
    let after = publishing.catalogue(&mut manifest)?;
    publishing.bury(&after, &mut manifest)?;
    publishing.fold(after, &mut manifest)?;
    turn.publish(manifest)?;
    Ok(Issued { changes, segments, more })
}

impl<'a> Publishing<'a> {
    fn gather(run: &'a Run, before: Arc<Snapshot>, round: Round, room: usize) -> Result<Self, Failure> {
        let io = run.collection.patient();
        let mut done = locked(&run.done);
        let take = room.min(done.sealed.len());
        let chosen: Vec<Sealed> = done.sealed.drain(..take).collect();
        let fresh: HashSet<ContentHash> = chosen.iter().flat_map(|sealed| sealed.contents.iter().copied()).collect();
        let mut entries = std::mem::take(&mut done.entries);
        if round == Round::Final {
            entries.append(&mut done.finals);
            entries.extend(run.unseen()?);
        }
        let mut rows = Vec::new();
        for entry in entries {
            let stored = match entry.state.content() {
                Some(content) => fresh.contains(content) || before.place(io, content)?.is_some(),
                None => true,
            };
            if stored { rows.push(entry) } else { done.entries.push(entry) }
        }
        drop(done);
        rows.reverse();
        rows.sort_by(|one, other| one.path.cmp(&other.path));
        rows.dedup_by(|later, earlier| later.path == earlier.path);
        let sealed = chosen.into_iter().map(|sealed| sealed.segment).collect();
        Ok(Self { run, io, before, sealed, fresh, rows })
    }

    fn count(&self, manifest: &mut Manifest) -> Result<Changes, Failure> {
        let mut changes = Changes::default();
        let mut documents = 0_i64;
        for entry in &self.rows {
            let known = self.before.catalog().get(self.io, &entry.path)?;
            let was = known.as_ref().and_then(|known| known.state.content());
            let now = i64::from(entry.state.content().is_some());
            documents = documents.saturating_add(now.saturating_sub(i64::from(was.is_some())));
            match (was, entry.state.content()) {
                (None, Some(_)) => changes.added = changes.added.saturating_add(1),
                (Some(was), Some(content)) if was != content => changes.changed = changes.changed.saturating_add(1),
                (Some(_), None) if entry.state == State::Gone => changes.removed = changes.removed.saturating_add(1),
                _ => {}
            }
        }
        manifest.documents = manifest.documents.saturating_add_signed(documents);
        Ok(changes)
    }

    fn catalogue(&self, manifest: &mut Manifest) -> Result<Catalog, Failure> {
        let collection = &self.run.collection;
        if !self.rows.is_empty() {
            let id = collection.fresh();
            let imprint = collection.files().place(&catalog_name(id), &catalog::encode(&self.rows))?;
            manifest.catalogs.push(Layered { id, imprint });
        }
        Catalog::open(self.io, collection.folder(), &manifest.catalogs, self.before.catalog())
    }

    fn touched(&self) -> Result<BTreeSet<ContentHash>, Failure> {
        let mut touched: BTreeSet<ContentHash> =
            self.rows.iter().filter_map(|entry| entry.state.content().copied()).collect();
        for entry in &self.rows {
            let known = self.before.catalog().get(self.io, &entry.path)?;
            touched.extend(known.and_then(|known| known.state.content().copied()));
        }
        Ok(touched)
    }

    fn live_copy(&self, numbers: &[u32], content: &ContentHash, after: &Catalog) -> Result<Option<u32>, Failure> {
        if self.fresh.contains(content) || after.holders(self.io, content, 1)?.is_empty() {
            return Ok(None);
        }
        let current = |number: &&u32| self.before.parts().get(at(**number)).is_some_and(|part| part.rules == RULES);
        let newest = numbers.last();
        Ok(numbers.iter().rev().find(current).or(newest).copied())
    }

    fn bury_content(
        &self,
        dead: &mut BTreeMap<u32, RowSet>,
        content: &ContentHash,
        after: &Catalog,
    ) -> Result<(), Failure> {
        let copies = self.before.places(self.io, content)?;
        let numbers: Vec<u32> = copies.iter().map(|seat| seat.part).collect();
        let live = self.live_copy(&numbers, content, after)?;
        for seat in &copies {
            let Some(part) = self.before.parts().get(at(seat.part)) else { continue };
            let rows = dead.entry(seat.part).or_insert_with(|| part.dead.as_ref().clone());
            let held = part.opened.rows.rows_of(self.io, seat.content)?;
            if live == Some(seat.part) {
                held.for_each(|row| rows.remove(row));
            } else {
                held.for_each(|row| rows.insert(row));
            }
        }
        Ok(())
    }

    fn bury(&self, after: &Catalog, manifest: &mut Manifest) -> Result<(), Failure> {
        let mut dead: BTreeMap<u32, RowSet> = BTreeMap::new();
        for content in self.touched()? {
            self.bury_content(&mut dead, &content, after)?;
        }
        let collection = &self.run.collection;
        for (number, rows) in dead {
            let unchanged = self.before.parts().get(at(number)).is_some_and(|part| *part.dead == rows);
            if let Some(segment) = manifest.segments.get_mut(at(number)).filter(|_| !unchanged) {
                let version = collection.fresh();
                let rows = packed(&[Tagged { tag: "rows", bytes: &rows.encode() }]);
                let imprint = collection.files().place(&dead_name(segment.id, version), &rows)?;
                segment.dead = Some(Buried { version, imprint });
            }
        }
        Ok(())
    }

    fn fold(&self, mut catalog: Catalog, manifest: &mut Manifest) -> Result<(), Failure> {
        let collection = &self.run.collection;
        while let Some(from) = catalog.due() {
            let entries = catalog.folded(self.io, from)?;
            manifest.catalogs.truncate(from);
            if !entries.is_empty() {
                let id = collection.fresh();
                let imprint = collection.files().place(&catalog_name(id), &catalog::encode(&entries))?;
                manifest.catalogs.push(Layered { id, imprint });
            }
            catalog = Catalog::open(self.io, collection.folder(), &manifest.catalogs, &catalog)?;
        }
        Ok(())
    }
}
