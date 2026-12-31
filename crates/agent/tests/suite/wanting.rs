use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::time::Duration;

use sift_agent::known::{CardsRead, DeviceRead, WorkerKey};
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_model::priced::{FormPriced, ModelPriced};
use sift_model::unfit::Unfit;
use sift_plan::hosting::DevicePlace;
use sift_proto::agent::{AgentTold, HostingStands, HostingTold};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::calls::ModelAnswer;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};
use sift_testkit::seeded::Seeded;

use crate::rig::{
    CARD, CPU, LOAD, Lane, Rig, Tariff, call, device, joined_with, loaded, package, quoted, rows, sampled, vectors,
    waits,
};

const SCRIPTS_TOLD: u64 = 4;
const SCRIPTS_ENDED: u64 = 4;
const STEPS: u32 = 250;
const ROUNDS: u32 = 60;
const MODELS: u64 = 4;
const PLACES: [DevicePlace; 3] = [CARD, DevicePlace::Card(1), CPU];
const FOLDERS: [&str; 5] = ["light", "heavy", "ladder", "formless", "gone"];
const AMPLE: u64 = 1 << 40;

fn priced(package: &PackageAt, device: &DeviceRead) -> Result<ModelPriced, Unfit> {
    let whole = quoted(package, device, 300, LOAD);
    let sized = |size: u32, bytes: u64| {
        whole.forms.iter().map(move |form| FormPriced { size, bytes, ..form.clone() }).collect::<Vec<_>>()
    };
    let forms = match package.folder.as_str() {
        "heavy" => sized(32, 800),
        "ladder" => [sized(16, 200), sized(32, 500)].concat(),
        "formless" if device.place != CPU => Vec::new(),
        "gone" if device.place == CPU => return Err(Unfit::Config("no graph".to_owned())),
        _ => sized(32, 300),
    };
    Ok(ModelPriced { forms, load: LOAD })
}

fn named(number: u32) -> PackageAt {
    let kind = match number {
        1 => ModelKind::Embedding,
        2 => ModelKind::Ranking,
        _ => ModelKind::Layout,
    };
    package(u8::try_from(number).unwrap_or(0), kind)
}

enum Ordered {
    Load(u32),
    Unload(u32),
}

struct Move {
    worker: WorkerKey,
    ordered: Ordered,
}

struct Handed {
    worker: WorkerKey,
    model: u32,
    id: u64,
}

struct Lying {
    worker: WorkerKey,
    model: u32,
    bytes: u64,
}

struct Script {
    rig: Rig,
    seeded: Seeded,
    moves: Vec<Move>,
    handed: Vec<Handed>,
    open: BTreeMap<u64, u32>,
    owed: BTreeSet<u32>,
    asked: u64,
    hostings: Vec<HostingTold>,
    devices: Vec<DeviceRead>,
    lying: Vec<Lying>,
}

fn emptied() -> Vec<DeviceRead> {
    PLACES.map(|place| device(place, 1_000, 1_000)).to_vec()
}

impl Script {
    fn new(seed: u64) -> Self {
        let rig = joined_with(emptied(), Tariff(Box::new(priced)));
        let mut script = Self {
            rig,
            seeded: Seeded::new(seed),
            moves: Vec::new(),
            handed: Vec::new(),
            open: BTreeMap::new(),
            owed: BTreeSet::new(),
            asked: 0,
            hostings: Vec::new(),
            devices: emptied(),
            lying: Vec::new(),
        };
        for number in 1..=4 {
            name(&mut script, number, "light", "light");
        }
        script
    }

    fn feed(&mut self, event: AgentEvent) {
        for effect in self.rig.feed(event) {
            match effect {
                AgentEffect::Order { worker, order } => self.order(worker, order),
                AgentEffect::End { worker } => {
                    self.moves.retain(|held| held.worker != worker);
                    self.handed.retain(|held| held.worker != worker);
                    self.lying.retain(|held| held.worker != worker);
                }
                AgentEffect::Tell { told, .. } => self.hear(told),
                AgentEffect::Open { .. }
                | AgentEffect::Start { .. }
                | AgentEffect::Part { .. }
                | AgentEffect::Close => {}
            }
        }
    }

    fn order(&mut self, worker: WorkerKey, order: WorkerOrder) {
        match order {
            WorkerOrder::Load(load) => self.moves.push(Move { worker, ordered: Ordered::Load(load.model) }),
            WorkerOrder::Unload { model } => self.moves.push(Move { worker, ordered: Ordered::Unload(model) }),
            WorkerOrder::Call(call) => self.handed.push(Handed { worker, model: call.head.model, id: call.head.id }),
            WorkerOrder::Hello { .. } | WorkerOrder::Grant { .. } | WorkerOrder::Turn { .. } | WorkerOrder::Bye => {}
        }
    }

