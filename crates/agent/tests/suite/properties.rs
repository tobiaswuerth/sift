use std::collections::BTreeSet;
use std::ops::Range;
use std::time::Duration;

use sift_agent::known::{DeviceRead, WorkerKey, takes_turns};
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_proto::asks::EngineAsk;
use sift_proto::calls::{CallWork, ModelAnswer};
use sift_proto::worker::WorkerNews;
use sift_testkit::seeded::Seeded;

use crate::bench::{
    Bench, Card, Move, TIGHT_BUDGET, TIGHT_TOTAL, Tally, bytes_held, come_back, engine_of, oldest, packaged, release,
    stand_aside,
};
use crate::rig::{
    CARD, LOAD, Lane, Rig, Tariff, call, card_and_processor, crops, device, loaded, quoted, rows, vectors, waits,
};

const STEPS: u32 = 400;
const SCRIPTS: u64 = 8;

struct Play {
    rig: Rig,
    seeded: Seeded,
    joined: BTreeSet<u32>,
    engines: u32,
    bench: Bench,
    tally: Tally,
}

impl Play {
    fn new(seed: u64, card: Card) -> Self {
        let tariff =
            Tariff(Box::new(move |package, device| Ok(quoted(package, device, bytes_held(card, package.kind), LOAD))));
        let mut play = Self {
            rig: Rig::new(tariff),
            seeded: Seeded::new(seed),
            joined: BTreeSet::new(),
            engines: 0,
            bench: Bench::new(card),
            tally: Tally::default(),
        };
        read(&mut play);
        play.join();
        play.join();
        play
    }

    fn feed(&mut self, event: AgentEvent) {
        let effects = self.rig.feed(event);
        self.apply(effects);
        if self.bench.card == Card::Tight {
            read(self);
        }
    }

    fn ask(&mut self, engine: u32, ask: EngineAsk) {
        self.feed(AgentEvent::Asked { engine, ask });
    }

    fn news(&mut self, worker: WorkerKey, news: WorkerNews) {
        self.feed(AgentEvent::News { worker, news });
    }

    fn join(&mut self) {
        self.engines = self.engines.saturating_add(1);
        let engine = self.engines;
        self.joined.insert(engine);
        self.feed(AgentEvent::Joined { engine });
        for number in 1..=3 {
            self.ask(engine, EngineAsk::Uses { model: number, package: packaged(number), beside: None });
        }
    }

    fn apply(&mut self, effects: Vec<AgentEffect>) {
        for effect in effects {
            match effect {
                AgentEffect::Order { worker, order } => self.bench.ordered(worker, order),
                AgentEffect::Tell { told, .. } => self.tally.heard(&told),
                AgentEffect::End { worker } => self.bench.purge(worker),
                AgentEffect::Open { .. }
                | AgentEffect::Start { .. }
                | AgentEffect::Part { .. }
                | AgentEffect::Close => {}
            }
        }
    }

    fn picked<Held: Copy>(&mut self, list: &[Held]) -> Option<Held> {
        let count = u64::try_from(list.len()).unwrap_or(0);
        let at = (count > 0).then(|| usize::try_from(self.seeded.below(count)).unwrap_or(0));
        at.and_then(|at| list.get(at).copied())
    }

    fn picked_place(&mut self, count: usize) -> Option<usize> {
        let places: Vec<usize> = (0..count).collect();
        self.picked(&places)
    }

    fn far_longer(&mut self) -> u64 {
        let times = [1, 100, 10_000, 100_000];
        self.picked(&times).unwrap_or(1)
    }

    fn engine(&mut self) -> Option<u32> {
        let joined: Vec<u32> = self.joined.iter().copied().collect();
        self.picked(&joined)
    }
}

fn read(play: &mut Play) {
    let used: u64 = play.bench.held.values().sum();
    let devices: Vec<DeviceRead> = if play.bench.card == Card::Ample {
        card_and_processor()
    } else {
        vec![device(CARD, TIGHT_TOTAL, TIGHT_TOTAL.saturating_sub(used))]
    };
    let effects = play.rig.read(devices);
    play.apply(effects);
}

fn drain(play: &mut Play) {
    for _ in 0..4_000 {
        if play.bench.pending() == 0 && play.tally.unsettled().is_empty() {
            break;
        }
        land_move(play);
        waits_news(play);
        turn_end(play);
        answer_one(play);
        if play.bench.pending() == 0 {
            play.rig.pass(Duration::from_secs(1));
            play.feed(AgentEvent::Tick);
        }
    }
}

fn land_move(play: &mut Play) {
    let firsts = oldest(&play.bench.moves);
    let Some(at) = play.picked(&firsts) else { return };
    let (worker, ordered) = play.bench.moves.remove(at);
    match ordered {
        Move::Load(load) => {
            let late = play.far_longer();
            play.rig.pass(Duration::from_millis(late));
            play.news(worker, loaded(load.model, &packaged(load.model)));
        }
        Move::Unload(model) => land_unload(play, worker, model),
    }
}

fn land_unload(play: &mut Play, worker: WorkerKey, model: u32) {
    for call in play.bench.put_out(worker, model) {
        play.news(worker, WorkerNews::Refused { call, reason: "the model was put out".to_owned() });
    }
    play.bench.held.remove(&(worker, model));
    play.news(worker, WorkerNews::Unloaded { model });
}

