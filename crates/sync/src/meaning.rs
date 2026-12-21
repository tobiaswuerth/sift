use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::{at, thin, wide};
use sift_core::time::Moment;
use sift_encode::{Encoder, MOST_BATCHES, Submitted, Urgency, WorkerFault};
use sift_index::collection::Collection;
use sift_index::scan::covered;
use sift_index::snapshot::{Opened, Snapshot};
use sift_index::vectors::{Extent, Vectors, bits, code, coded};
use sift_proto::message::Timing;
use sift_sched::chain::{By, Chain, Emit, Lease, Spec, StageReport, Unit};
use sift_sched::pool::{Alongside, Pool, alongside};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::{Attached, vector_name};

use crate::merge::joins;

const UNIT_ROWS: u32 = 256;
const ENCODE: usize = 2;
const LEASE_PATIENCE: Duration = Duration::from_millis(20);
const BATCH_CAP: Duration = Duration::from_millis(25);
const AIM: Duration = Duration::from_millis(200);
const FIRST: u64 = 1 << 14;
const LEAST_BUDGET: u64 = 1 << 11;
const MOST_BUDGET: u64 = 1 << 18;
pub const MEANING_STAGES: [&str; 3] = ["passages", "tokenize", "encode"];
const ENCODE_ROOMS: [u64; 3] = [1 << 20, 64 << 20, 1 << 22];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub area: u64,
}

impl Budget {
    #[must_use]
    pub const fn fresh() -> Self {
        Self { area: FIRST }
    }

    #[must_use]
    pub fn admits(&self, rows: usize, longest: u64) -> bool {
        wide(rows).saturating_mul(longest) <= self.area
    }

    #[must_use]
    pub fn tuned(area: u64, spent: Duration) -> Self {
        let nanos = u64::try_from(spent.as_nanos()).unwrap_or(u64::MAX).max(1);
        let aim = u64::try_from(AIM.as_nanos()).unwrap_or(u64::MAX);
        let budget = u128::from(area).saturating_mul(u128::from(aim)).checked_div(u128::from(nanos));
        let limit = budget.map_or(MOST_BUDGET, |budget| u64::try_from(budget).unwrap_or(MOST_BUDGET));
        Self { area: limit.clamp(LEAST_BUDGET, MOST_BUDGET) }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meaning {
    pub encoded: u64,
    pub stages: Vec<StageReport>,
    pub elapsed: Duration,
    pub failed: Option<Stopped>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    Model(WorkerFault),
    Store(Failure),
    Broken(String),
}

impl fmt::Display for Stopped {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(fault) => fault.fmt(shown),
            Self::Store(failure) => failure.fmt(shown),
            Self::Broken(reason) => write!(shown, "the encoding stopped on an internal error: {reason}"),
        }
    }
}

struct Chunk {
    segment: Arc<Opened>,
    first: u32,
    count: u32,
    rows: Vec<u32>,
    texts: Vec<String>,
    ids: Vec<u32>,
}

struct Stored {
    signs: Vec<u8>,
    codes: Vec<u8>,
}
type Encoded = BTreeMap<u64, BTreeMap<u32, Stored>>;

fn stored(vector: &[f32]) -> Stored {
    Stored { signs: bits(vector), codes: code(vector).into_iter().map(i8::cast_unsigned).collect() }
}

struct Pass {
    collection: Arc<Collection>,
    encoder: Arc<dyn Encoder>,
    donors: Arc<Snapshot>,
    done: Mutex<Encoded>,
    failed: Mutex<Option<Stopped>>,
    stop: AtomicBool,
    encoded: AtomicU64,
}

impl Pass {
    fn fail(&self, why: Stopped) {
        locked(&self.failed).get_or_insert(why);
        self.stop.store(true, Ordering::SeqCst);
    }
}

