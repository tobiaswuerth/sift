use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::{at, wide};
use sift_core::time::Moment;
use sift_encode::{Encoder, Encoding, MOST_BATCHES, Urgency, WorkerFault, encoding};
use sift_index::snapshot::Snapshot;
use sift_index::vectors::{Vectors, bits, code};
use sift_proto::message::Timing;
use sift_sched::chain::{By, Chain, Emit, Lease, Spec, Unit};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::pass::{Pass, Stopped, Stored, finished};
use crate::work::{Chunk, Work};

const AIM: Duration = Duration::from_millis(200);
const FIRST: u64 = 1 << 14;
const LEAST_BUDGET: u64 = 1 << 11;
const MOST_BUDGET: u64 = 1 << 18;
pub const MEANING_STAGES: [&str; 3] = ["passages", "tokenize", "encode"];
const ENCODE_ROOMS: [u64; 3] = [1 << 20, 64 << 20, 1 << 22];
const ENCODE: usize = MEANING_STAGES.len().saturating_sub(1);
const LEASE_PATIENCE: Duration = Duration::from_millis(20);
const BATCH_CAP: Duration = Duration::from_millis(25);
const FLIGHT_LOOK: Duration = Duration::from_millis(20);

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

fn stored(vector: &[f32]) -> Stored {
    Stored { signs: bits(vector), codes: code(vector).into_iter().map(i8::cast_unsigned).collect() }
}

pub(crate) fn specs(run: &Arc<Pass>) -> Vec<Spec<Work>> {
    let (reading, cutting) = (Arc::clone(run), Arc::clone(run));
    let [passages, tokens, batches] = ENCODE_ROOMS;
    let [reads, cuts, encodes] = MEANING_STAGES;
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
    let width = work.encoder.model().width;
    for (row, keyed) in (work.first..).zip(work.segment.rows.keyed(io, work.first..end)?) {
        if let Some(held) = kept(&Donated { donors: &run.donors, io, width }, &keyed.key)? {
            locked(&run.done).entry(work.segment.id).or_default().insert(row, held);
        } else {
            rows.push(row);
            places.push(keyed.span);
        }
    }
    Ok(Unencoded { rows, texts: work.segment.passages(io, &places)? })
}

struct Donated<'a> {
    donors: &'a Snapshot,
    io: Io<'a>,
    width: u32,
}

fn kept(donated: &Donated<'_>, key: &[u8; 16]) -> Result<Option<Stored>, Failure> {
    let (io, width) = (donated.io, donated.width);
    for part in donated.donors.parts().iter().filter(|part| !part.vectors.is_empty()) {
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
        match work.encoder.tokens(text, false) {
            Ok(ids) => cut.push((*row, ids)),
            Err(fault) => return run.fail(Stopped::Model(fault)),
        }
    }
    cut.sort_by_key(|(_, ids)| ids.len());
    for (first, ids) in cut {
        let weight = wide(ids.len());
        let (segment, encoder) = (Arc::clone(&work.segment), Arc::clone(&work.encoder));
        let chunk = Chunk { segment, first, count: 1, rows: Vec::new(), texts: Vec::new(), ids, encoder };
        emit.on(Work::Chunk(chunk), weight);
    }
}

struct InFlight {
    lease: Lease<Work>,
    pending: Encoding,
    area: u64,
    started: Moment,
}

struct Pace {
    budget: Budget,
    freed: Moment,
}

pub(crate) fn encode(run: &Pass, chain: &Arc<Chain<Work>>) {
    let wrapped = std::panic::AssertUnwindSafe(|| {
        let Some(encoder) = awaited(run) else { return };
        let mut pace = Pace { budget: Budget::fresh(), freed: Moment::default() };
        let mut flight = VecDeque::new();
        while !run.stopped() {
            stock(&Driven { run, chain, encoder: &encoder }, &mut flight, pace.budget);
            let Some(one) = flight.pop_front_if(|one| one.pending.arrived(FLIGHT_LOOK)) else { continue };
            if let Err(fault) = finish(run, &mut pace, one) {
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

fn awaited(run: &Pass) -> Option<Arc<dyn Encoder>> {
    let mut held = run.loan.encoder();
    while held.is_none() && !run.stopped() {
        held = run.loan.napped();
    }
    held
}

fn unwound(payload: &Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .map_or_else(|| "the encoder thread unwound without a message".to_owned(), Clone::clone)
}

fn drain(run: &Pass, chain: &Arc<Chain<Work>>) {
    while !finished(run) {
        let Some(lease) = chain.lease(run.first.saturating_add(ENCODE), LEASE_PATIENCE, &|_, _| true) else {
            continue;
        };
        lease.finish(Vec::new());
    }
}

struct Driven<'a> {
    run: &'a Pass,
    chain: &'a Arc<Chain<Work>>,
    encoder: &'a Arc<dyn Encoder>,
}

fn stock(driven: &Driven<'_>, flight: &mut VecDeque<InFlight>, budget: Budget) {
    let run = driven.run;
    while flight.len() < MOST_BATCHES && !run.stopped() {
        let Some(given) = leased(driven, budget) else { return };
        match begin(driven, given) {
            Ok(one) => flight.push_back(one),
            Err(fault) => {
                run.fail(Stopped::Model(fault));
                return;
            }
        }
    }
}

fn leased(driven: &Driven<'_>, budget: Budget) -> Option<Lease<Work>> {
    let (run, chain, model) = (driven.run, driven.chain, driven.encoder.model());
    let (timing, most_rows) = (&model.timing, at(model.most_rows));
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

fn begin(driven: &Driven<'_>, lease: Lease<Work>) -> Result<InFlight, WorkerFault> {
    let started = driven.run.collection.clock().now();
    let area =
        wide(lease.units().len()).saturating_mul(lease.units().iter().map(|unit| unit.weight).max().unwrap_or(1));
    let mut rows = Vec::new();
    for unit in lease.units() {
        let Work::Chunk(chunk) = &unit.item else { continue };
        rows.push(chunk.ids.clone());
    }
    let pending = encoding(driven.encoder.as_ref(), rows, Urgency::Bulk)?;
    Ok(InFlight { lease, pending, area, started })
}

fn finish(run: &Pass, pace: &mut Pace, one: InFlight) -> Result<(), WorkerFault> {
    let InFlight { lease, pending, area, started } = one;
    let vectors = pending.finish()?;
    deposit(run, lease.units(), &vectors);
    lease.finish(Vec::new());
    let now = run.collection.clock().now();
    *pace = Pace { budget: Budget::tuned(area, now.since(started.max(pace.freed))), freed: now };
    Ok(())
}

fn deposit(run: &Pass, units: &[Unit<Work>], vectors: &[Vec<f32>]) {
    let mut done = locked(&run.done);
    for (unit, vector) in units.iter().zip(vectors) {
        let Work::Chunk(chunk) = &unit.item else { continue };
        done.entry(chunk.segment.id).or_default().insert(chunk.first, stored(vector));
    }
}
