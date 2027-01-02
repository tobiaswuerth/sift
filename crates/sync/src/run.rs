use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sift_convert::ConverterKind;
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::at;
use sift_encode::Encoder;
use sift_index::collection::{Collection, Writing, catalog_alone};
use sift_index::lex::RULES;
use sift_index::snapshot::{Part, Snapshot};
use sift_sched::chain::Emit;
use sift_store::catalog::{Entry, Position};
use sift_store::failure::Failure;
use sift_store::holds::HeldPath;

use crate::addresses::{Addresses, Owner};
use crate::changes::Changes;
use crate::claims::Claims;
use crate::disk_ledger::DiskLedger;
use crate::done::{Done, Pending};
use crate::gaps::Gaps;
use crate::held_paths::HeldPaths;
use crate::hold_batch::HoldBatch;
use crate::hold_queue::at_rest;
use crate::lent::Lent;
use crate::marks::Marks;
use crate::merge::Fold;
use crate::noting::{PageNotes, accounted};
use crate::owed_pages::OwedPages;
use crate::page_reading::PageReading;
use crate::pass::{Pass, let_donors_go};
use crate::plan::{MOST_FOLDS, Plan, STEADY_FOLDS, THREADS_A_FOLD};
use crate::report::{Dropped, LongFile, MOST_NAMED, Shortfall, Skipped, remember};
use crate::resting::Resting;
use crate::source::Source;
use crate::spared::SparedPrefixes;
use crate::unpublished_readings::UnpublishedReadings;
use crate::work::{Word, Work};

#[derive(Default)]
pub(crate) struct Tallies {
    pub(crate) unchanged: AtomicU64,
    pub(crate) skipped: AtomicU64,
    pub(crate) met: AtomicU64,
}

#[derive(Clone, Default)]
pub(crate) struct Failed {
    pub(crate) kept: BTreeSet<Skipped>,
    pub(crate) count: u64,
}

#[derive(Default)]
struct DroppedFields {
    count: u64,
    firsts: BTreeMap<String, FirstDropped>,
}

#[derive(Clone)]
struct FirstDropped {
    line: u64,
    field: String,
}

pub(crate) struct Ended {
    pub(crate) failed: Failed,
    pub(crate) skipped: Vec<Skipped>,
    pub(crate) fault: Option<Failure>,
    pub(crate) dropped: u64,
    pub(crate) dropped_fields: Vec<Dropped>,
    pub(crate) long_files: Vec<LongFile>,
}

pub(crate) struct Run {
    pub(crate) source: Arc<dyn Source>,
    pub(crate) collection: Arc<Collection>,
    begun_with: Mutex<Arc<Snapshot>>,
    lacking: bool,
    pub(crate) rederiving: bool,
    pub(crate) owed: OwedPages,
    pub(crate) unpublished_readings: UnpublishedReadings,
    pub(crate) ledger: DiskLedger,
    pub(crate) reading: Option<PageReading>,
    pub(crate) losses: u64,
    pub(crate) plan: Plan,
    pub(crate) folds: usize,
    pub(crate) encoding: Option<Arc<Pass>>,
    pub(crate) worded: AtomicUsize,
    pub(crate) unpublished: AtomicUsize,
    pub(crate) pending: Mutex<Pending>,
    pub(crate) done: Mutex<Done>,
    pub(crate) counts: Tallies,
    pub(crate) earlier: Changes,
    pub(crate) changes: Mutex<Changes>,
    pub(crate) folding: Mutex<Vec<Fold>>,
    pub(crate) fixed: Mutex<HashSet<u64>>,
    pub(crate) resting: Mutex<Resting>,
    pub(crate) folders: Mutex<HashSet<u128>>,
    pub(crate) addresses: Addresses,
    marks: Mutex<Marks>,
    pub(crate) spared: SparedPrefixes,
    pub(crate) held_paths: HeldPaths,
    pub(crate) hold_batch: HoldBatch,
    pub(crate) claims: Claims,
    pub(crate) notes: PageNotes,
    pub(crate) gaps: Gaps,
    failed: Mutex<Failed>,
    skipped: Mutex<BTreeSet<Skipped>>,
    dropped_fields: Mutex<DroppedFields>,
    long_files: Mutex<BTreeMap<String, u64>>,
    fault: Mutex<Option<Failure>>,
    pub(crate) waited: Mutex<Option<Shortfall>>,
    _writing: Writing,
}