pub fn encoded(
    pool: &Pool,
    collection: &Arc<Collection>,
    encoder: &Arc<dyn Encoder>,
    every: Duration,
    seen: &(dyn Fn(Vec<StageReport>) + Sync),
) -> Result<Meaning, Failure> {
    let started = collection.clock().now();
    let snapshot = collection.snapshot();
    let key = encoder.model().weights;
    if snapshot.manifest().encoder.is_some_and(|held| held != key) {
        let reason = "its vectors come from another model: sync with that model, or into a new store".to_owned();
        return Err(Failure::Refused { path: collection.folder().to_owned(), reason });
    }
    let run = Arc::new(Pass {
        collection: Arc::clone(collection),
        encoder: Arc::clone(encoder),
        donors: Arc::clone(&snapshot),
        done: Mutex::default(),
        failed: Mutex::default(),
        stop: AtomicBool::new(false),
        encoded: AtomicU64::new(0),
    });
    let chain = pool.chain(stages(&run));
    seen(chain.report());
    feed(&chain, &snapshot);
    let encoding = || {
        let _watch = Watch { run: &run, chain: &chain };
        encode(&run, &chain);
    };
    let Alongside { jobs: encoding, main: published } = alongside(vec![encoding], || {
        let mut published = Ok(());
        while published.is_ok() && !chain.wait_dry(every) {
            published = attach(&run).and_then(|()| joins(&run.collection));
            seen(chain.report());
        }
        run.stop.store(true, Ordering::SeqCst);
        published
    });
    pool.release(&chain);
    if let Some(reason) = chain.broken() {
        run.fail(Stopped::Broken(reason));
    }
    for lost in encoding.into_iter().filter_map(Result::err) {
        run.fail(Stopped::Broken(lost.to_string()));
    }
    published?;
    attach(&run)?;
    joins(&run.collection)?;
    Ok(Meaning {
        encoded: run.encoded.load(Ordering::SeqCst),
        stages: chain.report(),
        elapsed: collection.clock().now().since(started),
        failed: locked(&run.failed).take(),
    })
}

struct Watch<'a> {
    run: &'a Pass,
    chain: &'a Chain<Chunk>,
}

impl Drop for Watch<'_> {
    fn drop(&mut self) {
        if !self.run.stop.load(Ordering::SeqCst) {
            self.chain.halt();
        }
    }
}

fn feed(chain: &Chain<Chunk>, snapshot: &Snapshot) {
    let mut smallest: Vec<_> = snapshot.parts().iter().collect();
    smallest.sort_by_key(|part| part.opened.rows.count());
    for part in smallest {
        let rows = part.opened.rows.count();
        for first in (covered(&part.vectors)..rows).step_by(at(UNIT_ROWS)) {
            let segment = Arc::clone(&part.opened);
            let count = UNIT_ROWS.min(rows.saturating_sub(first));
            chain.feed(0, Chunk { segment, first, count, rows: Vec::new(), texts: Vec::new(), ids: Vec::new() }, 1);
        }
    }
}

fn stages(run: &Arc<Pass>) -> Vec<Spec<Chunk>> {
    let (reading, cutting) = (Arc::clone(run), Arc::clone(run));
    let [passages, tokens, batches] = ENCODE_ROOMS;
    let [reads, cuts, encodes] = MEANING_STAGES;
    vec![
        Spec { name: reads, room: passages, by: By::Pool(Box::new(move |work, emit| read(&reading, work, emit))) },
        Spec { name: cuts, room: tokens, by: By::Pool(Box::new(move |work, emit| cut(&cutting, &work, emit))) },
        Spec { name: encodes, room: batches, by: By::Lease },
    ]
}

fn read(run: &Pass, mut work: Chunk, emit: &mut Emit<Chunk>) {
    match unencoded(run, &work) {
        Ok(Unencoded { rows, texts }) => (work.rows, work.texts) = (rows, texts),
        Err(failure) => return run.fail(Stopped::Store(failure)),
    }
    let weight = wide(work.texts.iter().map(String::len).sum());
    emit.on(work, weight);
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

fn cut(run: &Pass, work: &Chunk, emit: &mut Emit<Chunk>) {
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
        emit.on(Chunk { segment, first, count: 1, rows: Vec::new(), texts: Vec::new(), ids }, weight);
    }
}

struct InFlight {
    lease: Lease<Chunk>,
    pending: Submitted,
    area: u64,
    started: Moment,
}

fn encode(run: &Pass, chain: &Arc<Chain<Chunk>>) {
    let mut budget = Budget::fresh();
    let most_rows = run.encoder.most_rows();
    let mut flight = VecDeque::new();
    while !run.stop.load(Ordering::SeqCst) {
        stock(run, chain, &mut flight, most_rows, budget);
        let Some(one) = flight.pop_front() else { continue };
        if let Err(fault) = finish(run, &mut budget, one) {
            run.fail(Stopped::Model(fault));
        }
    }
    chain.halt();
}

