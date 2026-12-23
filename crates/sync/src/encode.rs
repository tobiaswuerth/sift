use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::{at, wide};
use sift_core::time::Moment;
use sift_encode::{Encoder, Encoding, MOST_BATCHES, Urgency, WorkerFault, encoding, unwhole};
use sift_index::snapshot::Snapshot;
use sift_index::vectors::{Vectors, bits, code};
use sift_proto::message::Timing;
use sift_sched::chain::{By, Chain, Emit, Lease, Spec, Unit};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::control::{accompanied, vouched};
use crate::pass::{Pass, Stopped, Stored, count_restart, finished};
use crate::promise::Lent;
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
const RENEWAL_LOOK: Duration = Duration::from_millis(20);
pub const BATCH_TRIES: u32 = 3;
const UNRENEWED: &str = "the model failed and was not started anew";
const ANOTHER: &str = "what came in its place is broken too, or another model";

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
    for (row, keyed) in (work.first..).zip(work.segment.rows.keyed(io, work.first..end)?) {
        if let Some(held) = kept(&Donated { donors: &run.donors, io }, &keyed.key)? {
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
}

fn kept(donated: &Donated<'_>, key: &[u8; 16]) -> Result<Option<Stored>, Failure> {
    let io = donated.io;
    for part in donated.donors.parts().iter().filter(|part| !part.vectors.is_empty()) {
        let Some(row) = part.opened.rows.keys().find(io, key)? else { continue };
        let holding =
            |vectors: &&Arc<Vectors>| row.checked_sub(vectors.first()).is_some_and(|local| local < vectors.rows());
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
    batch: Batch,
    sent_to: Arc<dyn Encoder>,
    pending: Encoding,
    area: u64,
    started: Moment,
}

struct Batch {
    lease: Lease<Work>,
    tries: u32,
}

struct Pace {
    budget: Budget,
    freed: Moment,
}

struct Flights<'a> {
    run: &'a Pass,
    chain: &'a Arc<Chain<Work>>,
    encoder: Arc<dyn Encoder>,
    flight: VecDeque<InFlight>,
    again: VecDeque<Batch>,
    pace: Pace,
}

pub(crate) fn encode(run: &Pass, chain: &Arc<Chain<Work>>) {
    let wrapped = std::panic::AssertUnwindSafe(|| {
        let Some(encoder) = awaited(run) else { return };
        let pace = Pace { budget: Budget::fresh(), freed: Moment::default() };
        let mut flights = Flights { run, chain, encoder, flight: VecDeque::new(), again: VecDeque::new(), pace };
        while !run.stopped() {
            flights.turn();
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

impl Flights<'_> {
    fn turn(&mut self) {
        if self.encoder.broken().is_some() && !self.renewed() {
            return;
        }
        self.stock();
        let Some(one) = self.flight.pop_front_if(|one| one.pending.arrived(FLIGHT_LOOK)) else { return };
        self.settle(one);
    }

    fn renewed(&mut self) -> bool {
        let before = self.encoder.model().weights;
        while !self.run.stopped() {
            match self.run.loan.asked(RENEWAL_LOOK) {
                Lent::Loading => {}
                Lent::Failed(why) => self.run.fail(Stopped::Unready(format!("{UNRENEWED}: {why}"))),
                Lent::Ready(fresh) if fresh.broken().is_some() || fresh.model().weights != before => {
                    self.run.fail(Stopped::Unready(format!("{UNRENEWED}: {ANOTHER}")));
                }
                Lent::Ready(fresh) => {
                    count_restart(self.run);
                    self.encoder = fresh;
                    return true;
                }
            }
        }
        false
    }

    fn stock(&mut self) {
        while self.flight.len() < MOST_BATCHES && !self.run.stopped() {
            let Some(batch) = self.again.pop_front().or_else(|| self.leased()) else { return };
            match self.begun(batch) {
                Ok(one) => self.flight.push_back(one),
                Err(unsent) => return self.retry(unsent),
            }
        }
    }

    fn leased(&self) -> Option<Batch> {
        let model = self.encoder.model();
        let (timing, most_rows, budget) = (&model.timing, at(model.most_rows), self.pace.budget);
        let fits = |taken: &[Unit<Work>], next: &Unit<Work>| {
            let rows = taken.len().saturating_add(1);
            if rows > most_rows {
                return false;
            }
            let longest = taken.iter().map(|unit| unit.weight).max().unwrap_or(0).max(next.weight);
            if timing.shapes.is_empty() { budget.admits(rows, longest) } else { within_cap(timing, rows, longest) }
        };
        let lease = self.chain.lease(self.run.first.saturating_add(ENCODE), LEASE_PATIENCE, &fits)?;
        Some(Batch { lease, tries: 0 })
    }

    fn begun(&self, batch: Batch) -> Result<InFlight, Unsent> {
        let started = self.run.collection.clock().now();
        let units = batch.lease.units();
        let area = wide(units.len()).saturating_mul(units.iter().map(|unit| unit.weight).max().unwrap_or(1));
        let encoder = self.encoder.as_ref();
        let rows = units
            .iter()
            .filter_map(|unit| if let Work::Chunk(chunk) = &unit.item { Some(chunk.ids.clone()) } else { None });
        let rows: Vec<Vec<u32>> = rows.collect();
        let rows = if batch.tries > 0 { accompanied(encoder, &rows) } else { Ok(rows) };
        match rows.and_then(|rows| encoding(encoder, rows, Urgency::Bulk)) {
            Ok(pending) => Ok(InFlight { batch, sent_to: Arc::clone(&self.encoder), pending, area, started }),
            Err(fault) => Err(Unsent { batch, fault, gone: self.encoder.broken().is_some() }),
        }
    }

    fn settle(&mut self, one: InFlight) {
        let InFlight { batch, sent_to, pending, area, started } = one;
        let rows = match pending.judged() {
            Ok(rows) => rows,
            Err(fault) => return self.retry(Unsent { batch, fault, gone: sent_to.broken().is_some() }),
        };
        let rows = if batch.tries > 0 {
            vouched(sent_to.as_ref(), &rows)
        } else {
            Some(rows).filter(|rows| rows.iter().any(Option::is_some))
        };
        let Some(rows) = rows else { return self.doubt(batch) };
        if let Err(why) = deposit(self.run, batch.lease.units(), &rows) {
            return self.run.fail(why);
        }
        batch.lease.finish(Vec::new());
        let now = self.run.collection.clock().now();
        self.pace = Pace { budget: Budget::tuned(area, now.since(started.max(self.pace.freed))), freed: now };
    }

    fn doubt(&mut self, batch: Batch) {
        if batch.tries > 0 {
            self.run.fail(Stopped::Model(unwhole()));
        } else {
            self.again.push_back(Batch { tries: 1, ..batch });
        }
    }

    fn retry(&mut self, unsent: Unsent) {
        let Unsent { batch, fault, gone } = unsent;
        let tries = batch.tries.saturating_add(1);
        if !gone {
            self.run.fail(Stopped::Model(fault));
        } else if tries >= BATCH_TRIES {
            self.run.fail(Stopped::Tried { fault, tries });
        } else {
            self.again.push_back(Batch { lease: batch.lease, tries });
        }
    }
}

struct Unsent {
    batch: Batch,
    fault: WorkerFault,
    gone: bool,
}

fn within_cap(timing: &Timing, rows: usize, tokens: u64) -> bool {
    let rows = u32::try_from(rows).unwrap_or(u32::MAX);
    let tokens = u32::try_from(tokens).unwrap_or(u32::MAX);
    timing.estimate(rows, tokens).is_some_and(|spent| spent <= BATCH_CAP)
}

fn deposit(run: &Pass, units: &[Unit<Work>], rows: &[Option<Vec<f32>>]) -> Result<(), Stopped> {
    for (unit, row) in units.iter().zip(rows) {
        let Work::Chunk(chunk) = &unit.item else { continue };
        let width = at(run.width(chunk.encoder.as_ref()));
        let kept = row.as_deref().map(|vector| stored(vector.get(..width).unwrap_or(vector)));
        let kept = match kept.filter(|kept| kept.codes.iter().any(|code| *code != 0)) {
            Some(kept) => kept,
            None => leave_out(run, chunk).map(|()| stored(&vec![0.0; width]))?,
        };
        locked(&run.done).entry(chunk.segment.id).or_default().insert(chunk.first, kept);
    }
    Ok(())
}

fn leave_out(run: &Pass, chunk: &Chunk) -> Result<(), Stopped> {
    let holder = holder(run, chunk).map_err(Stopped::Store)?;
    if locked(&run.numberless).admitted(holder) { Ok(()) } else { Err(Stopped::Numberless) }
}

fn holder(run: &Pass, chunk: &Chunk) -> Result<Option<String>, Failure> {
    let io = run.collection.bulk();
    let Some(span) = chunk.segment.rows.span(io, chunk.first)? else { return Ok(None) };
    let Some(content) = chunk.segment.texts.content(io, span.content)? else { return Ok(None) };
    Ok(run.collection.snapshot().catalog().holders(io, &content.hash, 1)?.pop())
}