fn answer_one(play: &mut Play) {
    let Some(at) = play.picked_place(play.bench.calls.len()) else { return };
    let (worker, call) = play.bench.calls.remove(at);
    if !matches!(call.work, CallWork::Read { .. }) {
        release(&mut play.bench, worker);
    }
    let micros = play.far_longer().saturating_mul(2);
    let work = vectors();
    play.news(worker, WorkerNews::Answer(ModelAnswer { id: call.head.id, micros, work }));
}

fn turn_end(play: &mut Play) {
    let Some(at) = play.picked_place(play.bench.turns.len()) else { return };
    let (worker, model) = play.bench.turns.remove(at);
    release(&mut play.bench, worker);
    let more = play.bench.calls.iter().any(|(held, call)| *held == worker && call.head.model == model);
    play.news(worker, WorkerNews::Turned { model, micros: 100, waits: more });
}

fn waits_news(play: &mut Play) {
    let pooled = play.bench.pooled();
    let Some((worker, model)) = play.picked(&pooled) else { return };
    play.news(worker, WorkerNews::Waits { model });
}

fn call_one(play: &mut Play) {
    let Some(engine) = play.engine() else { return };
    let model = u32::try_from(play.seeded.below(3)).unwrap_or(0).saturating_add(1);
    let decoder = takes_turns(packaged(model).kind);
    let lane = if !decoder && play.seeded.below(4) == 0 { Lane::Search } else { Lane::Bulk };
    let id = play.tally.asked(engine);
    play.ask(engine, call(id, model, lane, if decoder { crops() } else { rows() }));
}

fn withdraw_one(play: &mut Play) {
    let open = play.tally.unsettled();
    let Some(id) = play.picked(&open) else { return };
    play.tally.drop_call(id);
    play.ask(engine_of(id), EngineAsk::Withdraw { id });
}

fn leave_one(play: &mut Play) {
    let Some(engine) = play.engine() else { return };
    play.joined.remove(&engine);
    for id in play.tally.unsettled().into_iter().filter(|id| engine_of(*id) == engine) {
        play.tally.drop_call(id);
    }
    play.feed(AgentEvent::Left { engine });
    play.join();
}

fn say_one(play: &mut Play) {
    let Some(engine) = play.engine() else { return };
    let model = u32::try_from(play.seeded.below(3)).unwrap_or(0).saturating_add(1);
    match play.seeded.below(3) {
        0 => play.ask(engine, EngineAsk::Sought { models: vec![model] }),
        1 => {
            let units = play.seeded.below(3).saturating_mul(100);
            play.ask(engine, waits(model, units));
        }
        _ => {
            let busy = play.seeded.below(2) == 0;
            play.ask(engine, EngineAsk::Works { busy });
        }
    }
}

fn tick(play: &mut Play) {
    while play.bench.loading().next().is_some() {
        land_move(play);
    }
    play.rig.pass(Duration::from_millis(play.seeded.below(3_000)));
    play.feed(AgentEvent::Tick);
}

fn end_one(play: &mut Play) {
    let standing = play.bench.standing();
    let Some(worker) = play.picked(&standing) else { return };
    play.feed(AgentEvent::Ended { worker, why: "gone".to_owned() });
}

fn stand_aside_one(play: &mut Play) {
    let working: Vec<WorkerKey> = play.bench.hands.values().copied().collect();
    let Some(worker) = play.picked(&working) else { return };
    let Some(model) = stand_aside(&mut play.bench, worker) else { return };
    play.news(worker, WorkerNews::Aside { model });
}

fn come_back_one(play: &mut Play) {
    let aside: Vec<WorkerKey> = play.bench.aside.iter().copied().collect();
    let Some(worker) = play.picked(&aside) else { return };
    come_back(&mut play.bench, worker);
    play.news(worker, WorkerNews::Back);
}

fn step(play: &mut Play) {
    match play.seeded.below(16) {
        0..=2 => call_one(play),
        4 | 5 => land_move(play),
        6 => turn_end(play),
        7 => waits_news(play),
        8 => tick(play),
        9 => withdraw_one(play),
        10 => say_one(play),
        11 if play.seeded.below(5) == 0 => leave_one(play),
        12 if play.seeded.below(3) == 0 => end_one(play),
        13 => stand_aside_one(play),
        14 => come_back_one(play),
        _ => answer_one(play),
    }
}

#[test]
fn every_call_of_a_random_script_is_settled_exactly_once_and_no_device_has_two_in_hand() {
    assert_settled_once(0..SCRIPTS);
}

pub(crate) fn assert_settled_once(seeds: Range<u64>) {
    for seed in seeds {
        let mut play = Play::new(seed, Card::Ample);
        for _ in 0..STEPS {
            step(&mut play);
        }
        drain(&mut play);
        assert_eq!(play.tally.unsettled(), Vec::<u64>::new(), "calls never answered, failed or refused");
    }
}

#[test]
fn a_random_script_on_a_full_card_never_holds_more_than_the_free_memory_less_a_tenth() {
    assert_tenth_kept_free(0..SCRIPTS);
}

pub(crate) fn assert_tenth_kept_free(seeds: Range<u64>) {
    for seed in seeds {
        let mut play = Play::new(seed, Card::Tight);
        for _ in 0..STEPS {
            step(&mut play);
        }
        assert!(play.bench.held.values().sum::<u64>() <= TIGHT_BUDGET);
    }
}
