use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sift_core::held::{locked, nap};
use sift_core::num::{at, far, wide};
use sift_encode::{Encoder, Encoding, LinkLost, TextRole, Urgency, WorkerFault, undivided, unwhole};
use sift_index::blanks::blank;
use sift_index::snapshot::Snapshot;
use sift_index::vectors::Vectors;
use sift_plan::hung::{Retrial, judged};
use sift_sched::chain::{By, Chain, Emit, Lease, Spec, Unit};
use sift_sched::pool::unbroken;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::control::{CallCut, Judged, Unasked, control, vouched};
use crate::deposit::{JudgedRows, deposit, leave_out, take_over};
use crate::losses::several;
use crate::pass::{Pass, Stopped, count_restart, donors, finished, heed_recall, kept_width};
use crate::plan::WORD_COUNT;
use crate::report::AgentLosses;
use crate::work::{Chunk, Work};

pub const MEANING_STAGES: [&str; 3] = ["passages", "tokenize", "encode"];
const ENCODE_ROOMS: [u64; 3] = [1 << 20, 64 << 20, 1 << 22];
const ENCODE: usize = WORD_COUNT.saturating_add(MEANING_STAGES.len()).saturating_sub(1);
const LEASE_PATIENCE: Duration = Duration::from_millis(20);
const FLIGHT_LOOK: Duration = Duration::from_millis(20);
pub const MOST_FLIGHTS: usize = 64;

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
    let (io, donors) = (run.collection.bulk(), donors(run));
    let (mut rows, mut places) = (Vec::new(), Vec::new());
    let end = work.first.saturating_add(work.count);
    for (row, keyed) in (work.first..).zip(work.segment.rows.keyed(io, work.first..end)?) {
        if let Some(codes) = kept(&Donated { donors: &donors, io }, &keyed.key)? {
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
        match work.encoder.tokens(text, TextRole::Passage) {
            Ok(ids) => cut.push((*row, ids)),
            Err(fault) => return run.fail(Stopped::Model(fault)),
        }
    }
    cut.sort_by_key(|(_, ids)| ids.len());
    for (first, ids) in cut {
        let weight = wide(ids.len());
        run.tally.queue(weight, run.collection.clock().now());
        let (segment, encoder) = (Arc::clone(&work.segment), Arc::clone(&work.encoder));
        let chunk = Chunk { segment, first, count: 1, rows: Vec::new(), texts: Vec::new(), ids, encoder };
        emit.on(Work::Chunk(chunk), weight);
    }
}

struct Partway {
    batch: Batch,
    unasked: Unasked,
    judged: Vec<Judged>,
}

struct InFlight {
    partway: Partway,
    out: Encoding,
    cut: CallCut,
}

struct Batch {
    lease: Lease<Work>,
    tries: u32,
    lost: u32,
    doubted: Vec<usize>,
}

impl Batch {
    const fn suspected(&self) -> bool {
        self.tries > 0
    }

    const fn accompanied(&self) -> bool {
        self.suspected() || !self.doubted.is_empty()
    }

    fn places(&self) -> Vec<usize> {
        if self.doubted.is_empty() { (0..self.lease.units().len()).collect() } else { self.doubted.clone() }
    }

    fn chunk(&self, place: usize) -> Option<&Chunk> {
        if let Work::Chunk(chunk) = &self.lease.units().get(place)?.item { Some(chunk) } else { None }
    }
}

struct Flights<'a> {
    run: &'a Pass,
    chain: &'a Arc<Chain<Work>>,
    encoder: Arc<dyn Encoder>,
    flight: VecDeque<InFlight>,
    halted: VecDeque<Partway>,
    again: VecDeque<Batch>,
    suspects: VecDeque<Batch>,
    lost_with: Option<LinkLost>,
}

