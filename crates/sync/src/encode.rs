use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sift_core::held::nap;
use sift_core::num::{at, far, wide};
use sift_encode::{Encoder, Encoding, LinkLost, Urgency, WorkerFault, undivided, unwhole};
use sift_sched::assorted::AlikeRuns;
use sift_sched::chain::{By, Chain, Lease, Leasing, Spec, Unit, leased};
use sift_sched::pool::unbroken;

use crate::asked_again::Asks;
use crate::control::{CallCut, Judged, Unasked, control, vouched};
use crate::deposit::{JudgedRows, deposit, leave_out};
use crate::losses::{LossesTold, MOST_RUNS, WorkRuns, several};
use crate::naming::LeftOutFor;
use crate::pass::{Pass, Stopped, count_restart, finished, heed_recall, kept_width};
use crate::plan::WORD_COUNT;
use crate::report::Heard;
use crate::unencoded::{cut, read};
use crate::work::{Chunk, Work};

pub const MEANING_STAGES: [&str; 3] = ["passages", "tokenize", "encode"];
const ENCODE_ROOMS: [u64; 3] = [1 << 20, 64 << 20, 1 << 22];
const ENCODE: usize = WORD_COUNT.saturating_add(MEANING_STAGES.len()).saturating_sub(1);
const LEASE_PATIENCE: Duration = Duration::from_millis(20);
const FLIGHT_LOOK: Duration = Duration::from_millis(20);
pub const RUN_OF_ONE_LENGTH: Duration = Duration::from_millis(250);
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
    runs: WorkRuns,
    doubted: Vec<usize>,
    narrowed: Vec<Vec<usize>>,
    alone: bool,
}

impl Batch {
    const fn suspected(&self) -> bool {
        self.runs.ended() > 0 || self.alone
    }