    fn hear(&mut self, told: AgentTold) {
        match told {
            AgentTold::Answer(answer) => {
                self.open.remove(&answer.id);
            }
            AgentTold::Unable { call, .. }
            | AgentTold::Failed { call, .. }
            | AgentTold::Refused { call, .. }
            | AgentTold::NotNow { call, .. }
            | AgentTold::Crowded { call } => {
                self.open.remove(&call);
            }
            AgentTold::State(state) => self.hostings = state.hostings,
            AgentTold::Joined { .. } | AgentTold::Facts { .. } | AgentTold::Sign(_) => {}
        }
    }

    fn ask(&mut self, ask: EngineAsk) {
        self.feed(AgentEvent::Asked { engine: 1, ask });
    }

    fn news(&mut self, worker: WorkerKey, news: WorkerNews) {
        self.feed(AgentEvent::News { worker, news });
    }

    fn number(&mut self) -> u32 {
        u32::try_from(self.seeded.below(MODELS)).unwrap_or(0).saturating_add(1)
    }

    fn folder(&mut self) -> &'static str {
        let at = usize::try_from(self.seeded.below(5)).unwrap_or(0);
        FOLDERS.get(at).copied().unwrap_or("light")
    }
}

fn name(script: &mut Script, number: u32, folder: &str, lines: &str) {
    let of = |package: PackageAt, at: &str| PackageAt { folder: at.to_owned(), ..package };
    let beside = (number > 2).then(|| of(package(9, ModelKind::Lines), lines));
    script.ask(EngineAsk::Uses { model: number, package: of(named(number), folder), beside });
}

fn call_one(script: &mut Script) {
    let number = script.number();
    script.asked = script.asked.saturating_add(1);
    let id = script.asked;
    script.open.insert(id, number);
    script.ask(call(id, number, Lane::Bulk, rows()));
}

fn owe_one(script: &mut Script) {
    let number = script.number();
    let units = script.seeded.below(2).saturating_mul(100);
    if units > 0 {
        script.owed.insert(number);
    } else {
        script.owed.remove(&number);
    }
    script.ask(waits(number, units));
}

fn land(script: &mut Script) {
    if script.moves.is_empty() {
        return;
    }
    let Move { worker, ordered } = script.moves.remove(0);
    match ordered {
        Ordered::Load(model) => {
            let bytes = script.seeded.below(5).saturating_mul(240);
            script.lying.push(Lying { worker, model, bytes });
            script.news(worker, loaded(model, &named(1)));
        }
        Ordered::Unload(model) => {
            script.lying.retain(|held| held.worker != worker || held.model != model);
            script.news(worker, WorkerNews::Unloaded { model });
        }
    }
}

fn fail(script: &mut Script) {
    let load = |held: &Move| if let Ordered::Load(model) = held.ordered { Some((held.worker, model)) } else { None };
    let Some((worker, model)) = script.moves.iter().find_map(load) else { return };
    script.moves.retain(|held| held.worker != worker || !matches!(held.ordered, Ordered::Load(_)));
    script.news(worker, WorkerNews::Failed { call: 0, model, reason: "out of memory".to_owned() });
}

fn crash(script: &mut Script) {
    let Some(worker) = script.moves.first().map(|held| held.worker) else { return };
    script.feed(AgentEvent::Ended { worker, why: "it crashed".to_owned() });
}

fn answer(script: &mut Script) {
    if script.handed.is_empty() {
        return;
    }
    let Handed { worker, id, .. } = script.handed.remove(0);
    script.news(worker, WorkerNews::Answer(ModelAnswer { id, micros: 10, work: vectors() }));
}

fn read(script: &mut Script) {
    let mut devices = Vec::new();
    for place in PLACES {
        let total = [300, 600, 1_000].get(usize::try_from(script.seeded.below(3)).unwrap_or(0)).copied().unwrap_or(0);
        let free = script.seeded.below(3).saturating_mul(total / 2);
        if place == CPU || script.seeded.below(3) > 0 {
            devices.push(device(place, total, free));
        }
    }
    script.devices = devices;
    reread(script);
}

fn weigh(script: &mut Script) {
    for _ in 0..=script.seeded.below(2) {
        land(script);
    }
    read_what_lies(script);
}

fn read_what_lies(script: &mut Script) {
    for read in &mut script.devices {
        let there = script.lying.iter().filter(|lying| lying.worker.device == read.id());
        read.free = read.total.saturating_sub(there.map(|lying| lying.bytes).sum());
    }
    reread(script);
}

fn reread(script: &mut Script) {
    read_as(script, CardsRead::Done);
}