pub(crate) fn encode(run: &Pass, chain: &Arc<Chain<Work>>) {
    let mut lent = None;
    let encoded = unbroken(|| {
        let encoder = lent.insert(run.encoder()?);
        let mut flights = Flights {
            run,
            chain,
            encoder: Arc::clone(encoder),
            flight: VecDeque::new(),
            halted: VecDeque::new(),
            again: VecDeque::new(),
            suspects: VecDeque::new(),
            lost_with: None,
        };
        while !run.stopped() {
            flights.turn();
            heed_recall(run);
        }
        Some(())
    });
    if let Some(encoder) = lent {
        encoder.owe(run.tally.settled());
    }
    if let Err(lost) = encoded {
        run.fail(Stopped::Broken(lost.to_string()));
    }
    drain(run, chain);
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
        self.encoder.owe(self.run.tally.owed(self.run.collection.clock().now()));
        self.stock();
        let answered = self.flight.iter().position(|one| one.out.arrived(Duration::ZERO));
        let first = || self.flight.front().is_some_and(|one| one.out.arrived(FLIGHT_LOOK)).then_some(0);
        match answered.or_else(first).and_then(|at| self.flight.remove(at)) {
            Some(one) => self.settle(one),
            None if self.flight.is_empty() => nap(FLIGHT_LOOK),
            None => {}
        }
    }

    fn stock(&mut self) {
        while self.flight.len() < MOST_FLIGHTS && self.encoder.standing().roomy && !self.run.stopped() {
            let Some(partway) = self.halted.pop_front().or_else(|| self.begun()) else { return };
            if !self.launch(partway) {
                return;
            }
        }
    }

    fn begun(&mut self) -> Option<Partway> {
        let batch = self.next()?;
        let rows: Vec<Vec<u32>> =
            batch.places().into_iter().filter_map(|place| Some(batch.chunk(place)?.ids.clone())).collect();
        let beside = if batch.accompanied() { control(self.encoder.as_ref()).map(Some) } else { Ok(None) };
        match beside {
            Ok(beside) => Some(Partway { batch, unasked: Unasked::new(rows, beside), judged: Vec::new() }),
            Err(fault) => {
                self.retry(Unsent { batch, fault });
                None
            }
        }
    }

    fn launch(&mut self, mut partway: Partway) -> bool {
        if partway.unasked.is_empty() {
            self.finish(partway);
            return true;
        }
        let call = partway.unasked.call(self.encoder.standing().shape);
        match undivided(self.encoder.as_ref(), call.rows, Urgency::Bulk) {
            Ok(out) => {
                partway.unasked.pass(call.cut);
                self.flight.push_back(InFlight { partway, out, cut: call.cut });
                true
            }
            Err(fault) if fault.is_put_off() => {
                if self.flight.is_empty() {
                    nap(FLIGHT_LOOK);
                }
                self.halted.push_front(partway);
                false
            }
            Err(fault) => {
                self.retry(Unsent { batch: partway.batch, fault });
                false
            }
        }
    }

    fn next(&mut self) -> Option<Batch> {
        if self.flight.iter().any(|one| one.partway.batch.suspected()) {
            return None;
        }
        if self.suspects.is_empty() {
            return self.again.pop_front().or_else(|| self.leased());
        }
        self.suspects.pop_front_if(|_| self.flight.is_empty())
    }

    fn leased(&self) -> Option<Batch> {
        let shape = self.encoder.standing().shape;
        let fits = |taken: &[Unit<Work>], next: &Unit<Work>| {
            let longest = taken.iter().map(|unit| unit.weight).max().unwrap_or(0).max(next.weight);
            shape.admits(taken.len().saturating_add(1), far(longest))
        };
        let lease = self.chain.lease(ENCODE, LEASE_PATIENCE, &fits)?;
        let tokens = lease.units().iter().map(|unit| unit.weight).fold(0, u64::saturating_add);
        self.run.tally.lease(wide(lease.units().len()), tokens);
        Some(Batch { lease, tries: 0, lost: 0, doubted: Vec::new() })
    }

    fn settle(&mut self, one: InFlight) {
        let InFlight { mut partway, out, cut } = one;
        let answered = match out.judged() {
            Ok(answered) => answered,
            Err(fault) => return self.retry(Unsent { batch: partway.batch, fault }),
        };
        let width = at(kept_width(self.run.dimensions, self.encoder.as_ref()));
        let Some(own) = vouched(answered, cut.kept, width) else {
            self.encoder.retire();
            return self.run.fail(Stopped::Model(unwhole()));
        };
        partway.judged.extend(own);
        self.launch(partway);
    }

    fn finish(&mut self, partway: Partway) {
        let Partway { mut batch, judged, .. } = partway;
        if std::mem::take(&mut batch.lost) > 0 {
            tell_losses(self);
        }
        let encoder = Arc::clone(&self.encoder);
        let places = batch.places();
        let without =
            deposit(self.run, encoder.as_ref(), JudgedRows { units: batch.lease.units(), places: &places, judged });
        if batch.doubted.is_empty() && !without.is_empty() {
            return self.again.push_back(Batch { doubted: without, ..batch });
        }
        let mended = batch.doubted.len().saturating_sub(without.len());
        self.run.retaken.fetch_add(wide(mended), Ordering::SeqCst);
        let mut left_out = without.iter().filter_map(|place| batch.chunk(*place));
        match left_out.try_for_each(|chunk| leave_out(self.run, encoder.as_ref(), chunk)) {
            Ok(()) => batch.lease.finish(Vec::new()),
            Err(why) => self.run.fail(why),
        }
    }

    fn retry(&mut self, unsent: Unsent) {
        let Unsent { batch, fault } = unsent;
        let tries = batch.tries.saturating_add(1);
        match fault {
            WorkerFault::Crowded | WorkerFault::NotNow(_) => self.put_back(batch),
            WorkerFault::Lost(link) => lose(self, batch, link),
            WorkerFault::Refused(_) => self.run.fail(Stopped::Model(fault)),
            WorkerFault::Unreachable(reason) => self.run.fail(Stopped::Unready(reason)),
            WorkerFault::Ended(_) if judged(tries) == Retrial::Refused => {
                self.run.fail(Stopped::Tried { fault, tries });
            }
            WorkerFault::Ended(_) => {
                if batch.suspected() || self.suspects.is_empty() {
                    count_restart(self.run);
                }
                self.suspects.push_back(Batch { tries, ..batch });
            }
        }
    }

    fn put_back(&mut self, batch: Batch) {
        if self.flight.is_empty() {
            nap(FLIGHT_LOOK);
        }
        let waiting = if batch.suspected() { &mut self.suspects } else { &mut self.again };
        waiting.push_front(batch);
    }
}

fn lose(flights: &mut Flights<'_>, batch: Batch, link: LinkLost) {
    if flights.lost_with.as_ref() != Some(&link) {
        count_restart(flights.run);
    }
    let losses = AgentLosses { agent: link.agent.clone(), times: batch.lost.saturating_add(1) };
    flights.lost_with = Some(link);
    if judged(losses.times) == Retrial::Refused {
        return flights.run.fail(Stopped::Lost(losses));
    }
    flights.put_back(Batch { lost: losses.times, ..batch });
    tell_losses(flights);
}

fn tell_losses(flights: &Flights<'_>) {
    let partway = flights.flight.iter().map(|one| &one.partway).chain(&flights.halted).map(|one| &one.batch);
    let held = partway.chain(&flights.again).chain(&flights.suspects).map(|batch| batch.lost).max();
    let losses = flights.lost_with.as_ref().and_then(|lost| several(&lost.agent, held?));
    locked(&flights.run.losses).note(losses);
}

struct Unsent {
    batch: Batch,
    fault: WorkerFault,
}