impl Run {
    pub(crate) fn new(
        source: Arc<dyn Source>,
        collection: Arc<Collection>,
        plan: Plan,
        threads: usize,
        earlier: Changes,
    ) -> Result<Self, Failure> {
        let writing = collection.files().writing();
        let turn = collection.turn();
        let (before, losses) = (turn.snapshot(), turn.losses());
        drop(turn);
        let rederiving = before.manifest().lacking || before.parts().iter().any(|part| part.rules != RULES);
        let owed = OwedPages::to(&before, collection.bulk(), plan.readers.as_ref())?;
        let rows: Vec<u64> = before.catalog().layers().iter().map(|layer| layer.rows()).collect();
        let admitted = |lent: &Lent<dyn Encoder>| Arc::new(Pass::admit(&collection, lent, &before, &plan));
        let encoding = plan.encoder.as_ref().map(admitted);
        Ok(Self {
            source,
            collection,
            lacking: before.manifest().lacking,
            begun_with: Mutex::new(before),
            rederiving,
            owed,
            unpublished_readings: UnpublishedReadings::default(),
            ledger: DiskLedger::default(),
            reading: plan.readers.clone().map(PageReading::new),
            losses,
            plan,
            folds: (threads / THREADS_A_FOLD).clamp(STEADY_FOLDS, MOST_FOLDS),
            encoding,
            worded: AtomicUsize::new(0),
            unpublished: AtomicUsize::new(0),
            pending: Mutex::default(),
            done: Mutex::default(),
            counts: Tallies::default(),
            earlier,
            changes: Mutex::default(),
            folding: Mutex::default(),
            fixed: Mutex::default(),
            resting: Mutex::default(),
            folders: Mutex::default(),
            addresses: Addresses::default(),
            marks: Mutex::new(Marks::new(&rows)),
            spared: SparedPrefixes::default(),
            held_paths: HeldPaths::default(),
            hold_batch: HoldBatch::default(),
            claims: Claims::default(),
            notes: PageNotes::default(),
            gaps: Gaps::default(),
            failed: Mutex::default(),
            skipped: Mutex::default(),
            dropped_fields: Mutex::default(),
            long_files: Mutex::default(),
            fault: Mutex::default(),
            waited: Mutex::default(),
            _writing: writing,
        })
    }

    pub(crate) fn begun_with(&self) -> Arc<Snapshot> {
        Arc::clone(&locked(&self.begun_with))
    }

    pub(crate) fn marked(&self, seen: &Position) -> bool {
        locked(&self.marks).contains(seen.layer, seen.row)
    }

    pub(crate) fn mark(&self, seen: &Position) -> bool {
        locked(&self.marks).insert(seen.layer, seen.row)
    }

    pub(crate) fn claim(&self, content: &ContentHash, kind: Option<&ConverterKind>) -> bool {
        let claimed = self.claims.take(content, || {
            let mut resting = locked(&self.resting);
            let (snapshot, io) = (self.collection.snapshot(), self.collection.working());
            let places = snapshot.places(io, content)?.into_iter().rev();
            let held = places.filter_map(|seat| Some((snapshot.parts().get(at(seat.part))?, seat.content)));
            let Some((part, number)) = held.into_iter().find(|(part, _)| current(part, kind)) else {
                return Ok(false);
            };
            if self.owed.still(&snapshot, io, content)? {
                return Ok(false);
            }
            if self.lacking && !accounted(io, &snapshot, part, number, kind)? {
                return Ok(false);
            }
            match part.opened.rows.rows_of(io, number)?.next() {
                Some(row) => resting.rest(part, row),
                None => resting.rest_on(*content),
            }
            Ok(true)
        });
        stored(self, claimed)
    }

    pub(crate) fn note(&self, entry: Entry) {
        locked(&self.done).entries.note(entry);
    }

    pub(crate) fn fail(&self, path: String, reason: String) {
        let mut failed = locked(&self.failed);
        failed.count = failed.count.saturating_add(1);
        remember(&mut failed.kept, Skipped { path, reason });
    }

    pub(crate) fn stop(&self, failure: Failure) {
        locked(&self.fault).get_or_insert(failure);
        self.encoding.iter().for_each(|pass| pass.abandon());
    }

    pub(crate) fn stopped(&self) -> bool {
        locked(&self.fault).is_some()
    }

    pub(crate) fn ended(&self) -> Ended {
        let count = locked(&self.dropped_fields).count;
        let firsts = locked(&self.dropped_fields).firsts.clone();
        let skipped = std::mem::take(&mut *locked(&self.skipped)).into_iter().collect();
        Ended {
            failed: std::mem::take(&mut *locked(&self.failed)),
            skipped,
            fault: locked(&self.fault).take(),
            dropped: count,
            dropped_fields: listed(&firsts),
            long_files: long_files(self),
        }
    }
}

pub(crate) fn let_begun_go(run: &Run) {
    let mut begun_with = locked(&run.begun_with);
    *begun_with = catalog_alone(&run.collection, &begun_with);
    drop(begun_with);
    run.encoding.iter().for_each(|pass| let_donors_go(pass));
}

pub(crate) fn viewed(run: &Run) -> Ended {
    let count = locked(&run.dropped_fields).count;
    let firsts = locked(&run.dropped_fields).firsts.clone();
    let skipped = locked(&run.skipped).iter().cloned().collect();
    Ended {
        failed: locked(&run.failed).clone(),
        skipped,
        fault: locked(&run.fault).clone(),
        dropped: count,
        dropped_fields: listed(&firsts),
        long_files: long_files(run),
    }
}

fn listed(firsts: &BTreeMap<String, FirstDropped>) -> Vec<Dropped> {
    firsts.iter().map(|(path, held)| Dropped { path: path.clone(), field: held.field.clone() }).collect()
}

