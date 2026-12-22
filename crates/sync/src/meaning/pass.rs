use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::{at, thin, wide};
use sift_core::time::Moment;
use sift_encode::{Encoder, Encoding, MOST_BATCHES, Urgency, WorkerFault, encoding};
use sift_index::collection::Collection;
use sift_index::scan::covered;
use sift_index::snapshot::{Part, Snapshot};
use sift_index::vectors::{Extent, Vectors, bits, code, coded};
use sift_proto::message::Timing;
use sift_sched::chain::{By, Chain, Emit, Lease, Spec, Unit};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::{Attached, vector_name};

use super::{Budget, Encoded, Pass, Stopped, Stored};
use crate::work::{Chunk, Work};

pub(crate) const ENCODE: usize = 2;
const UNIT_ROWS: u32 = 256;
const LEASE_PATIENCE: Duration = Duration::from_millis(20);
const BATCH_CAP: Duration = Duration::from_millis(25);

fn stored(vector: &[f32]) -> Stored {
    Stored { signs: bits(vector), codes: code(vector).into_iter().map(i8::cast_unsigned).collect() }
}

impl Pass {
    pub(crate) fn admit(
        collection: &Arc<Collection>,
        encoder: &Arc<dyn Encoder>,
        donors: &Arc<Snapshot>,
        first: usize,
    ) -> Result<Self, Failure> {
        let key = encoder.model().weights;
        if donors.manifest().encoder.is_some_and(|held| held != key) {
            let reason = "its vectors come from another model: sync with that model, or into a new store".to_owned();
            return Err(Failure::Refused { path: collection.folder().to_owned(), reason });
        }
        Ok(Self {
            collection: Arc::clone(collection),
            encoder: Arc::clone(encoder),
            donors: Arc::clone(donors),
            done: Mutex::default(),
            failed: Mutex::default(),
            stop: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            encoded: AtomicU64::new(0),
            first,
            whole: false,
        })
    }

    pub(crate) fn fail(&self, why: Stopped) {
        locked(&self.failed).get_or_insert(why);
        self.stop.store(true, Ordering::SeqCst);
    }