fn stock(run: &Pass, chain: &Arc<Chain<Chunk>>, flight: &mut VecDeque<InFlight>, most_rows: usize, budget: Budget) {
    while flight.len() < MOST_BATCHES && !run.stop.load(Ordering::SeqCst) {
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

fn leased(run: &Pass, chain: &Arc<Chain<Chunk>>, most_rows: usize, budget: Budget) -> Option<Lease<Chunk>> {
    let timing = &run.encoder.model().timing;
    let fits = |taken: &[Unit<Chunk>], next: &Unit<Chunk>| {
        let rows = taken.len().saturating_add(1);
        if rows > most_rows {
            return false;
        }
        let longest = taken.iter().map(|unit| unit.weight).max().unwrap_or(0).max(next.weight);
        if timing.shapes.is_empty() { budget.admits(rows, longest) } else { within_cap(timing, rows, longest) }
    };
    chain.lease(ENCODE, LEASE_PATIENCE, &fits)
}

fn within_cap(timing: &Timing, rows: usize, tokens: u64) -> bool {
    let rows = u32::try_from(rows).unwrap_or(u32::MAX);
    let tokens = u32::try_from(tokens).unwrap_or(u32::MAX);
    timing.estimate(rows, tokens).is_some_and(|spent| spent <= BATCH_CAP)
}

fn begin(run: &Pass, lease: Lease<Chunk>) -> Result<InFlight, WorkerFault> {
    let started = run.collection.clock().now();
    let area =
        wide(lease.units().len()).saturating_mul(lease.units().iter().map(|unit| unit.weight).max().unwrap_or(1));
    let rows: Vec<Vec<u32>> = lease.units().iter().map(|unit| unit.item.ids.clone()).collect();
    let pending = run.encoder.submit(rows, Urgency::Bulk)?;
    Ok(InFlight { lease, pending, area, started })
}

fn finish(run: &Pass, budget: &mut Budget, one: InFlight) -> Result<(), WorkerFault> {
    let InFlight { lease, pending, area, started } = one;
    let vectors = pending.finish(run.encoder.as_ref())?;
    deposit(run, lease.units(), &vectors);
    lease.finish(Vec::new());
    *budget = Budget::tuned(area, run.collection.clock().now().since(started));
    Ok(())
}

fn deposit(run: &Pass, units: &[Unit<Chunk>], vectors: &[Vec<f32>]) {
    let mut done = locked(&run.done);
    for (unit, vector) in units.iter().zip(vectors) {
        done.entry(unit.item.segment.id).or_default().insert(unit.item.first, stored(vector));
    }
}

fn attach(run: &Pass) -> Result<(), Failure> {
    let turn = run.collection.turn();
    let before = turn.snapshot();
    let mut manifest = before.manifest().clone();
    let mut done = locked(&run.done);
    let width = run.encoder.model().width;
    let mut added = 0_u64;
    for (part, segment) in before.parts().iter().zip(&mut manifest.segments) {
        let first = covered(&part.vectors);
        let rows = done.entry(segment.id).or_default();
        let ready: Vec<Stored> = (first..segment.rows).map_while(|row| rows.remove(&row)).collect();
        if !ready.is_empty() {
            let id = run.collection.fresh();
            let signs: Vec<u8> = ready.iter().flat_map(|stored| stored.signs.iter().copied()).collect();
            let codes: Vec<u8> = ready.iter().flat_map(|stored| stored.codes.iter().copied()).collect();
            let file = coded(Extent { first, rows: thin(ready.len()), width }, &signs, &codes);
            let imprint = run.collection.files().place(&vector_name(segment.id, id), &file)?;
            segment.parts.push(Attached { id, first, rows: thin(ready.len()), imprint });
            added = added.saturating_add(wide(ready.len()));
        }
    }
    drop(done);
    if added > 0 {
        manifest.encoder = Some(run.encoder.model().weights);
        turn.publish(manifest)?;
        run.encoded.fetch_add(added, Ordering::SeqCst);
    }
    Ok(())
}
