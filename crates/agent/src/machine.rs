use std::collections::{BTreeMap, BTreeSet};

use sift_core::hash::ContentHash;
use sift_core::time::Moment;
use sift_model::unfit::Unfit;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, Hosting, ModelId};
use sift_plan::hung::LoadNews;
use sift_plan::planner::{Happening, Planner, Reason, load_turn};
use sift_plan::sizes::CallSizes;
use sift_plan::stay::SearchGaps;
use sift_proto::agent::AgentTold;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::{LoadAt, ModelFacts, PictureWindow, WorkerNews, WorkerOrder};

use crate::calls::CallQueues;
use crate::hands::Hands;
use crate::known::{
    CardsRead, DeviceRead, DevicesSampled, MOST_MODELS, ModelFolders, Pricer, Registry, SampleTaken, WorkerKey,
    built_on,
};

pub const MOST_ENGINES: usize = 64;
pub const MOST_WORKERS: usize = 1 << 8;

pub enum AgentEvent {
    Joined { engine: u32 },
    Asked { engine: u32, ask: EngineAsk },
    Left { engine: u32 },
    News { worker: WorkerKey, news: WorkerNews },
    Ended { worker: WorkerKey, why: String },
    ProcessEnded { worker: WorkerKey },
    Worked { worker: WorkerKey, used: Option<u64> },
    Read(DevicesSampled),
    Fetching { package: ContentHash, folder: String },
    Arriving { package: ContentHash, arrived: FilesArrived },
    Fetched { package: ContentHash, failed: Option<String> },
    Opened { model: ModelId, package: PackageAt, pricer: Result<Box<dyn Pricer>, Unfit> },
    Altered { folder: String, why: String },
    Tick,
}

#[derive(Debug, PartialEq)]
pub enum AgentEffect {
    Open { model: ModelId, package: PackageAt },
    Start { worker: WorkerKey },
    Order { worker: WorkerKey, order: WorkerOrder },
    End { worker: WorkerKey },
    Tell { engine: u32, told: AgentTold },
    Part { engine: u32 },
    Close,
}

#[derive(Default)]
pub(crate) struct EngineSeat {
    pub(crate) uses: BTreeMap<u32, ModelId>,
    pub(crate) sought: BTreeSet<ModelId>,
    pub(crate) owed: BTreeMap<ModelId, Backlog>,
    pub(crate) busy: bool,
}

impl EngineSeat {
    pub(crate) fn takes(&self, number: u32) -> bool {
        self.uses.contains_key(&number) || self.uses.len() < MOST_MODELS
    }

