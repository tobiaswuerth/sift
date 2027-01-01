use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::Moment;
use sift_model::priced::{FormPriced, ModelPriced};
use sift_model::unfit::Unfit;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelGroup, ModelId};
use sift_plan::prices::{Price, Prices};
use sift_proto::asks::PackageAt;
use sift_proto::worker::{ModelKind, ModelLoad};

use crate::opening::OpeningTurn;

pub const MOST_MODELS: usize = 64;
pub const MOST_DEVICES_KNOWN: usize = 64;
pub const MACHINE: u32 = 0;
const NO_PACKAGE: &str = "the agent holds no files of that model, and it is none that sift provides: put its folder, named by its hash, \
     into the agent's folder of models' files, then end the agent on its machine with `sift agent --end` and start it \
     again";
const UNFETCHED: &str = "the model's files could not be fetched to the agent's machine";

pub(crate) fn anew(done: &str) -> String {
    format!("end the engine with `sift stop`, and its next call has {done} anew")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceRead {
    pub place: DevicePlace,
    pub name: String,
    pub total: u64,
    pub free: u64,
}

impl DeviceRead {
    #[must_use]
    pub const fn id(&self) -> DeviceId {
        DeviceId { machine: MACHINE, place: self.place }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardsRead {
    Awaited,
    Done,
    Missed,
    Unanswered { why: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleTaken {
    Fresh,
    Missed,
    Unread,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevicesRead {
    pub devices: Vec<DeviceRead>,
    pub cards: CardsRead,
    pub processor: SampleTaken,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevicesSampled {
    pub read: DevicesRead,
    pub at: Moment,
}

pub type PackageOpening = Box<dyn FnOnce() -> Result<Box<dyn Pricer>, Unfit> + Send>;

pub trait Pricer: Send {
    fn priced(&self, package: &PackageAt, device: &DeviceRead) -> Result<ModelPriced, Unfit>;

    fn opening(&self, _package: &PackageAt) -> Option<PackageOpening> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WorkerKey {
    pub group: ModelGroup,
    pub device: DeviceId,
}

#[must_use]
pub const fn group_of(kind: ModelKind) -> ModelGroup {
    ModelGroup(match kind {
        ModelKind::Embedding | ModelKind::Ranking => 0,
        ModelKind::Layout | ModelKind::Lines => 1,
        ModelKind::Reading => 2,
        ModelKind::Describing => 3,
    })
}

#[must_use]
pub const fn takes_turns(kind: ModelKind) -> bool {
    matches!(kind, ModelKind::Layout) || shares_turns(kind)
}

#[must_use]
pub const fn shares_turns(kind: ModelKind) -> bool {
    matches!(kind, ModelKind::Reading | ModelKind::Describing)
}

pub(crate) enum LoadTried {
    Landed,
    Refused { size: u32, reason: String },
    Crowded { reason: String },
    Failed { reason: String },
}

#[derive(Debug)]
pub(crate) enum Unpriced {
    NoPackage,
    Unfetched(String),
    Unfit(Unfit),
}

impl fmt::Display for Unpriced {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPackage => shown.write_str(NO_PACKAGE),
            Self::Unfetched(reason) => write!(shown, "{UNFETCHED}: {reason}; {}", anew("them fetched")),
            Self::Unfit(unfit) => write!(shown, "{unfit}"),
        }
    }
}

impl std::error::Error for Unpriced {}

pub(crate) enum DeviceQuote {
    Listed(ModelPriced),
    Unpriced(Unpriced),
}

pub(crate) struct DeviceTried {
    pub(crate) quote: DeviceQuote,
    pub(crate) struck: Option<String>,
    pub(crate) crowded: Option<String>,
    pub(crate) failed: Option<String>,
}

pub(crate) struct ModelKnown {
    pub(crate) package: PackageAt,
    pub(crate) pricer: Option<Result<Box<dyn Pricer>, Unfit>>,
    pub(crate) opening: OpeningTurn,
    pub(crate) beside: Option<ModelId>,
    pub(crate) tried: BTreeMap<DeviceId, DeviceTried>,
    pub(crate) told: Option<String>,
}

impl ModelKnown {
    pub(crate) fn open_anew(&mut self, package: &PackageAt) {
        self.pricer = None;
        self.tried.clear();
        self.opening.ask(package.clone());
    }

    pub(crate) fn list(&self, device: DeviceId) -> Option<&ModelPriced> {
        if let DeviceQuote::Listed(list) = &self.tried.get(&device)?.quote { Some(list) } else { None }
    }

    pub(crate) fn form(&self, device: DeviceId, size: u32) -> Option<&FormPriced> {
        self.list(device)?.forms.iter().find(|form| form.size == size)
    }

    pub(crate) fn widest(&self, device: DeviceId) -> Option<&FormPriced> {
        self.list(device)?.forms.iter().max_by_key(|form| form.size)
    }

    pub(crate) fn listed(&self) -> bool {
        self.tried.keys().any(|device| self.serves(*device))
    }

    pub(crate) fn serves(&self, device: DeviceId) -> bool {
        self.list(device).is_some_and(|list| !list.forms.is_empty())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FolderTaken {
    Anew,
    AsBefore,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Paired {
    package: ContentHash,
    beside: Option<ContentHash>,
}

#[derive(Default)]
pub(crate) struct FoldersAltered {
    folders: BTreeMap<String, String>,
}

impl FoldersAltered {
    pub(crate) fn note(&mut self, folder: String, why: String) {
        if self.folders.len() < MOST_MODELS || self.folders.contains_key(&folder) {
            self.folders.insert(folder, why);
        }
    }

    pub(crate) fn why(&self, known: &ModelKnown) -> Option<String> {
        self.folders.get(&known.package.folder).cloned()
    }
}

#[derive(Default)]
pub(crate) struct Registry {
    pub(crate) altered: FoldersAltered,
    models: BTreeMap<ModelId, ModelKnown>,
    named: BTreeMap<Paired, ModelId>,
}

pub(crate) fn built_on(registry: &Registry, model: ModelId) -> Vec<ModelId> {
    let own = |(id, known): (&ModelId, &ModelKnown)| (*id == model || known.beside == Some(model)).then_some(*id);
    registry.models.iter().filter_map(own).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ModelFolders {
    own: String,
    beside: Option<String>,
}

pub(crate) fn folders_of(registry: &Registry, model: ModelId) -> Option<ModelFolders> {
    let known = registry.models.get(&model)?;
    let beside = known.beside.and_then(|beside| registry.models.get(&beside));
    Some(ModelFolders { own: known.package.folder.clone(), beside: beside.map(|beside| beside.package.folder.clone()) })
}

pub(crate) fn known_in(registry: &mut Registry, model: ModelId) -> Option<&mut ModelKnown> {
    registry.models.get_mut(&model)
}

pub(crate) fn tell(registry: &mut Registry, model: ModelId, told: Option<String>) {
    registry.models.entry(model).and_modify(|known| known.told = told);
}

impl Registry {
    pub(crate) fn know(&mut self, package: &PackageAt, lines: Option<&PackageAt>) -> Option<ModelId> {
        let beside = match lines {
            Some(lines) => Some(self.know(lines, None)?),
            None => None,
        };
        let paired = Paired { package: package.hash, beside: lines.map(|lines| lines.hash) };
        if let Some(known) = self.named.get(&paired) {
            return Some(*known);
        }
        if self.models.len() >= MOST_MODELS {
            return None;
        }
        let id = ModelId(u32::try_from(self.models.len()).map_or(u32::MAX, |held| held.saturating_add(1)));
        self.named.insert(paired, id);
        let (package, opening) = (package.clone(), OpeningTurn::default());
        let known = ModelKnown { package, pricer: None, opening, beside, tried: BTreeMap::new(), told: None };
        self.models.insert(id, known);
        Some(id)
    }

    pub(crate) fn place(&mut self, model: ModelId, package: &PackageAt) -> FolderTaken {
        let Some(known) = self.models.get_mut(&model) else { return FolderTaken::AsBefore };
        if package.folder.is_empty() || known.package.folder == package.folder {
            return FolderTaken::AsBefore;
        }
        known.package.folder.clone_from(&package.folder);
        for one in built_on(self, model) {
            self.models.entry(one).and_modify(|built| built.tried.clear());
        }
        FolderTaken::Anew
    }

    pub(crate) fn model(&self, model: ModelId) -> Option<&ModelKnown> {
        self.models.get(&model)
    }

    pub(crate) fn models(&self) -> impl Iterator<Item = ModelId> + '_ {
        self.models.keys().copied()
    }

    pub(crate) fn list(&mut self, hosting: Hosting, priced: Result<ModelPriced, Unpriced>) {
        let Some(known) = self.models.get_mut(&hosting.model) else { return };
        let room = known.tried.len() < MOST_DEVICES_KNOWN || known.tried.contains_key(&hosting.device);
        let before = known.tried.remove(&hosting.device);
        let tried = match priced {
            Ok(priced) => {
                let (crowded, failed) = before.map_or((None, None), |before| (before.crowded, before.failed));
                DeviceTried { quote: DeviceQuote::Listed(priced), struck: None, crowded, failed }
            }
            Err(why) => DeviceTried { quote: DeviceQuote::Unpriced(why), struck: None, crowded: None, failed: None },
        };
        known.tried.extend(room.then_some((hosting.device, tried)));
    }

    pub(crate) fn record(&mut self, hosting: Hosting, tried: LoadTried) {
        let known = self.models.get_mut(&hosting.model);
        let Some(known) = known else { return };
        if matches!(tried, LoadTried::Landed) {
            self.altered.folders.remove(&known.package.folder);
        }
        let Some(there) = known.tried.get_mut(&hosting.device) else { return };
        there.failed = None;
        match tried {
            LoadTried::Landed => {
                there.struck = None;
                there.crowded = None;
            }
            LoadTried::Failed { reason } => there.failed = Some(reason),
            LoadTried::Crowded { reason } => there.crowded = Some(reason),
            LoadTried::Refused { size, reason } => {
                there.struck = Some(reason);
                if let DeviceQuote::Listed(list) = &mut there.quote {
                    list.forms.retain(|form| form.size != size);
                    there.crowded.take_if(|_| list.forms.is_empty());
                }
            }
        }
    }

    pub(crate) fn forget(&mut self, device: DeviceId) {
        for known in self.models.values_mut() {
            known.tried.remove(&device);
        }
    }

    pub(crate) fn prices(&self, hosting: Hosting) -> Option<Prices> {
        let known = self.models.get(&hosting.model)?;
        let list = known.list(hosting.device)?;
        let beside = known.beside.and_then(|beside| self.models.get(&beside));
        let companion = beside.and_then(|beside| beside.widest(hosting.device).zip(beside.list(hosting.device)));
        if known.beside.is_some() && companion.is_none() {
            return None;
        }
        let (more, slower, later) =
            companion.map_or((0, 0.0, Duration::ZERO), |(form, priced)| (form.bytes, form.each, priced.load));
        let price = |form: &FormPriced| Price {
            size: form.size,
            bytes: form.bytes.saturating_add(more),
            each: form.each + slower,
            built: true,
        };
        let kind = known.package.kind;
        Some(Prices {
            group: group_of(kind),
            searched: matches!(kind, ModelKind::Embedding | ModelKind::Ranking),
            sizes: list.forms.iter().map(price).collect(),
            load: list.load.saturating_add(later),
            build: Duration::ZERO,
        })
    }

    pub(crate) fn load(&self, hosting: Hosting, size: u32) -> Option<ModelLoad> {
        let known = self.models.get(&hosting.model)?;
        let form = known.form(hosting.device, size)?;
        Some(ModelLoad {
            model: hosting.model.0,
            kind: known.package.kind,
            package: known.package.folder.clone(),
            form: form.form.clone(),
            size,
        })
    }

    pub(crate) fn beside(&self, hosting: Hosting) -> Option<ModelLoad> {
        let beside = self.models.get(&hosting.model)?.beside?;
        let known = self.models.get(&beside)?;
        let form = known.widest(hosting.device)?;
        Some(ModelLoad {
            model: beside.0,
            kind: known.package.kind,
            package: known.package.folder.clone(),
            form: form.form.clone(),
            size: form.size,
        })
    }
}
