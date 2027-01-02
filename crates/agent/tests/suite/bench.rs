use std::collections::{BTreeMap, BTreeSet};

use sift_agent::known::WorkerKey;
use sift_plan::hosting::DeviceId;
use sift_proto::agent::AgentTold;
use sift_proto::asks::PackageAt;
use sift_proto::calls::{CallWork, ModelCall};
use sift_proto::worker::{ModelKind, ModelLoad, WorkerOrder};

use crate::rig::{MODEL_BYTES, package};

pub(crate) const KINDS: [ModelKind; 3] = [ModelKind::Embedding, ModelKind::Ranking, ModelKind::Reading];
pub(crate) const TIGHT_TOTAL: u64 = 1_000;
pub(crate) const TIGHT_BUDGET: u64 = 900;
pub(crate) const ENGINE_CALLS: u64 = 1_000_000;
const TIGHT_BYTES: [u64; 3] = [500, 400, 300];

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Card {
    Ample,
    Tight,
}

pub(crate) fn packaged(number: u32) -> PackageAt {
    let place = usize::try_from(number.saturating_sub(1)).unwrap_or(0);
    let kind = KINDS.get(place).copied().unwrap_or(ModelKind::Embedding);
    package(u8::try_from(number).unwrap_or(0), kind)
}

pub(crate) fn bytes_held(card: Card, kind: ModelKind) -> u64 {
    let place = KINDS.iter().position(|one| *one == kind).unwrap_or(0);
    let tight = TIGHT_BYTES.get(place).copied().unwrap_or(MODEL_BYTES);
    if card == Card::Tight { tight } else { MODEL_BYTES }
}

pub(crate) fn engine_of(id: u64) -> u32 {
    u32::try_from(id.checked_div(ENGINE_CALLS).unwrap_or(0)).unwrap_or(0)
}

#[derive(Default)]
pub(crate) struct Tally {
    pub(crate) open: BTreeSet<u64>,
    pub(crate) gone: BTreeSet<u64>,
    pub(crate) told: BTreeMap<u64, u32>,
    next: u64,
}

impl Tally {
    pub(crate) fn asked(&mut self, engine: u32) -> u64 {
        self.next = self.next.saturating_add(1);
        let id = u64::from(engine).saturating_mul(ENGINE_CALLS).saturating_add(self.next);
        self.open.insert(id);
        id
    }

    pub(crate) fn heard(&mut self, told: &AgentTold) {
        let call = match told {
            AgentTold::Answer(answer) => answer.id,
            AgentTold::Refused { call, .. }
            | AgentTold::NotNow { call, .. }
            | AgentTold::Failed { call, .. }
            | AgentTold::Unable { call, .. }
            | AgentTold::Crowded { call } => *call,
            AgentTold::Joined { .. } | AgentTold::Facts { .. } | AgentTold::Sign(_) | AgentTold::State(_) => return,
        };
        if call == 0 {
            return;
        }
        assert!(!self.gone.contains(&call), "call {call} was told after it was withdrawn");
        let count = self.told.entry(call).or_insert(0);
        *count = count.saturating_add(1);
        assert_eq!(*count, 1, "call {call} was told twice");
    }

    pub(crate) fn unsettled(&self) -> Vec<u64> {
        self.open.iter().copied().filter(|id| !self.told.contains_key(id)).collect()
    }

    pub(crate) fn drop_call(&mut self, id: u64) {
        self.open.remove(&id);
        self.gone.insert(id);
    }
}

pub(crate) enum Move {
    Load(ModelLoad),
    Unload(u32),
}

pub(crate) struct Bench {
    pub(crate) card: Card,
    pub(crate) moves: Vec<(WorkerKey, Move)>,
    pub(crate) calls: Vec<(WorkerKey, ModelCall)>,
    pub(crate) turns: Vec<(WorkerKey, u32)>,
    pub(crate) held: BTreeMap<(WorkerKey, u32), u64>,
    pub(crate) hands: BTreeMap<DeviceId, WorkerKey>,
    pub(crate) aside: BTreeSet<WorkerKey>,
}

impl Bench {
    pub(crate) const fn new(card: Card) -> Self {
        Self {
            card,
            moves: Vec::new(),
            calls: Vec::new(),
            turns: Vec::new(),
            held: BTreeMap::new(),
            hands: BTreeMap::new(),
            aside: BTreeSet::new(),
        }
    }