    fn part(self, places: Vec<usize>, narrowed: Vec<Vec<usize>>) -> Self {
        Self { runs: self.runs.with_one_left(), doubted: places, narrowed, alone: true, ..self }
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
    losses: LossesTold,
    hear: &'a (dyn Fn(Heard) + Sync),
}

pub(crate) fn encode(run: &Pass, chain: &Arc<Chain<Work>>, hear: &(dyn Fn(Heard) + Sync)) {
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
            losses: LossesTold::default(),
            hear,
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
            None if self.flight.is_empty() && !self.encoder.standing().roomy => nap(FLIGHT_LOOK),
            None => {}
        }
    }

    fn stock(&mut self) {
        while self.flight.len() < MOST_FLIGHTS && self.encoder.standing().roomy && !self.run.stopped() {
            let Some(partway) = self.halted.pop_front().or_else(|| self.begun()) else { return };
            heed_recall(self.run);
            if self.run.stopped() || !self.launch(partway) {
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
            let batch = self.again.pop_front().or_else(|| self.leased())?;
            if !batch.suspected() {
                return Some(batch);
            }
            self.suspects.push_back(batch);
        }
        self.suspects.pop_front_if(|_| self.flight.is_empty())
    }

    fn leased(&self) -> Option<Batch> {
        let shape = self.encoder.standing().shape;
        let fits = |taken: &[Unit<Work>], next: &Unit<Work>| {
            let longest = taken.iter().map(|unit| unit.weight).max().unwrap_or(0).max(next.weight);
            let alone = asks_again(next) || taken.first().is_some_and(asks_again);
            !alone && shape.admits(taken.len().saturating_add(1), far(longest))
        };
        let alike = |tokens: u64| wide(shape.lengths.rung(far(tokens)));
        let runs = shape.lengths.stepped().then_some(AlikeRuns { alike: &alike, span: RUN_OF_ONE_LENGTH });
        let lease = leased(self.chain, ENCODE, LEASE_PATIENCE, &Leasing { fits: &fits, runs })?;
        let tokens = lease.units().iter().map(|unit| unit.weight).fold(0, u64::saturating_add);
        self.run.tally.lease(wide(lease.units().len()), tokens);
        if lease.units().first().is_some_and(asks_again) {
            return Some(Batch {
                lease,
                runs: WorkRuns::last_run(),
                doubted: vec![0],
                narrowed: Vec::new(),
                alone: true,
            });
        }
        Some(Batch { lease, runs: WorkRuns::default(), doubted: Vec::new(), narrowed: Vec::new(), alone: false })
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
        if batch.runs.lost() > 0 {
            batch.runs = batch.runs.found_again();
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
        match left_out.try_for_each(|chunk| leave_out(self.run, encoder.as_ref(), chunk, LeftOutFor::NoVector)) {
            Ok(()) => go_on(self, batch),
            Err(why) => self.run.fail(why),
        }
    }

    fn retry(&mut self, unsent: Unsent) {
        let Unsent { batch, fault } = unsent;
        let runs = batch.runs.after(&fault);
        match fault {
            WorkerFault::Crowded | WorkerFault::NotNow(_) => self.put_back(batch),
            WorkerFault::Lost(link) => lose(self, Batch { runs, ..batch }, link),
            WorkerFault::Refused(_) => self.run.fail(Stopped::Model(fault)),
            WorkerFault::Unreachable(reason) | WorkerFault::Unserved(reason) => self.run.fail(Stopped::Unready(reason)),
            WorkerFault::Ended(_) if runs.left() == 0 => {
                count_restart(self.run);
                give_up(self, Batch { runs, ..batch });
            }
            WorkerFault::Ended(_) => {
                if batch.suspected() || self.suspects.is_empty() {
                    count_restart(self.run);
                }
                self.suspects.push_back(Batch { runs, ..batch });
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

fn asks_again(unit: &Unit<Work>) -> bool {
    matches!(&unit.item, Work::Chunk(chunk) if chunk.asks == Asks::Again)
}

fn lose(flights: &mut Flights<'_>, batch: Batch, link: LinkLost) {
    if flights.lost_with.as_ref() != Some(&link) {
        count_restart(flights.run);
    }
    flights.lost_with = Some(link);
    if batch.runs.left() == 0 {
        return give_up(flights, batch);
    }
    flights.put_back(batch);
    tell_losses(flights);
}

fn give_up(flights: &mut Flights<'_>, mut batch: Batch) {
    let mut places = batch.places();
    let flew_alone = batch.alone || batch.runs.ended() >= MOST_RUNS;
    if places.len() > 1 || !flew_alone {
        let later = places.split_off(places.len().div_ceil(2));
        let mut narrowed = std::mem::take(&mut batch.narrowed);
        narrowed.extend(Some(later).filter(|later| !later.is_empty()));
        return flights.suspects.push_back(batch.part(places, narrowed));
    }
    let cause = if batch.runs.lost() > batch.runs.ended() { LeftOutFor::AgentLost } else { LeftOutFor::WorkerEnded };
    let left = places.first().and_then(|place| batch.chunk(*place));
    match left.map_or(Ok(()), |chunk| leave_out(flights.run, flights.encoder.as_ref(), chunk, cause)) {
        Ok(()) => go_on(flights, batch),
        Err(why) => flights.run.fail(why),
    }
}

fn go_on(flights: &mut Flights<'_>, mut batch: Batch) {
    let mut narrowed = std::mem::take(&mut batch.narrowed);
    match narrowed.pop() {
        Some(next) => flights.suspects.push_back(batch.part(next, narrowed)),
        None => batch.lease.finish(Vec::new()),
    }
}

fn tell_losses(flights: &mut Flights<'_>) {
    let partway = flights.flight.iter().map(|one| &one.partway).chain(&flights.halted).map(|one| &one.batch);
    let held = partway.chain(&flights.again).chain(&flights.suspects).map(|batch| batch.runs.lost()).max();
    let losses = flights.lost_with.as_ref().and_then(|lost| several(&lost.agent, held?));
    flights.losses.note(losses);
    flights.losses.fresh(Heard::Losses).into_iter().for_each(flights.hear);
}

struct Unsent {
    batch: Batch,
    fault: WorkerFault,
}
