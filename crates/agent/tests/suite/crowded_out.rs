use std::collections::BTreeMap;
use std::time::Duration;

use sift_agent::known::{CardsRead, WorkerKey};
use sift_agent::machine::AgentEffect;
use sift_plan::hosting::DevicePlace;
use sift_proto::agent::AgentTold;
use sift_proto::asks::PackageAt;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};
use sift_testkit::seeded::Seeded;

use crate::nowhere::weighing;
use crate::rig::{CARD, Lane, Rig, answer, call, device, joined_with, loaded, package, sampled, waits};
use crate::tallied::{CallsTally, Stay, StaysTally};

const SCRIPTS: u64 = 60;
const STEPS: u32 = 150;
const ROUNDS: u32 = 40;
const PRICE: u64 = 300;
const TOTAL: u64 = 1_000;
const TENTH: u64 = 100;
const MODELS: [u32; 2] = [1, 2];
const TAKEN: [Taken; 8] = [
    Taken { landed: 50, grown: 50 },
    Taken { landed: 200, grown: 200 },
    Taken { landed: 300, grown: 300 },
    Taken { landed: 300, grown: 500 },
    Taken { landed: 200, grown: 850 },
    Taken { landed: 300, grown: 950 },
    Taken { landed: 850, grown: 850 },
    Taken { landed: 950, grown: 950 },
];
const HELD: [u64; 4] = [0, 0, 300, 680];
const READ_EVERY: Duration = Duration::from_millis(10);
const SHORT_BESIDE_OTHERS: u32 = 2;
const SHORT_ALONE: u32 = 2;
const DRIVER_TURNS: u64 = 10;
const CARDS_SILENT: &str =
    "the cards are not read, and no model is loaded there until the graphics driver answers again: the driver is gone";
const MOST_LOADS: u32 = SHORT_BESIDE_OTHERS + SHORT_ALONE;
const SECOND_CARD: DevicePlace = DevicePlace::Card(1);
const PLACES: [DevicePlace; 2] = [CARD, SECOND_CARD];

#[derive(Clone, Copy, Debug, Default)]
struct Taken {
    landed: u64,
    grown: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owed {
    Load(u32),
    Unload(u32),
    Answer { id: u64, model: u32, asked: u64 },
}

struct Due {
    worker: WorkerKey,
    owed: Owed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DriverState {
    Answers,
    Dead,
}

struct Script {
    rig: Rig,
    seeded: Seeded,
    own: BTreeMap<u32, Taken>,
    others: BTreeMap<DevicePlace, u64>,
    free: BTreeMap<DevicePlace, u64>,
    late: BTreeMap<DevicePlace, u64>,
    lying: BTreeMap<Stay, u64>,
    due: Vec<Due>,
    stays: StaysTally,
    driver: DriverState,
    told: DriverState,
    calls: CallsTally,
    faults: Vec<String>,
}

fn named(number: u32) -> PackageAt {
    let kind = if number == 1 { ModelKind::Embedding } else { ModelKind::Reading };
    package(u8::try_from(number).unwrap_or(0), kind)
}

impl Script {
    fn new(seed: u64) -> Self {
        let rig = joined_with(PLACES.map(|place| device(place, TOTAL, TOTAL)).to_vec(), weighing(PRICE));
        let mut script = Self {
            rig,
            seeded: Seeded::new(seed),
            own: BTreeMap::new(),
            others: BTreeMap::new(),
            free: PLACES.map(|place| (place, TOTAL)).into(),
            late: BTreeMap::new(),
            lying: BTreeMap::new(),
            due: Vec::new(),
            stays: StaysTally::default(),
            driver: DriverState::Answers,
            told: DriverState::Answers,
            calls: CallsTally::default(),
            faults: Vec::new(),
        };
        for number in MODELS {
            let own = script.drawn(&TAKEN);
            script.own.insert(number, own);
            script.rig.uses(1, number, &named(number));
        }
        script
    }

    fn drawn<T: Copy + Default>(&mut self, from: &[T]) -> T {
        let at = self.seeded.below(u64::try_from(from.len()).unwrap_or(1));
        usize::try_from(at).ok().and_then(|at| from.get(at)).copied().unwrap_or_default()
    }

    fn taken(&self, model: u32) -> Taken {
        self.own.get(&model).copied().unwrap_or_default()
    }

    fn hear(&mut self, effects: Vec<AgentEffect>) {
        for effect in effects {
            match effect {
                AgentEffect::Order { worker, order } => self.order(worker, order),
                AgentEffect::End { worker } => {
                    self.lose(|due| due.worker == worker);
                    self.lying
                        .retain(|(place, model), _| *place != worker.device.place || key(*model, *place) != worker);
                }
                AgentEffect::Tell { told, .. } => self.told(told),
                AgentEffect::Open { .. }
                | AgentEffect::Start { .. }
                | AgentEffect::Part { .. }
                | AgentEffect::Close => {}
            }
        }
    }