    fn occupy(&mut self, worker: WorkerKey) {
        let before = self.hands.insert(worker.device, worker);
        assert_eq!(before, None, "a device with a call in hand was given another");
        assert!(!self.aside.contains(&worker), "a worker that stands aside was given more");
    }

    pub(crate) fn ordered(&mut self, worker: WorkerKey, order: WorkerOrder) {
        match order {
            WorkerOrder::Load(load) => self.hold(worker, load),
            WorkerOrder::Unload { model } => self.moves.push((worker, Move::Unload(model))),
            WorkerOrder::Call(call) => {
                if !matches!(call.work, CallWork::Read { .. }) {
                    self.occupy(worker);
                }
                self.calls.push((worker, call));
            }
            WorkerOrder::Turn { model } => {
                self.occupy(worker);
                self.turns.push((worker, model));
            }
            WorkerOrder::Hello { .. } | WorkerOrder::Bye => {}
        }
    }

    fn hold(&mut self, worker: WorkerKey, load: ModelLoad) {
        self.held.insert((worker, load.model), bytes_held(self.card, load.kind));
        let used: u64 = self.held.values().sum();
        if self.card == Card::Tight {
            assert!(used <= TIGHT_BUDGET, "{used} bytes are held on the card");
        }
        self.moves.push((worker, Move::Load(load)));
    }

    pub(crate) fn purge(&mut self, worker: WorkerKey) {
        self.moves.retain(|(at, _)| *at != worker);
        self.calls.retain(|(at, _)| *at != worker);
        self.turns.retain(|(at, _)| *at != worker);
        self.held.retain(|(at, _), _| *at != worker);
        self.hands.retain(|_, at| *at != worker);
        self.aside.remove(&worker);
    }

    pub(crate) fn put_out(&mut self, worker: WorkerKey, model: u32) -> Vec<u64> {
        let pooled = |(at, call): &(WorkerKey, ModelCall)| {
            *at == worker && call.head.model == model && matches!(call.work, CallWork::Read { .. })
        };
        let put: Vec<u64> = self.calls.iter().filter(|one| pooled(one)).map(|(_, call)| call.head.id).collect();
        self.calls.retain(|one| !pooled(one));
        put
    }

    pub(crate) fn pending(&self) -> usize {
        [self.moves.len(), self.calls.len(), self.turns.len()].iter().sum()
    }

    pub(crate) fn pooled(&self) -> Vec<(WorkerKey, u32)> {
        let pool = self.calls.iter().filter(|(_, call)| matches!(call.work, CallWork::Read { .. }));
        pool.map(|(worker, call)| (*worker, call.head.model)).collect()
    }

    pub(crate) fn loading(&self) -> impl Iterator<Item = WorkerKey> + '_ {
        let loads = self.moves.iter().filter(|(_, ordered)| matches!(ordered, Move::Load(_)));
        loads.map(|(worker, _)| *worker)
    }

    pub(crate) fn standing(&self) -> Vec<WorkerKey> {
        let loading: BTreeSet<WorkerKey> = self.loading().collect();
        self.held.keys().map(|(worker, _)| *worker).filter(|at| !loading.contains(at)).collect()
    }
}

pub(crate) fn oldest(moves: &[(WorkerKey, Move)]) -> Vec<usize> {
    let first = |place: &usize| {
        let at = moves.get(*place).map(|(worker, _)| *worker);
        !moves.iter().take(*place).any(|(worker, _)| Some(*worker) == at)
    };
    (0..moves.len()).filter(first).collect()
}

pub(crate) fn release(bench: &mut Bench, worker: WorkerKey) {
    if !bench.aside.remove(&worker) {
        bench.hands.retain(|_, at| *at != worker);
    }
}

pub(crate) fn stand_aside(bench: &mut Bench, worker: WorkerKey) -> Option<u32> {
    let turned = bench.turns.iter().find(|(at, _)| *at == worker).map(|(_, model)| *model);
    let rowed = |(at, call): &&(WorkerKey, ModelCall)| *at == worker && !matches!(call.work, CallWork::Read { .. });
    let model = turned.or_else(|| bench.calls.iter().find(rowed).map(|(_, call)| call.head.model));
    release(bench, worker);
    bench.aside.insert(worker);
    model
}

pub(crate) fn come_back(bench: &mut Bench, worker: WorkerKey) {
    if !bench.hands.contains_key(&worker.device) && bench.aside.remove(&worker) {
        bench.hands.insert(worker.device, worker);
    }
}
