use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, Hosting, ModelId};
use sift_plan::hung::{OPAQUE_TIMES, WORKER_SILENT};
use sift_plan::planner::{Planner, Reason};
use sift_plan::sizes::CallSizes;
use sift_plan::stay::SearchGaps;
use sift_proto::agent::AgentTold;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::{LoadAt, ModelFacts, WorkerNews, WorkerOrder};

use crate::calls::CallQueues;
use crate::known::{
    CardsRead, DeviceRead, DevicesSampled, MOST_MODELS, ModelFolders, Pricer, Registry, SampleTaken, WorkerKey,
};

pub const MOST_ENGINES: usize = 64;
pub const MOST_WORKERS: usize = 1 << 8;

#[derive(Debug)]
pub enum AgentEvent {
    Joined { engine: u32 },
    Asked { engine: u32, ask: EngineAsk },
    Left { engine: u32 },
    News { worker: WorkerKey, news: WorkerNews },
    Ended { worker: WorkerKey, why: String },
    ProcessEnded { worker: WorkerKey },
    Read(DevicesSampled),
    Fetching { package: ContentHash, folder: String },
    Fetched { package: ContentHash, failed: Option<String> },
    Tick,
}

#[derive(Debug, PartialEq)]
pub enum AgentEffect {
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
    pub(crate) slowest: f64,
    pub(crate) pooled: u32,
    pub(crate) waits: bool,
    pub(crate) turned: u64,
    pub(crate) spent: u64,
    pub(crate) loaded_in: Duration,
    pub(crate) longest_turn: Duration,
    pub(crate) served: BTreeSet<u32>,
}

impl HostedAt {
    pub(crate) fn serve(&mut self, engine: u32) {
        if self.served.len() < MOST_ENGINES {
            self.served.insert(engine);
        }
    }

    pub(crate) fn late(&self, now: Moment, usual: Duration) -> Moment {
        let usual = if usual.is_zero() { self.loaded_in } else { usual };
        now.after(usual.saturating_mul(OPAQUE_TIMES).max(WORKER_SILENT))
    }
}

pub(crate) struct WorkerSeat {
    pub(crate) heard: Moment,
    pub(crate) hosted: BTreeMap<ModelId, HostedAt>,
    pub(crate) steps: BTreeMap<u32, LoadAt>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hand {
    Call { agent: u64, model: ModelId, search: bool, late: Moment },
    Turn { model: ModelId, late: Moment },
}

impl Hand {
    pub(crate) const fn model(&self) -> ModelId {
        match self {
            Self::Call { model, .. } | Self::Turn { model, .. } => *model,
        }
    }

    pub(crate) const fn late(&self) -> Moment {
        match self {
            Self::Call { late, .. } | Self::Turn { late, .. } => *late,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Stale {
    Fresh,
    Soon,
    Now,
}

struct FilesFolder {
    folder: String,
    failed: Option<String>,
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
            self.folders.insert(package, FilesFolder { folder, failed: None });
        }
    }

    pub(crate) fn end(&mut self, package: &ContentHash, failed: Option<String>) -> Option<String> {
        let ended = self.folders.remove(package)?;
        let awaited = ended.failed.is_none().then(|| ended.folder.clone());
        if let Some(reason) = ended.failed.or(failed) {
            self.folders.insert(*package, FilesFolder { folder: ended.folder, failed: Some(reason) });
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
    pub(crate) hands: BTreeMap<DeviceId, Hand>,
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
            hands: BTreeMap::new(),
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
        let kind = self.registry.model(hosting.model)?.package.kind;
        Some(WorkerKey { group: crate::known::group_of(kind), device: hosting.device })
    }

    pub(crate) fn users(&self, model: ModelId) -> Vec<UserOf> {
        let using = |(engine, seat): (&u32, &EngineSeat)| Some(UserOf { engine: *engine, number: seat.number(model)? });
        self.engines.iter().filter_map(using).collect()
    }
}