    fn lose(&mut self, taken: impl Fn(&Due) -> bool) {
        for due in self.due.iter().filter(|due| taken(due)) {
            if let Owed::Answer { asked, .. } = due.owed {
                self.calls.lose(asked);
            }
        }
        self.due.retain(|due| !taken(due));
    }

    fn told(&mut self, told: AgentTold) {
        match told {
            AgentTold::Answer(answer) => {
                self.calls.answer(answer.id);
            }
            AgentTold::Unable { model, call, reason } => {
                self.calls.answer(call);
                let stays = PLACES.map(|place| self.stays.alone((place, model)));
                let silent = self.told == DriverState::Dead;
                if silent != reason.contains(CARDS_SILENT) || !silent && stays.iter().any(|stays| *stays < SHORT_ALONE)
                {
                    self.faults
                        .push(format!("model {model} is told as unable after {stays:?} short stays alone: {reason}"));
                }
            }
            AgentTold::Failed { call, .. } if self.calls.may_fail(call) => {
                self.calls.answer(call);
            }
            AgentTold::Failed { call, reason, .. }
            | AgentTold::Refused { call, reason }
            | AgentTold::NotNow { call, reason } => {
                self.calls.answer(call);
                self.faults.push(format!("call {call} failed: {reason}"));
            }
            AgentTold::Crowded { .. }
            | AgentTold::Joined { .. }
            | AgentTold::Facts { .. }
            | AgentTold::Sign(_)
            | AgentTold::State(_) => {}
        }
    }

