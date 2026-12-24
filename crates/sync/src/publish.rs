use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::at;
use sift_core::rows::RowSet;
use sift_index::collection::Collection;
use sift_index::lex::RULES;
use sift_index::snapshot::Snapshot;
use sift_store::catalog::{Catalog, Entry, State};
use sift_store::container::{Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::layer::{HELD_AT_ONCE, LAYER_SPOOLS, LayerWriter};
use sift_store::manifest::{Buried, Layered, Manifest, Segment, catalog_name, dead_name};

use crate::changes::{Changes, Round};
use crate::claims::Claimed;
use crate::healing::Healing;
use crate::paging::{PageBook, ReadPages, layer};
use crate::run::{Run, drawing};
use crate::standing::{Settled, UNSETTLED, failed, settled, unsettled};
use crate::within::file_of;

pub(crate) fn changed(run: &Run) -> Changes {
    let own = *locked(&run.changes);
    let met = run.counts.unchanged.load(Ordering::Relaxed).saturating_add(own.unchanged);
    let met_again = run.earlier.added.saturating_add(run.earlier.changed);
    Changes { unchanged: met.saturating_sub(met_again), ..run.earlier.plus(own) }
}

struct Publishing<'a> {
    run: &'a Run,
    io: Io<'a>,
    before: Arc<Snapshot>,
    sealed: Vec<Segment>,
    fresh: HashSet<ContentHash>,
    rows: Vec<Entry>,
    returning: HashSet<String>,
}

pub(crate) fn publish(run: &Run, round: Round) -> Result<(), Failure> {
    let turn = run.collection.turn();
    let mut publishing = Publishing::gather(run, turn.snapshot(), round)?;
    if run.stopped() {
        return Ok(());
    }
    let mending = run.losses == turn.losses() && mendable(&publishing, round);
    let unmoved = publishing.rows.is_empty() && publishing.sealed.is_empty();
    if unmoved && !mending {
        return Ok(());
    }
    let mut manifest = publishing.before.manifest().clone();
    manifest.source.clone_from(&run.plan.source);
    let sealed = publishing.sealed.len();
    let passages = publishing.sealed.iter().map(|segment| u64::from(segment.rows)).fold(0, u64::saturating_add);
    manifest.segments.append(&mut publishing.sealed);
    let changes = publishing.count(&mut manifest)?;
    let after = publishing.catalogue(&mut manifest)?;
    let healing = Healing { run, io: publishing.io, before: &publishing.before, fresh: &publishing.fresh };
    let healed = mending && healing.complete(&after)?;
    if unmoved && !healed {
        return Ok(());
    }
    manifest.lacking = manifest.lacking && !healed;
    enter(&publishing, after, round, &mut manifest)?;
    turn.publish(manifest)?;
    run.unpublished.fetch_sub(sealed, Ordering::SeqCst);
    let mut gained = locked(&run.changes);
    *gained = gained.plus(Changes { passages, ..changes });
    drop(gained);
    run.collection.files().sweep()
}

fn mendable(publishing: &Publishing<'_>, round: Round) -> bool {
    round == Round::Final && publishing.before.manifest().lacking
}

fn enter(publishing: &Publishing<'_>, after: Catalog, round: Round, manifest: &mut Manifest) -> Result<(), Failure> {
    let (run, before, touched) = (publishing.run, &publishing.before, publishing.touched()?);
    publishing.bury(&touched, &after, manifest)?;
    let paging = PageBook { collection: &run.collection, io: publishing.io, before, after: &after };
    paging.enter(run.notes.take(&publishing.fresh), drawing(run), &touched, manifest)?;
    if before.manifest().lacking {
        paging.recount(manifest)?;
    }
    paging.fold(round, manifest)?;
    publishing.fold(after, manifest)
}

pub(crate) fn publish_pages(collection: &Collection, read: &ReadPages) -> Result<HashSet<ContentHash>, Failure> {
    let turn = collection.turn();
    let before = turn.snapshot();
    let mut manifest = before.manifest().clone();
    let paging = PageBook { collection, io: collection.working(), before: &before, after: before.catalog() };
    let kept = paging.keep(read, &mut manifest)?;
    if manifest.lacking {
        paging.recount(&mut manifest)?;
    }
    paging.fold(Round::Final, &mut manifest)?;
    turn.publish(manifest)?;
    collection.files().sweep()?;
    Ok(kept)
}

enum Entered {
    Now(Entry),
    Later(Entry),
}

fn entered(run: &Run, entry: Entry, fresh: &HashSet<ContentHash>) -> Option<Entered> {
    let Some(content) = entry.state.content().filter(|content| !fresh.contains(*content)) else {
        return Some(Entered::Now(entry));
    };
    match (run.claims.of(content), entry.state.stamp()) {
        (Claimed::Pending, _) => Some(Entered::Later(entry)),
        (Claimed::Failed(mishap), Some(stamp)) => failed(run, entry.path, stamp, mishap).map(Entered::Now),
        (Claimed::Never | Claimed::Failed(_), _) => Some(Entered::Now(entry)),
    }
}

fn awaited(entered: &Entered) -> Option<String> {
    match entered {
        Entered::Later(entry) => Some(file_of(entry).to_owned()),
        Entered::Now(_) => None,
    }
}

fn unchanged(publishing: &Publishing<'_>, entry: &Entry) -> Result<bool, Failure> {
    if publishing.returning.contains(&entry.path) {
        return Ok(false);
    }
    let begun_with = publishing.run.before.catalog().get(publishing.io, &entry.path)?;
    Ok(begun_with.is_some_and(|known| known.state.content() == entry.state.content()))
}