fn long_files(run: &Run) -> Vec<LongFile> {
    locked(&run.long_files).iter().map(|(path, turns)| LongFile { path: path.clone(), turns: *turns }).collect()
}

pub(crate) fn note_turns(run: &Run, path: &str, turns: u64) {
    let mut long = locked(&run.long_files);
    long.insert(path.to_owned(), turns);
    if long.len() > MOST_NAMED {
        long.pop_last();
    }
}

pub(crate) fn ask_work(run: &Run) {
    run.worded.fetch_add(1, Ordering::SeqCst);
}

pub(crate) fn send(run: &Run, emit: &mut Emit<Work>, work: Word, weight: u64) {
    ask_work(run);
    emit.on(Work::Word(work), weight);
}

pub(crate) fn resend(run: &Run, emit: &mut Emit<Work>, work: Word, weight: u64) {
    ask_work(run);
    emit.again(Work::Word(work), weight);
}

pub(crate) fn finish_work(run: &Run, emit: &mut Emit<Work>) {
    let last = run.worded.fetch_sub(1, Ordering::SeqCst) == 1;
    let first_pages = run.reading.as_ref().is_some_and(|reading| reading.first.tell());
    if first_pages || last && wakes_the_sync(run) {
        emit.rouse();
    }
}

fn wakes_the_sync(run: &Run) -> bool {
    let waits_its_span = |reading: &PageReading| {
        let asked = reading.asks_to_write.load(Ordering::SeqCst);
        reading.mailbox.files_met() && !asked && !at_rest(&reading.holds) && locked(&run.done).sealed.is_empty()
    };
    !run.reading.as_ref().is_some_and(waits_its_span)
}

pub(crate) fn anything_met(run: &Run) -> bool {
    run.counts.met.load(Ordering::Relaxed) > 0 || locked(&run.failed).count > 0
}

pub(crate) fn quiet(run: &Run) -> bool {
    run.worded.load(Ordering::SeqCst) == 0
}

pub(crate) fn skip(run: &Run, path: String, reason: String) {
    run.counts.skipped.fetch_add(1, Ordering::Relaxed);
    remember(&mut locked(&run.skipped), Skipped { path, reason });
}

pub(crate) fn note_fields(run: &Run, path: &str, line: u64, count: u64, field: Option<&str>) {
    let mut dropped = locked(&run.dropped_fields);
    dropped.count = dropped.count.saturating_add(count);
    let Some(field) = field else { return };
    let earlier = dropped.firsts.get(path).is_some_and(|held| held.line <= line);
    if !earlier {
        dropped.firsts.insert(path.to_owned(), FirstDropped { line, field: field.to_owned() });
    }
    if dropped.firsts.len() > MOST_NAMED {
        dropped.firsts.pop_last();
    }
}

pub(crate) fn drawing(run: &Run) -> u64 {
    run.plan.converter.as_ref().map_or(0, |converter| converter.drawing())
}

fn current(part: &Part, wanted: Option<&ConverterKind>) -> bool {
    let converted = wanted.is_none_or(|wanted| {
        part.converts.iter().any(|conversion| conversion.name == wanted.name && conversion.version == wanted.version)
    });
    part.rules == RULES && converted
}

pub(crate) fn in_a_segment(run: &Run, content: &ContentHash, kind: Option<&ConverterKind>) -> bool {
    let stands = (|| {
        let (snapshot, io) = (run.collection.snapshot(), run.collection.working());
        let places = snapshot.places(io, content)?.into_iter().rev();
        let parts = places.filter_map(|seat| snapshot.parts().get(at(seat.part)));
        Ok(parts.into_iter().any(|part| current(part, kind)))
    })();
    stored(run, stands)
}

pub(crate) fn checked<T>(run: &Run, held: Result<T, Failure>, otherwise: T) -> T {
    held.unwrap_or_else(|failure| {
        run.stop(failure);
        otherwise
    })
}

pub(crate) fn stored(run: &Run, held: Result<bool, Failure>) -> bool {
    checked(run, held, false)
}

pub(crate) fn owner(run: &Run, file: &str) -> Owner {
    checked(run, run.addresses.owner(file), Owner::FILE)
}

pub(crate) fn located(run: &Run, path: &str) -> Option<Position> {
    checked(run, run.begun_with().catalog().locate(run.collection.bulk(), path), None)
}

pub(crate) fn entered_since(run: &Run, path: &str) -> Option<Entry> {
    checked(run, run.collection.snapshot().catalog().get(run.collection.bulk(), path), None)
}

pub(crate) fn path_held(run: &Run, path: &str) -> Option<HeldPath> {
    let snapshot = run.collection.snapshot();
    if snapshot.manifest().listed.documents == 0 {
        return None;
    }
    checked(run, snapshot.holds().get(run.collection.working(), path), None)
}

pub(crate) fn encoding_stopped(run: &Run) -> bool {
    run.encoding.as_ref().is_some_and(|pass| pass.stopped())
}