    fn order(&mut self, worker: WorkerKey, order: WorkerOrder) {
        let place = worker.device.place;
        let owed = match order {
            WorkerOrder::Load(load) => {
                let loads = self.stays.load((place, load.model));
                if self.told == DriverState::Dead {
                    self.faults.push(format!("model {} is loaded at {place:?}, which is not read", load.model));
                }
                if loads > MOST_LOADS {
                    self.faults.push(format!("model {} is loaded for the {loads}th time at {place:?}", load.model));
                }
                Owed::Load(load.model)
            }
            WorkerOrder::Unload { model } => {
                stay_ends(self, (place, model));
                Owed::Unload(model)
            }
            WorkerOrder::Call(call) => {
                let asked = self.calls.asked_as(&call.work);
                Owed::Answer { id: call.head.id, model: call.head.model, asked }
            }
            WorkerOrder::Turn { model } => {
                let told = self.rig.news(worker, WorkerNews::Turned { model, micros: 1, waits: false });
                return self.hear(told);
            }
            WorkerOrder::Hello { .. } | WorkerOrder::Grant { .. } | WorkerOrder::Bye => return,
        };
        self.due.push(Due { worker, owed });
    }
}

fn key(model: u32, place: DevicePlace) -> WorkerKey {
    crate::rig::worker(named(model).kind, place)
}

fn short(script: &Script, place: DevicePlace) -> bool {
    script.free.get(&place).is_some_and(|free| *free < TENTH)
}

fn alone(script: &Script, stay: Stay) -> bool {
    let beside = |(place, model): Stay| place == stay.0 && model != stay.1;
    let loads =
        |due: &Due| if let Owed::Load(model) = due.owed { beside((due.worker.device.place, model)) } else { false };
    !script.lying.keys().any(|at| beside(*at)) && !script.due.iter().any(loads)
}

fn stay_ends(script: &mut Script, stay: Stay) {
    if script.told == DriverState::Answers && short(script, stay.0) && alone(script, stay) {
        script.stays.end_short_alone(stay);
    }
}

fn land(script: &mut Script) {
    if script.due.is_empty() {
        return;
    }
    let Due { worker, owed } = script.due.remove(0);
    let place = worker.device.place;
    let news = match owed {
        Owed::Load(model) => {
            script.lying.insert((place, model), script.taken(model).landed);
            loaded(model, &named(model))
        }
        Owed::Unload(model) => {
            let left = script.lying.remove(&(place, model)).unwrap_or(0);
            if script.seeded.below(3) == 0 {
                script.late.insert(place, left / 2);
            }
            WorkerNews::Unloaded { model }
        }
        Owed::Answer { id, model, .. } => {
            if script.seeded.below(2) == 0 {
                let grown = script.taken(model).grown;
                script.lying.entry((place, model)).and_modify(|held| *held = grown);
            }
            answer(id)
        }
    };
    let told = script.rig.news(worker, news);
    script.hear(told);
}

fn fail_a_call(script: &mut Script) {
    let mut calls = script
        .due
        .iter()
        .filter_map(|due| if let Owed::Answer { model, .. } = due.owed { Some((due.worker, model)) } else { None });
    let Some((worker, model)) = calls.next_back() else { return };
    let place = worker.device.place;
    if script.told == DriverState::Dead || !short(script, place) {
        return;
    }
    stay_ends(script, (place, model));
    script.lying.remove(&(place, model));
    if script.seeded.below(2) == 0 {
        read(script, CardsRead::Done);
    }
    script.lose(|due| due.worker == worker && matches!(due.owed, Owed::Answer { model: of, .. } if of == model));
    let failed = WorkerNews::Failed { call: 0, model, reason: "out of memory".to_owned() };
    let told = script.rig.news(worker, failed);
    script.hear(told);
}

fn see(script: &mut Script, place: DevicePlace, free: u64) {
    let moves = |due: &Due| due.worker.device.place == place && !matches!(due.owed, Owed::Answer { .. });
    let still = !script.due.iter().any(moves);
    let leaves = |model: u32| script.due.iter().any(|due| due.owed == Owed::Unload(model) && moves(due));
    for stay in script.lying.keys().filter(|(at, model)| *at == place && !leaves(*model)) {
        if free < TENTH {
            script.stays.lacks(*stay);
        } else if still {
            script.stays.fits(*stay);
        }
    }
}

fn read(script: &mut Script, drawn: CardsRead) {
    let dead = || CardsRead::Unanswered { why: "the driver is gone".to_owned() };
    let cards = if script.driver == DriverState::Dead { dead() } else { drawn };
    if cards != CardsRead::Missed {
        script.told = script.driver;
    }
    if !script.due.iter().any(|due| matches!(due.owed, Owed::Load(_))) {
        script.rig.pass(READ_EVERY);
    }
    if cards == CardsRead::Done {
        for place in PLACES {
            let held: u64 = script.lying.iter().filter(|((at, _), _)| *at == place).map(|(_, held)| held).sum();
            let room = TOTAL.saturating_sub(script.others.get(&place).copied().unwrap_or(0));
            let free = room.saturating_sub(held).saturating_sub(script.late.remove(&place).unwrap_or(0));
            script.free.insert(place, free);
            script.stays.read(place, free.saturating_add(held));
            see(script, place, free);
        }
    }
    let devices = script.free.iter().map(|(place, free)| device(*place, TOTAL, *free)).collect();
    let at = script.rig.now;
    let told = script.rig.feed(sampled(devices, cards, at));
    script.hear(told);
}

fn ask(script: &mut Script, model: u32) {
    let (id, work) = script.calls.ask(model);
    let told = script.rig.ask(1, call(id, model, Lane::Bulk, work));
    script.hear(told);
}

fn tick(script: &mut Script) {
    let told = script.rig.tick();
    script.hear(told);
}

fn step(script: &mut Script) {
    let model = script.drawn(&MODELS);
    match script.seeded.below(14) {
        0 | 1 => ask(script, model),
        2 => {
            let units = script.drawn(&[0, 1_000]);
            let told = script.rig.ask(1, waits(model, units));
            script.hear(told);
        }
        3..=6 => land(script),
        7..=9 => read(script, CardsRead::Done),
        10 => read(script, CardsRead::Missed),
        11 => {
            let (place, bytes) = (script.drawn(&[Some(CARD), Some(SECOND_CARD)]), script.drawn(&HELD));
            script.others.extend(place.map(|place| (place, bytes)));
        }
        12 => fail_a_call(script),
        13 if script.seeded.below(DRIVER_TURNS) == 0 => {
            script.driver = match script.driver {
                DriverState::Answers => DriverState::Dead,
                DriverState::Dead => DriverState::Answers,
            };
        }
        _ => tick(script),
    }
}

fn settle(script: &mut Script) {
    for _ in 0..ROUNDS {
        script.rig.pass(Duration::from_secs(1));
        read(script, CardsRead::Done);
        while !script.due.is_empty() {
            land(script);
        }
        tick(script);
    }
}

fn faults_of(seed: u64) -> Vec<String> {
    let mut script = Script::new(seed);
    for _ in 0..STEPS {
        step(&mut script);
    }
    script.others.clear();
    for model in MODELS {
        let told = script.rig.ask(1, waits(model, 0));
        script.hear(told);
    }
    settle(&mut script);
    let waiting = script.calls.waiting();
    if !waiting.is_empty() {
        script.faults.push(format!("calls still wait: {waiting:?}"));
    }
    script.faults.iter().map(|fault| format!("seed {seed}: {fault} ({:?})", script.own)).collect()
}

#[test]
fn no_model_is_told_as_too_large_no_call_as_failed_and_no_load_ordered_anew_before_the_readings_allow_it() {
    let faults: Vec<String> = (0..SCRIPTS).flat_map(faults_of).collect();
    assert_eq!(faults, Vec::<String>::new());
}
