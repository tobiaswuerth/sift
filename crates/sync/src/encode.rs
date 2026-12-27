use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sift_core::held::{locked, nap};
use sift_core::num::{at, wide};
use sift_core::time::Moment;
use sift_encode::{Encoder, Encoding, MOST_BATCHES, Urgency, WorkerFault, encoding, unwhole};
use sift_index::blanks::blank;
use sift_index::snapshot::Snapshot;
use sift_index::vectors::Vectors;
use sift_proto::message::Timing;
use sift_sched::chain::{By, Chain, Emit, Lease, Spec, Unit};
use sift_sched::pool::unbroken;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::control::{accompanied, vouched};
use crate::deposit::{JudgedRows, deposit, leave_out, take_over};
use crate::pass::{Pass, Stopped, count_restart, finished, heed_recall, restarts};
use crate::plan::WORD_COUNT;
use crate::work::{Chunk, Work};

const AIM: Duration = Duration::from_millis(200);
const FIRST: u64 = 1 << 14;
const LEAST_BUDGET: u64 = 1 << 11;
const MOST_BUDGET: u64 = 1 << 18;
pub const MEANING_STAGES: [&str; 3] = ["passages", "tokenize", "encode"];
const ENCODE_ROOMS: [u64; 3] = [1 << 20, 64 << 20, 1 << 22];
const ENCODE: usize = WORD_COUNT.saturating_add(MEANING_STAGES.len()).saturating_sub(1);
const LEASE_PATIENCE: Duration = Duration::from_millis(20);
const BATCH_CAP: Duration = Duration::from_millis(25);
const FLIGHT_LOOK: Duration = Duration::from_millis(20);
pub const BATCH_TRIES: u32 = 3;
const BORNE_ENDS: u64 = 5;
const BATCHES_AN_END: u64 = 20;