impl<'a> Publishing<'a> {
    fn gather(run: &'a Run, before: Arc<Snapshot>, round: Round) -> Result<Self, Failure> {
        let mut done = locked(&run.done);
        let sealed = std::mem::take(&mut done.sealed);
        let ids: Vec<u64> = sealed.iter().map(|segment| segment.id).collect();
        let fresh = run.claims.release(&ids);
        let mut entries = std::mem::take(&mut done.entries);
        if round == Round::Final {
            for file in std::mem::take(&mut done.finals) {
                let Settled { file, refused } = settled(run, file, None);
                entries.push(file);
                entries.extend(refused);
            }
        }
        let mut entered: Vec<Entered> = entries.into_iter().filter_map(|entry| entered(run, entry, &fresh)).collect();
        if round == Round::Final {
            entered.extend(run.unseen()?.into_iter().map(Entered::Now));
        }
        let waiting: HashSet<String> = entered.iter().filter_map(awaited).collect();
        let mut rows = Vec::new();
        for item in entered {
            match item {
                Entered::Now(entry) if waiting.contains(&entry.path) => {
                    let known = before.catalog().get(run.collection.working(), &entry.path)?;
                    rows.extend(Some(unsettled(entry.clone())).filter(|row| known.as_ref() != Some(row)));
                    done.entries.push(entry);
                }
                Entered::Now(entry) => rows.push(entry),
                Entered::Later(entry) => done.entries.push(entry),
            }
        }
        rows.reverse();
        rows.sort_by(|one, other| one.path.cmp(&other.path));
        rows.dedup_by(|later, earlier| later.path == earlier.path);
        let entering = |entry: &&Entry| rows.binary_search_by(|row| row.path.cmp(&entry.path)).is_ok();
        let returning = done.entries.iter().chain(&done.finals).filter(entering).map(|entry| entry.path.clone());
        let returning = returning.collect();
        drop(done);
        let mut publishing = Self { run, io: run.collection.working(), before, sealed, fresh, rows, returning };
        let begun = publishing.begun()?;
        publishing.returning.extend(begun.iter().map(|file| file.path.clone()));
        publishing.rows.extend(begun);
        publishing.rows.sort_by(|one, other| one.path.cmp(&other.path));
        Ok(publishing)
    }

    fn begun(&self) -> Result<Vec<Entry>, Failure> {
        let catalog = self.before.catalog();
        let mut files = BTreeSet::new();
        for entry in &self.rows {
            let gone = if entry.state == State::Gone { catalog.get(self.io, &entry.path)? } else { None };
            let file = file_of(gone.as_ref().unwrap_or(entry));
            if !files.contains(file) && self.rows.binary_search_by(|row| row.path.as_str().cmp(file)).is_err() {
                files.insert(file.to_owned());
            }
        }
        let mut rows = Vec::new();
        for file in files {
            let settled = catalog.get(self.io, &file)?.filter(|known| known.state.stamp() != Some(UNSETTLED));
            rows.extend(settled.map(unsettled));
        }
        Ok(rows)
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
                (Some(_), Some(_)) => {
                    changes.unchanged = changes.unchanged.saturating_add(u64::from(unchanged(self, entry)?));
                }
                (Some(_), None) => changes.removed = changes.removed.saturating_add(1),
                (None, None) => {}
            }
        }
        manifest.documents = manifest.documents.saturating_add_signed(documents);
        Ok(changes)
    }

    fn catalogue(&self, manifest: &mut Manifest) -> Result<Catalog, Failure> {
        if !self.rows.is_empty() {
            let entered = |writer: &mut LayerWriter<'_>| self.rows.iter().try_for_each(|row| writer.add(row.clone()));
            manifest.catalogs.extend(self.layered(entered)?);
        }
        Catalog::open(self.io, self.run.collection.folder(), &manifest.catalogs, self.before.catalog())
    }

    fn layered(
        &self,
        enter: impl FnOnce(&mut LayerWriter<'_>) -> Result<(), Failure>,
    ) -> Result<Option<Layered>, Failure> {
        layer(&self.run.collection, catalog_name, |files, name| {
            let spools = files.spools(name, LAYER_SPOOLS);
            let mut writer = LayerWriter::begin(files.draft(name)?, spools, HELD_AT_ONCE, self.io.deadline)?;
            enter(&mut writer)?;
            if writer.entered() > 0 { writer.finish().map(Some) } else { Ok(None) }
        })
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

    fn bury(&self, touched: &BTreeSet<ContentHash>, after: &Catalog, manifest: &mut Manifest) -> Result<(), Failure> {
        let mut dead: BTreeMap<u32, RowSet> = BTreeMap::new();
        for content in touched {
            self.bury_content(&mut dead, content, after)?;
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
        while let Some(from) = catalog.due() {
            let folded =
                self.layered(|writer| catalog.fold(self.run.collection.bulk(), from, &mut |entry| writer.add(entry)))?;
            let merged: Vec<String> = manifest.catalogs.drain(from..).map(|layer| catalog_name(layer.id)).collect();
            manifest.catalogs.extend(folded);
            catalog = Catalog::open(self.io, self.run.collection.folder(), &manifest.catalogs, &catalog)?;
            self.run.collection.files().discard(&merged)?;
        }
        Ok(())
    }
}
