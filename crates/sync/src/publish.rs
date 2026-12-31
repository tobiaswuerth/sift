use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::at;
use sift_core::rows::RowSet;
use sift_index::entering::{self, AfterEntry, Entering, ReadingsMade, pictures_awaited};
use sift_index::lex::RULES;
use sift_index::snapshot::Snapshot;
use sift_store::catalog::{Catalog, Entry, Stamp, State};
use sift_store::container::{Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::hold_changes::HoldChanges;
use sift_store::holds::{HeldPath, holders};
use sift_store::manifest::{Buried, Manifest, Segment, dead_name};
use sift_store::readings::ReadingKey;
use sift_store::records::PagedDocument;

use crate::changes::{Changes, Round};
use crate::disk_ledger::SpaceGranted;
use crate::entrants::{Entrants, entrants};
use crate::healing::Healing;
use crate::hold_queue::ReadAgain;
use crate::holding::{granted, queue_hold, write_batch};
use crate::noting::NotedPages;
use crate::page_book::{PageBook, ToEnter};
use crate::page_reading::PageReading;
use crate::report::PagesEntered;
use crate::run::Run;
use crate::standing::unsettled;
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
    holds: HoldChanges,
    held: Vec<HeldPath>,
    awaiting: bool,
    pictures: BTreeSet<ContentHash>,
}

pub(crate) fn publish(run: &Run, round: Round) -> Result<(), Failure> {
    write_batch(run)?;
    let turn = run.collection.turn();
    let mut publishing = Publishing::gather(run, turn.snapshot(), round)?;
    if run.stopped() {
        return Ok(());
    }
    let mending = run.losses == turn.losses() && mendable(&publishing, round);
    let unmoved = unmoved(&publishing);
    if unmoved && !mending {
        queue_all(&publishing);
        return Ok(());
    }
    let mut manifest = publishing.before.manifest().clone();
    manifest.source.clone_from(&run.plan.source);
    let sealed = publishing.sealed.len();
    let passages = publishing.sealed.iter().map(|segment| u64::from(segment.rows)).fold(0, u64::saturating_add);
    manifest.segments.append(&mut publishing.sealed);
    let changes = publishing.count(&mut manifest)?;
    let Publishing { rows, fresh: contents, holds, .. } = &publishing;
    let entering_rows = Entering { rows, contents, holds };
    let after = entering::enter(&run.collection, &publishing.before, &entering_rows, &mut manifest)?;
    let healing = Healing { run, io: publishing.io, before: &publishing.before, fresh: &publishing.fresh };
    let healed = mending && healing.complete(after.catalog())?;
    if unmoved && !healed {
        queue_all(&publishing);
        return Ok(());
    }
    manifest.lacking = manifest.lacking && !healed;
    let PagesPublished { kept, entered } = enter(&publishing, after, round, &mut manifest)?;
    turn.publish(manifest)?;
    run.addresses.forget_in_store(&publishing.rows);
    run.unpublished_readings.forget_in_store(&kept);
    run.unpublished_readings.forget_without_document(&publishing.pictures, &kept);
    if let Some(reading) = &run.reading {
        reading.tally_pages(entered);
        let_enter(run, reading, &publishing.fresh)?;
    }
    queue_all(&publishing);
    run.unpublished.fetch_sub(sealed, Ordering::SeqCst);
    let mut gained = locked(&run.changes);
    *gained = gained.plus(Changes { passages, ..changes });
    drop(gained);
    run.collection.files().sweep()
}

fn let_enter(run: &Run, reading: &PageReading, entered: &HashSet<ContentHash>) -> Result<(), Failure> {
    let (snapshot, io) = (run.collection.snapshot(), run.collection.working());
    let any_held = snapshot.manifest().listed.documents > 0;
    for content in entered.iter().collect::<BTreeSet<&ContentHash>>() {
        let left = if any_held { holders(io, snapshot.holds(), content)? } else { Vec::new() };
        let own = reading.holds.of(*content);
        if left.iter().any(|held| run.held_paths.is_held(&held.path)) {
            own.take_back(0, ReadAgain::InThisSync);
        } else {
            own.enter();
        }
    }
    Ok(())
}

fn mendable(publishing: &Publishing<'_>, round: Round) -> bool {
    round != Round::Midway && !publishing.awaiting && publishing.before.manifest().lacking
}

fn unmoved(publishing: &Publishing<'_>) -> bool {
    let entering = publishing.rows.is_empty() && publishing.sealed.is_empty();
    entering && publishing.holds.is_empty() && publishing.pictures.is_empty()
}

fn queue_all(publishing: &Publishing<'_>) {
    let Some(reading) = &publishing.run.reading else { return };
    for held in &publishing.held {
        queue_hold(publishing.run, reading, held);
    }
}