#[must_use]
pub fn borne_ends(batches: u64) -> u64 {
    BORNE_ENDS.max(batches / BATCHES_AN_END)
}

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
        if let Some(codes) = kept(&Donated { donors: &run.donors, io }, &keyed.key)? {
            if blank(&codes) {
                take_over(run, &work.segment, row)?;
            }
            locked(&run.done).entry(work.segment.id).or_default().insert(row, codes);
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

fn kept(donated: &Donated<'_>, key: &[u8; 16]) -> Result<Option<Vec<u8>>, Failure> {
    let io = donated.io;
    for part in donated.donors.parts().iter().filter(|part| !part.vectors.is_empty()) {
        let Some(row) = part.opened.rows.keys().find(io, key)? else { continue };
        let holding =
            |vectors: &&Arc<Vectors>| row.checked_sub(vectors.first()).is_some_and(|local| local < vectors.rows());
        if let Some(vectors) = part.vectors.iter().find(holding) {
            let local = row.saturating_sub(vectors.first());
            let one = local..local.saturating_add(1);
            return vectors.codes(io, one).map(Some);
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
    doubted: Vec<usize>,
}

impl Batch {
    const fn accompanied(&self) -> bool {
        self.tries > 0 || !self.doubted.is_empty()
    }

    fn places(&self) -> Vec<usize> {
        if self.doubted.is_empty() { (0..self.lease.units().len()).collect() } else { self.doubted.clone() }
    }

    fn chunk(&self, place: usize) -> Option<&Chunk> {
        if let Work::Chunk(chunk) = &self.lease.units().get(place)?.item { Some(chunk) } else { None }
    }
}

struct Pace {
    budget: Budget,
    freed: Moment,
    settled: u64,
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
    let encoded = unbroken(|| {
        let Some(encoder) = awaited(run) else { return };
        let pace = Pace { budget: Budget::fresh(), freed: Moment::default(), settled: 0 };
        let mut flights = Flights { run, chain, encoder, flight: VecDeque::new(), again: VecDeque::new(), pace };
        while !run.stopped() {
            flights.turn();
            heed_recall(run);
        }
    });
    if let Err(lost) = encoded {
        run.fail(Stopped::Broken(lost.to_string()));
    }
    drain(run, chain);
}

fn awaited(run: &Pass) -> Option<Arc<dyn Encoder>> {
    let mut held = run.loan.held();
    while held.is_none() && !run.stopped() {
        held = run.loan.napped();
    }
    held
}

fn drain(run: &Pass, chain: &Arc<Chain<Work>>) {
    while !finished(run) {
        let Some(lease) = chain.lease(ENCODE, LEASE_PATIENCE, &|_, _| true) else {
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

    fn restless(&self) -> Option<Stopped> {
        let (ends, batches) = (restarts(self.run).saturating_add(1), self.pace.settled);
        let fault = self.encoder.broken().filter(|_| ends > borne_ends(batches))?;
        Some(Stopped::Restless { fault, ends, batches })
    }

    fn renewed(&mut self) -> bool {
        if let Some(restless) = self.restless() {
            self.run.fail(restless);
            return false;
        }
        let ended = || {
            heed_recall(self.run);
            self.run.stopped()
        };
        match self.run.loan.renewed(self.encoder.as_ref(), &ended) {
            Ok(Some(fresh)) => {
                count_restart(self.run);
                self.encoder = fresh;
                true
            }
            Ok(None) => false,
            Err(why) => {
                self.run.fail(Stopped::Unready(why.to_string()));
                false
            }
        }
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
        let lease = self.chain.lease(ENCODE, LEASE_PATIENCE, &fits)?;
        Some(Batch { lease, tries: 0, doubted: Vec::new() })
    }

    fn begun(&self, batch: Batch) -> Result<InFlight, Unsent> {
        let started = self.run.collection.clock().now();
        let encoder = self.encoder.as_ref();
        let rows: Vec<Vec<u32>> =
            batch.places().into_iter().filter_map(|place| Some(batch.chunk(place)?.ids.clone())).collect();
        let area = wide(rows.len()).saturating_mul(rows.iter().map(|ids| wide(ids.len())).max().unwrap_or(1));
        let rows = if batch.accompanied() { accompanied(encoder, &rows) } else { Ok(rows) };
        match rows.and_then(|rows| encoding(encoder, rows, Urgency::Bulk)) {
            Ok(pending) => Ok(InFlight { batch, sent_to: Arc::clone(&self.encoder), pending, area, started }),
            Err(fault) => Err(Unsent { batch, fault, gone: self.encoder.broken().is_some() }),
        }
    }

    fn settle(&mut self, one: InFlight) {
        let InFlight { batch, sent_to, pending, area, started } = one;
        let judged = match pending.judged() {
            Ok(judged) => judged,
            Err(fault) => return self.retry(Unsent { batch, fault, gone: sent_to.broken().is_some() }),
        };
        let judged = if batch.accompanied() {
            vouched(sent_to.as_ref(), &judged, at(self.run.width(sent_to.as_ref())))
        } else {
            Some(judged)
        };
        let Some(judged) = judged else {
            let fault = unwhole();
            sent_to.retire(&fault.to_string());
            return self.run.fail(Stopped::Model(fault));
        };
        let places = batch.places();
        let without =
            deposit(self.run, sent_to.as_ref(), JudgedRows { units: batch.lease.units(), places: &places, judged });
        let now = self.run.collection.clock().now();
        let budget = Budget::tuned(area, now.since(started.max(self.pace.freed)));
        self.pace = Pace { budget, freed: now, settled: self.pace.settled.saturating_add(1) };
        if batch.doubted.is_empty() && !without.is_empty() {
            return self.again.push_back(Batch { doubted: without, ..batch });
        }
        let mended = batch.doubted.len().saturating_sub(without.len());
        self.run.retaken.fetch_add(wide(mended), Ordering::SeqCst);
        let mut left_out = without.iter().filter_map(|place| batch.chunk(*place));
        match left_out.try_for_each(|chunk| leave_out(self.run, sent_to.as_ref(), chunk)) {
            Ok(()) => batch.lease.finish(Vec::new()),
            Err(why) => self.run.fail(why),
        }
    }

    fn retry(&mut self, unsent: Unsent) {
        let Unsent { batch, fault, gone } = unsent;
        if fault == WorkerFault::Crowded {
            if self.flight.is_empty() {
                nap(FLIGHT_LOOK);
            }
            return self.again.push_front(batch);
        }
        let tries = batch.tries.saturating_add(1);
        if !gone {
            self.run.fail(Stopped::Model(fault));
        } else if tries >= BATCH_TRIES {
            self.run.fail(Stopped::Tried { fault, tries });
        } else {
            self.again.push_back(Batch { tries, ..batch });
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