    pub(crate) fn abandon(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    pub(crate) fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    pub(crate) fn finish(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.finished.store(true, Ordering::SeqCst);
    }

    pub(crate) fn count(&self) -> u64 {
        self.encoded.load(Ordering::SeqCst)
    }

    pub(crate) fn failed(&self) -> Option<Stopped> {
        locked(&self.failed).take()
    }

    pub(crate) fn feed(&self, chain: &Arc<Chain<Work>>, snapshot: &Snapshot) {
        let parts: Vec<&Part> =
            snapshot.parts().iter().filter(|part| covered(&part.vectors) < part.opened.rows.count()).collect();
        prepare(&self.done, &parts);
        feeds(chain, self.first, parts);
    }

    pub(crate) fn feed_new(&self, chain: &Arc<Chain<Work>>, snapshot: &Snapshot, ids: &[u64]) {
        if ids.is_empty() {
            return;
        }
        let parts: Vec<&Part> = snapshot
            .parts()
            .iter()
            .filter(|part| ids.contains(&part.opened.id) && covered(&part.vectors) < part.opened.rows.count())
            .collect();
        prepare(&self.done, &parts);
        feeds(chain, self.first, parts);
    }

    pub(crate) fn attach(&self) -> Result<Vec<u64>, Failure> {
        let turn = self.collection.turn();
        let before = turn.snapshot();
        let mut manifest = before.manifest().clone();
        let mut done = locked(&self.done);
        let width = self.encoder.model().width;
        let (mut added, mut complete) = (0_u64, Vec::new());
        for (part, segment) in before.parts().iter().zip(&mut manifest.segments) {
            let first = covered(&part.vectors);
            let Some(waiting) = done.get_mut(&segment.id) else { continue };
            let ready: Vec<Stored> = (first..segment.rows).map_while(|row| waiting.remove(&row)).collect();
            if ready.is_empty() {
                continue;
            }
            let rows = thin(ready.len());
            let id = self.collection.fresh();
            let signs: Vec<u8> = ready.iter().flat_map(|stored| stored.signs.iter().copied()).collect();
            let codes: Vec<u8> = ready.iter().flat_map(|stored| stored.codes.iter().copied()).collect();
            let file = coded(Extent { first, rows, width }, &signs, &codes);
            let imprint = self.collection.files().place(&vector_name(segment.id, id), &file)?;
            segment.parts.push(Attached { id, first, rows, imprint });
            added = added.saturating_add(wide(ready.len()));
            if first.saturating_add(rows) == segment.rows {
                complete.push(segment.id);
            }
        }
        drop(done);
        if added > 0 {
            manifest.encoder = Some(self.encoder.model().weights);
            turn.publish(manifest)?;
            self.encoded.fetch_add(added, Ordering::SeqCst);
        }
        Ok(complete)
    }
}

fn prepare(done: &Mutex<Encoded>, parts: &[&Part]) {
    let mut done = locked(done);
    for part in parts {
        done.entry(part.opened.id).or_default();
    }
}

fn feeds(chain: &Arc<Chain<Work>>, place: usize, mut parts: Vec<&Part>) {
    parts.sort_by_key(|part| part.opened.rows.count());
    for part in parts {
        let rows = part.opened.rows.count();
        for first in (covered(&part.vectors)..rows).step_by(at(UNIT_ROWS)) {
            let segment = Arc::clone(&part.opened);
            let count = UNIT_ROWS.min(rows.saturating_sub(first));
            let chunk = Chunk { segment, first, count, rows: Vec::new(), texts: Vec::new(), ids: Vec::new() };
            chain.feed(place, Work::Chunk(chunk), 1);
        }
    }
}

pub(crate) fn held(pass: &Pass) -> Vec<u64> {
    locked(&pass.done).keys().copied().collect()
}

pub(crate) fn holding(pass: &Pass, id: u64) -> bool {
    locked(&pass.done).contains_key(&id)
}

pub(crate) fn hold(pass: &Pass, id: u64) {
    locked(&pass.done).entry(id).or_default();
}

pub(crate) fn release(pass: &Pass, ids: &[u64]) {
    locked(&pass.done).retain(|held, _| !ids.contains(held));
}

pub(crate) fn specs(run: &Arc<Pass>) -> Vec<Spec<Work>> {
    let (reading, cutting) = (Arc::clone(run), Arc::clone(run));
    let [passages, tokens, batches] = super::ENCODE_ROOMS;
    let [reads, cuts, encodes] = super::MEANING_STAGES;
    vec![
        Spec {
            name: reads,
            room: passages,
            by: By::Pool(Box::new(move |work, emit| {
                let Work::Chunk(chunk) = work else { return };
                read(&reading, chunk, emit);
            })),
        },
        Spec {
            name: cuts,
            room: tokens,
            by: By::Pool(Box::new(move |work, emit| {
                let Work::Chunk(chunk) = work else { return };
                cut(&cutting, &chunk, emit);
            })),
        },
        Spec { name: encodes, room: batches, by: By::Lease },
    ]
}

fn read(run: &Pass, mut work: Chunk, emit: &mut Emit<Work>) {
    match unencoded(run, &work) {
        Ok(Unencoded { rows, texts }) => (work.rows, work.texts) = (rows, texts),
        Err(failure) => return run.fail(Stopped::Store(failure)),
    }
    let weight = wide(work.texts.iter().map(String::len).sum());
    emit.on(Work::Chunk(work), weight);
}

struct Unencoded {
    rows: Vec<u32>,
    texts: Vec<String>,
}

fn unencoded(run: &Pass, work: &Chunk) -> Result<Unencoded, Failure> {
    let io = run.collection.bulk();
    let (mut rows, mut places) = (Vec::new(), Vec::new());
    let end = work.first.saturating_add(work.count);
    for (row, keyed) in (work.first..).zip(work.segment.rows.keyed(io, work.first..end)?) {
        if let Some(held) = kept(run, io, &keyed.key)? {
            locked(&run.done).entry(work.segment.id).or_default().insert(row, held);
        } else {
            rows.push(row);
            places.push(keyed.span);
        }
    }
    Ok(Unencoded { rows, texts: work.segment.passages(io, &places)? })
}

fn kept(run: &Pass, io: Io<'_>, key: &[u8; 16]) -> Result<Option<Stored>, Failure> {
    let width = run.encoder.model().width;
    for part in run.donors.parts().iter().filter(|part| !part.vectors.is_empty()) {
        let Some(row) = part.opened.rows.keys().find(io, key)? else { continue };
        let holding = |vectors: &&Arc<Vectors>| {
            vectors.width() == width && row.checked_sub(vectors.first()).is_some_and(|local| local < vectors.rows())
        };
        if let Some(vectors) = part.vectors.iter().find(holding) {
            let local = row.saturating_sub(vectors.first());
            let one = local..local.saturating_add(1);
            let (signs, codes) = (vectors.bits(io, one.clone())?, vectors.codes(io, one)?);
            return Ok(Some(Stored { signs, codes }));
        }
    }
    Ok(None)
}

fn cut(run: &Pass, work: &Chunk, emit: &mut Emit<Work>) {
    let mut cut = Vec::with_capacity(work.texts.len());
    for (row, text) in work.rows.iter().zip(&work.texts) {
        match run.encoder.tokens(text, false) {
            Ok(ids) => cut.push((*row, ids)),
            Err(fault) => return run.fail(Stopped::Model(fault)),
        }
    }
    cut.sort_by_key(|(_, ids)| ids.len());
    for (first, ids) in cut {
        let weight = wide(ids.len());
        let segment = Arc::clone(&work.segment);
        let chunk = Chunk { segment, first, count: 1, rows: Vec::new(), texts: Vec::new(), ids };
        emit.on(Work::Chunk(chunk), weight);
    }
}

struct InFlight {
    lease: Lease<Work>,
    pending: Encoding,
    area: u64,
    started: Moment,
}

pub(crate) fn encode(run: &Pass, chain: &Arc<Chain<Work>>) {
    let wrapped = std::panic::AssertUnwindSafe(|| {
        let mut budget = Budget::fresh();
        let most_rows = at(run.encoder.model().most_rows);
        let mut flight = VecDeque::new();
        while !run.stopped() {
            stock(run, chain, &mut flight, most_rows, budget);
            let Some(one) = flight.pop_front() else { continue };
            if let Err(fault) = finish(run, &mut budget, one) {
                run.fail(Stopped::Model(fault));
            }
        }
    });
    if let Err(payload) = std::panic::catch_unwind(wrapped) {
        run.fail(Stopped::Broken(sift_sched::pool::Lost::Broke(unwound(&payload)).to_string()));
    }
    if run.whole {
        chain.halt();
    } else {
        drain(run, chain);
    }
}

fn unwound(payload: &Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .map_or_else(|| "the encoder thread unwound without a message".to_owned(), Clone::clone)
}

fn drain(run: &Pass, chain: &Arc<Chain<Work>>) {
    while !run.finished.load(Ordering::SeqCst) {
        let Some(lease) = chain.lease(run.first.saturating_add(ENCODE), LEASE_PATIENCE, &|_, _| true) else {
            continue;
        };
        lease.finish(Vec::new());
    }
}

fn stock(run: &Pass, chain: &Arc<Chain<Work>>, flight: &mut VecDeque<InFlight>, most_rows: usize, budget: Budget) {
    while flight.len() < MOST_BATCHES && !run.stopped() {
        let Some(given) = leased(run, chain, most_rows, budget) else { return };
        match begin(run, given) {
            Ok(one) => flight.push_back(one),
            Err(fault) => {
                run.fail(Stopped::Model(fault));
                return;
            }
        }
    }
}

fn leased(run: &Pass, chain: &Arc<Chain<Work>>, most_rows: usize, budget: Budget) -> Option<Lease<Work>> {
    let timing = &run.encoder.model().timing;
    let fits = |taken: &[Unit<Work>], next: &Unit<Work>| {
        let rows = taken.len().saturating_add(1);
        if rows > most_rows {
            return false;
        }
        let longest = taken.iter().map(|unit| unit.weight).max().unwrap_or(0).max(next.weight);
        if timing.shapes.is_empty() { budget.admits(rows, longest) } else { within_cap(timing, rows, longest) }
    };
    chain.lease(run.first.saturating_add(ENCODE), LEASE_PATIENCE, &fits)
}

fn within_cap(timing: &Timing, rows: usize, tokens: u64) -> bool {
    let rows = u32::try_from(rows).unwrap_or(u32::MAX);
    let tokens = u32::try_from(tokens).unwrap_or(u32::MAX);
    timing.estimate(rows, tokens).is_some_and(|spent| spent <= BATCH_CAP)
}

fn begin(run: &Pass, lease: Lease<Work>) -> Result<InFlight, WorkerFault> {
    let started = run.collection.clock().now();
    let area =
        wide(lease.units().len()).saturating_mul(lease.units().iter().map(|unit| unit.weight).max().unwrap_or(1));
    let mut rows = Vec::new();
    for unit in lease.units() {
        let Work::Chunk(chunk) = &unit.item else { continue };
        rows.push(chunk.ids.clone());
    }
    let pending = encoding(run.encoder.as_ref(), rows, Urgency::Bulk)?;
    Ok(InFlight { lease, pending, area, started })
}

fn finish(run: &Pass, budget: &mut Budget, one: InFlight) -> Result<(), WorkerFault> {
    let InFlight { lease, pending, area, started } = one;
    let vectors = pending.finish()?;
    deposit(run, lease.units(), &vectors);
    lease.finish(Vec::new());
    *budget = Budget::tuned(area, run.collection.clock().now().since(started));
    Ok(())
}

fn deposit(run: &Pass, units: &[Unit<Work>], vectors: &[Vec<f32>]) {
    let mut done = locked(&run.done);
    for (unit, vector) in units.iter().zip(vectors) {
        let Work::Chunk(chunk) = &unit.item else { continue };
        done.entry(chunk.segment.id).or_default().insert(chunk.first, stored(vector));
    }
}