    pub(crate) fn number(&self, model: ModelId) -> Option<u32> {
        self.uses.iter().find(|(_, used)| **used == model).map(|(number, _)| *number)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UserOf {
    pub(crate) engine: u32,
    pub(crate) number: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stands {
    Loading { since: Moment },
    In,
    Leaving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoadCompany {
    Alone,
    Beside,
}

pub(crate) struct HostedAt {
    pub(crate) size: u32,
    pub(crate) stands: Stands,
    pub(crate) beside: bool,
    pub(crate) company: LoadCompany,
    pub(crate) folders: Option<ModelFolders>,
    pub(crate) facts: Option<ModelFacts>,
    pub(crate) sizes: Option<CallSizes>,
    pub(crate) each: f64,
    pub(crate) waits: bool,
    pub(crate) turned: u64,
    pub(crate) spent: u64,
    pub(crate) served: BTreeSet<u32>,
    pub(crate) unrecorded: Option<String>,
    pub(crate) noted: Vec<String>,
}

impl HostedAt {
    pub(crate) fn note(&mut self, note: &str) {
        let told = self.noted.iter().any(|before| before == note);
        if !told && self.noted.len() < MOST_LINES_NOTED {
            let last = self.noted.len().saturating_add(1) == MOST_LINES_NOTED;
            self.noted.push(if last { MORE_NOTED } else { note }.to_owned());
        }
    }

    pub(crate) fn window(&self) -> PictureWindow {
        self.facts.as_ref().map_or_else(PictureWindow::default, |facts| facts.window)
    }

    pub(crate) fn searched_apart(&self) -> bool {
        self.facts.as_ref().is_some_and(|facts| facts.apart)
    }

    pub(crate) fn serve(&mut self, engine: u32) {
        if self.served.len() < MOST_ENGINES {
            self.served.insert(engine);
        }
    }
}

pub(crate) struct WorkerSeat {
    pub(crate) heard: Moment,
    pub(crate) used: Option<u64>,
    pub(crate) still: u32,
    pub(crate) hosted: BTreeMap<ModelId, HostedAt>,
    pub(crate) steps: BTreeMap<u32, LoadAt>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Stale {
    Fresh,
    Soon,
    Now,
}

pub(crate) const PER_CENT: u64 = 100;
pub const MOST_LINES_NOTED: usize = 5;
const MORE_NOTED: &str = "its worker noted more of this load than is shown here";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilesArrived {
    pub held: u64,
    pub length: u64,
}

impl FilesArrived {
    #[must_use]
    pub fn share(&self) -> u64 {
        self.held.saturating_mul(PER_CENT).checked_div(self.length).unwrap_or(0)
    }
}

struct FilesFolder {
    folder: String,
    failed: Option<String>,
    arrived: Option<FilesArrived>,
}

#[derive(Default)]
pub(crate) struct FilesComing {
    folders: BTreeMap<ContentHash, FilesFolder>,
}

impl FilesComing {
    pub(crate) fn begin(&mut self, package: ContentHash, folder: String) {
        if self.folders.len() >= MOST_MODELS {
            self.folders.retain(|_, files| files.failed.is_none());
        }
        if self.folders.len() < MOST_MODELS || self.folders.contains_key(&package) {
            self.folders.insert(package, FilesFolder { folder, failed: None, arrived: None });
        }
    }

    pub(crate) fn arrive(&mut self, package: ContentHash, arrived: FilesArrived) {
        self.folders.entry(package).and_modify(|files| files.arrived = Some(arrived));
    }

    pub(crate) fn arrived(&self, package: &PackageAt) -> Option<FilesArrived> {
        self.at(package)?.arrived
    }

    pub(crate) fn end(&mut self, package: &ContentHash, failed: Option<String>) -> Option<String> {
        let ended = self.folders.remove(package)?;
        let awaited = ended.failed.is_none().then(|| ended.folder.clone());
        if let Some(reason) = ended.failed.or(failed) {
            self.folders.insert(*package, FilesFolder { folder: ended.folder, failed: Some(reason), arrived: None });
        }
        awaited
    }

    fn at(&self, package: &PackageAt) -> Option<&FilesFolder> {
        self.folders.get(&package.hash).filter(|files| files.folder == package.folder)
    }

    pub(crate) fn awaited(&self, package: &PackageAt) -> bool {
        self.at(package).is_some_and(|files| files.failed.is_none())
    }

    pub(crate) fn failure(&self, package: &PackageAt) -> Option<&str> {
        self.at(package)?.failed.as_deref()
    }
}

pub struct Machine {
    pub(crate) planner: Planner,
    pub(crate) pricer: Box<dyn Pricer>,
    pub(crate) devices: BTreeMap<DeviceId, DeviceRead>,
    pub(crate) cards: CardsRead,
    pub(crate) processor: SampleTaken,
    pub(crate) registry: Registry,
    pub(crate) engines: BTreeMap<u32, EngineSeat>,
    pub(crate) workers: BTreeMap<WorkerKey, WorkerSeat>,
    pub(crate) calls: CallQueues,
    pub(crate) hands: Hands,
    pub(crate) gaps: BTreeMap<ModelId, SearchGaps>,
    pub(crate) reasons: BTreeMap<Hosting, Reason>,
    pub(crate) coming: FilesComing,
    pub(crate) stale: Stale,
    pub(crate) displaced: bool,
}

impl Machine {
    #[must_use]
    pub fn new(pricer: Box<dyn Pricer>) -> Self {
        Self {
            planner: Planner::default(),
            pricer,
            devices: BTreeMap::new(),
            cards: CardsRead::Awaited,
            processor: SampleTaken::Fresh,
            registry: Registry::default(),
            engines: BTreeMap::new(),
            workers: BTreeMap::new(),
            calls: CallQueues::default(),
            hands: Hands::default(),
            gaps: BTreeMap::new(),
            reasons: BTreeMap::new(),
            coming: FilesComing::default(),
            stale: Stale::Fresh,
            displaced: false,
        }
    }

    #[must_use]
    pub fn idle(&self) -> bool {
        self.engines.is_empty() && self.workers.is_empty()
    }

    pub(crate) fn owing(&self) -> bool {
        let queued = self.calls.queued().next().is_some();
        queued || self.engines.values().any(|seat| seat.owed.values().any(|owed| owed.units > 0))
    }

    pub(crate) fn await_work(&mut self, model: ModelId) {
        let lodged = self.workers.values().any(|seat| seat.hosted.contains_key(&model));
        self.mark(if lodged || self.displaced { Stale::Soon } else { Stale::Now });
    }

    pub(crate) fn mark(&mut self, stale: Stale) {
        self.stale = self.stale.max(stale);
    }

    pub(crate) fn hosted(&mut self, hosting: Hosting) -> Option<&mut HostedAt> {
        let key = self.key(hosting)?;
        self.workers.get_mut(&key)?.hosted.get_mut(&hosting.model)
    }

    pub(crate) fn unload(&mut self, at: Hosting, out: &mut Vec<AgentEffect>) {
        let Some(worker) = self.key(at) else { return };
        let beside = self.registry.model(at.model).and_then(|known| known.beside);
        let hosted = self.workers.get_mut(&worker).and_then(|seat| seat.hosted.get_mut(&at.model));
        let Some(hosted) = hosted else { return };
        hosted.stands = Stands::Leaving;
        if let Some(companion) = beside.filter(|_| self.sharing(worker, at.model).is_none()) {
            out.push(AgentEffect::Order { worker, order: WorkerOrder::Unload { model: companion.0 } });
        }
        out.push(AgentEffect::Order { worker, order: WorkerOrder::Unload { model: at.model.0 } });
    }

    pub(crate) fn sharing(&self, worker: WorkerKey, model: ModelId) -> Option<bool> {
        let beside = self.registry.model(model)?.beside?;
        let shares = |other: &ModelId| self.registry.model(*other).is_some_and(|known| known.beside == Some(beside));
        let seat = self.workers.get(&worker)?;
        let mut others =
            seat.hosted.iter().filter(|(other, hosted)| **other != model && hosted.stands != Stands::Leaving);
        others.find(|(other, _)| shares(other)).map(|(_, hosted)| hosted.beside)
    }

    pub(crate) fn key(&self, hosting: Hosting) -> Option<WorkerKey> {
        let holds = |(key, seat): &(&WorkerKey, &WorkerSeat)| {
            key.device == hosting.device && seat.hosted.contains_key(&hosting.model)
        };
        self.workers.iter().find(holds).map(|(key, _)| *key)
    }

    pub(crate) fn users(&self, model: ModelId) -> Vec<UserOf> {
        let using = |(engine, seat): (&u32, &EngineSeat)| Some(UserOf { engine: *engine, number: seat.number(model)? });
        self.engines.iter().filter_map(using).collect()
    }
}

pub(crate) fn loads(seat: &WorkerSeat) -> bool {
    seat.hosted.values().any(|hosted| matches!(hosted.stands, Stands::Loading { .. }))
}

pub(crate) fn first_in_turn(machine: &Machine, worker: WorkerKey) -> Option<ModelId> {
    let turn = |model: &ModelId| load_turn(&machine.planner, Hosting { model: *model, device: worker.device });
    let turns = machine.workers.get(&worker)?.hosted.keys().filter_map(|model| Some((turn(model)?, *model)));
    turns.min().map(|(_, model)| model)
}

#[must_use]
pub fn at_work(machine: &Machine) -> bool {
    let loading = |hosted: &HostedAt| matches!(hosted.stands, Stands::Loading { .. });
    let loads = machine.workers.values().any(|seat| seat.hosted.values().any(loading));
    loads || machine.owing() || !machine.hands.empty()
}

pub(crate) fn note_check(machine: &mut Machine, worker: WorkerKey, package: &str, reason: &str) {
    let Machine { workers, registry, .. } = machine;
    let Some(seat) = workers.get_mut(&worker) else { return };
    for (model, hosted) in &mut seat.hosted {
        if registry.model(*model).is_some_and(|known| known.package.folder == package) {
            hosted.unrecorded = Some(reason.to_owned());
        }
    }
}

pub(crate) fn package_loading(machine: &Machine, worker: WorkerKey) -> Option<String> {
    let model = first_in_turn(machine, worker)?;
    Some(machine.registry.model(model)?.package.folder.clone())
}

pub(crate) fn begin_loads(machine: &mut Machine, now: Moment, device: DeviceId, signed: &[LoadAt]) {
    for step in signed {
        let on = built_on(&machine.registry, ModelId(step.model)).into_iter();
        let turns = on.filter_map(|model| Some((load_turn(&machine.planner, Hosting { model, device })?, model)));
        let Some((turn, model)) = turns.min() else { continue };
        let heard = [(turn.unbegun, LoadNews::Began), (step.prepares, LoadNews::Prepares)];
        for (_, news) in heard.into_iter().filter(|(due, _)| *due) {
            machine.planner.hear(now, Happening::Load { hosting: Hosting { model, device }, news });
        }
    }
}