fn enter(
    publishing: &Publishing<'_>,
    after: AfterEntry,
    round: Round,
    manifest: &mut Manifest,
) -> Result<PagesPublished, Failure> {
    let (run, before, touched) = (publishing.run, &publishing.before, publishing.touched()?);
    publishing.bury(&touched, after.catalog(), manifest)?;
    let paging = PageBook { collection: &run.collection, io: publishing.io, before, after: &after };
    let fresh = run.notes.take(&publishing.fresh);
    let entered = entered_pages(&fresh);
    let made = |pictures: &BTreeSet<ContentHash>| run.unpublished_readings.of(pictures);
    let readings = ReadingsMade { pictures: &publishing.pictures, of: &made };
    let kept = paging.enter(ToEnter { fresh, touched: &touched, readings }, manifest)?;
    if before.manifest().lacking {
        paging.recount(manifest)?;
    }
    paging.fold(round, manifest)?;
    let mut promises = Vec::new();
    after.fold(&run.collection, manifest, &mut |bytes| match granted(run, bytes)? {
        SpaceGranted::Room(promise) => {
            promises.push(promise);
            Ok(true)
        }
        SpaceGranted::Short(_) => Ok(false),
    })?;
    drop(promises);
    Ok(PagesPublished { kept, entered })
}

struct PagesPublished {
    kept: Vec<ReadingKey>,
    entered: PagesEntered,
}

fn entered_pages(fresh: &[NotedPages]) -> PagesEntered {
    fresh.iter().fold(PagesEntered::default(), |sum, noted| {
        let PagedDocument { read, cut, refused, .. } = PagedDocument::default().told(&noted.records);
        sum.plus(PagesEntered { read, cut, refused })
    })
}

fn unchanged(publishing: &Publishing<'_>, entry: &Entry) -> Result<bool, Failure> {
    if publishing.returning.contains(&entry.path) {
        return Ok(false);
    }
    let begun_with = publishing.run.begun_with().catalog().get(publishing.io, &entry.path)?;
    Ok(begun_with.is_some_and(|known| known.state.content() == entry.state.content()))
}

impl<'a> Publishing<'a> {
    fn gather(run: &'a Run, before: Arc<Snapshot>, round: Round) -> Result<Self, Failure> {
        let (mut done, io) = (locked(&run.done), run.collection.working());
        let sealed = std::mem::take(&mut done.sealed);
        let ids: Vec<u64> = sealed.iter().map(|segment| segment.id).collect();
        let fresh = run.claims.release(&ids);
        let Entrants { rows, mut holds, held, awaiting } = entrants(run, &before, &fresh, round, &mut done)?;
        let entering = |path: &&str| rows.binary_search_by(|row| row.path.as_str().cmp(path)).is_ok();
        let own = done.entries.iter().chain(&done.finals).map(|entry| entry.path.as_str());
        let coming = holds.paths().iter().filter(|(_, turn)| turn.is_some()).map(|(path, _)| path.as_str());
        let waiting = rows.iter().map(|row| row.path.as_str()).filter(|path| done.containers.contains_key(*path));
        let returning = own.chain(coming).filter(entering).chain(waiting).map(str::to_owned).collect();
        let mut pictures = run.unpublished_readings.pictures();
        let drawn = std::mem::take(&mut done.drawn).into_values();
        drawn.filter(|pages| !fresh.contains(&pages.document.content)).for_each(|pages| holds.draw(pages));
        drop(done);
        let idle = rows.is_empty() && holds.is_empty();
        if idle && pictures_awaited(io, before.holds(), &BTreeSet::new(), &pictures)?.is_empty() {
            run.unpublished_readings.forget_without_document(&pictures, &[]);
            pictures.clear();
        }
        let mut publishing = Self { run, io, before, sealed, fresh, rows, returning, holds, held, awaiting, pictures };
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
            let settled = catalog.get(self.io, &file)?.filter(|known| known.state.stamp() != Some(Stamp::UNSETTLED));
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
            let late = u64::from(self.enters_late(entry));
            match (was, entry.state.content()) {
                (None, Some(_)) => {
                    changes.added = changes.added.saturating_add(1);
                    changes.late.added = changes.late.added.saturating_add(late);
                }
                (Some(was), Some(content)) if was != content => {
                    changes.changed = changes.changed.saturating_add(1);
                    changes.late.changed = changes.late.changed.saturating_add(late);
                }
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

    fn enters_late(&self, entry: &Entry) -> bool {
        let content = entry.state.content().filter(|content| self.fresh.contains(*content));
        content.is_some_and(|content| self.run.held_paths.held_earlier(&entry.path, content))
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
}