fn read_as(script: &mut Script, cards: CardsRead) {
    script.rig.pass(Duration::from_secs(1));
    let (devices, at) = (script.devices.clone(), script.rig.now);
    script.feed(sampled(devices, cards, at));
}

fn grow(script: &mut Script) {
    let bytes = script.seeded.below(5).saturating_mul(240);
    if let Some(lying) = script.lying.first_mut() {
        lying.bytes = lying.bytes.max(bytes);
    }
    read_what_lies(script);
}

fn read_early(script: &mut Script) {
    let lying = script.lying.first().map_or(0, |lying| lying.bytes / 2);
    for read in &mut script.devices {
        read.free = read.free.saturating_sub(lying);
    }
    reread(script);
}

fn fail_a_call(script: &mut Script) {
    let Some(Handed { worker, model, .. }) = script.handed.pop() else { return };
    script.handed.retain(|held| held.worker != worker || held.model != model);
    script.lying.retain(|held| held.worker != worker || held.model != model);
    script.news(worker, WorkerNews::Failed { call: 0, model, reason: "out of memory".to_owned() });
}

fn rename(script: &mut Script) {
    let (number, folder, lines) = (script.number(), script.folder(), script.folder());
    name(script, number, folder, lines);
}

fn tick(script: &mut Script) {
    script.rig.pass(LOAD);
    script.feed(AgentEvent::Tick);
}

fn step(script: &mut Script) {
    match script.seeded.below(19) {
        0 | 1 => call_one(script),
        2 => owe_one(script),
        3 | 4 => land(script),
        5 => fail(script),
        6 => crash(script),
        7 => answer(script),
        8 | 9 => read(script),
        10 => rename(script),
        11 | 12 => weigh(script),
        13 => grow(script),
        14 => read_early(script),
        15 => read_as(script, CardsRead::Missed),
        16 => fail_a_call(script),
        17 => read_as(script, CardsRead::Unanswered { why: "the driver is gone".to_owned() }),
        _ => tick(script),
    }
}

fn assert_told(script: &mut Script) {
    script.ask(EngineAsk::Status);
    let wanted: BTreeSet<u32> = script.open.values().chain(&script.owed).copied().collect();
    for number in wanted {
        let own = script.hostings.iter().filter(|told| told.package == named(number).hash);
        let stands: Vec<HostingStands> = own.map(|told| told.stands).collect();
        assert_ne!(stands, [], "model {number} is wanted and told nowhere");
        let waits = script.open.values().any(|open| *open == number);
        assert!(!waits || stands != [HostingStands::Out], "a call waits for model {number}, which is told as unable");
    }
}

#[test]
fn a_model_that_something_wants_is_always_told_as_loaded_loading_awaited_or_unable() {
    assert_always_told(0..SCRIPTS_TOLD);
}

pub(crate) fn assert_always_told(seeds: Range<u64>) {
    for seed in seeds {
        let mut script = Script::new(seed);
        for _ in 0..STEPS {
            step(&mut script);
            assert_told(&mut script);
        }
    }
}

fn assert_no_call_waits_at_the_end(ending: u64, devices: &[DeviceRead]) {
    let first = ending.saturating_mul(SCRIPTS_ENDED);
    for seed in first..first.saturating_add(SCRIPTS_ENDED) {
        let mut script = Script::new(seed);
        for _ in 0..STEPS {
            step(&mut script);
        }
        for number in 1..=4 {
            script.ask(waits(number, 0));
        }
        script.devices = devices.to_vec();
        for _ in 0..ROUNDS {
            read_what_lies(&mut script);
            while !script.moves.is_empty() || !script.handed.is_empty() {
                land(&mut script);
                answer(&mut script);
            }
            tick(&mut script);
        }
        assert_eq!(script.open, BTreeMap::new(), "seed {seed}");
    }
}

#[test]
fn no_call_is_left_waiting_once_a_card_is_empty_again_whatever_was_measured_there() {
    assert_no_call_waits_at_the_end(0, &[device(CARD, 1_000, 1_000)]);
}

#[test]
fn no_call_is_left_waiting_once_memory_is_free_and_every_load_lands() {
    assert_no_call_waits_at_the_end(1, &[device(CPU, AMPLE, AMPLE)]);
}

#[test]
fn no_call_is_left_waiting_once_two_cards_are_empty_again_and_the_processor_is_gone() {
    assert_no_call_waits_at_the_end(2, &[device(CARD, 1_000, 1_000), device(DevicePlace::Card(1), 1_000, 1_000)]);
}

#[test]
fn no_call_is_left_waiting_once_every_device_is_empty_again() {
    assert_no_call_waits_at_the_end(3, &emptied());
}
