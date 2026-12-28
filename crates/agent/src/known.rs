use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_model::priced::{FormPriced, ModelPriced};
use sift_model::unfit::Unfit;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelGroup, ModelId};
use sift_plan::prices::{Price, Prices};
use sift_proto::asks::PackageAt;
use sift_proto::worker::{ModelKind, ModelLoad};

pub const MOST_MODELS: usize = 64;
pub const MOST_DEVICES_KNOWN: usize = 64;
pub const MACHINE: u32 = 0;
pub const SEATS_AHEAD: u32 = 2;
const NO_PACKAGE: &str = "the agent holds no files of that model, and it is none that sift provides: put its folder, named by its hash, \
     into the agent's folder of models' files, then end the agent on its machine with `sift agent --end` and start it \
     again";
const UNFETCHED: &str = "the model's files could not be fetched to the agent's machine";
const FETCHED_ANEW: &str = "end the engine with `sift stop`, and its next call has them fetched anew";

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

pub trait Pricer: Send {
    fn priced(&self, package: &PackageAt, device: &DeviceRead) -> Result<ModelPriced, Unfit>;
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
pub const fn decodes(kind: ModelKind) -> bool {
    matches!(kind, ModelKind::Reading | ModelKind::Describing)
}

#[derive(Clone, Copy)]
pub(crate) enum LoadTried<'a> {
    Landed,
    Refused { size: u32, reason: &'a str },
    Lost,
    Crowded { reason: &'a str },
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
            Self::Unfetched(reason) => write!(shown, "{UNFETCHED}: {reason}; {FETCHED_ANEW}"),
            Self::Unfit(unfit) => write!(shown, "{unfit}"),
        }
    }
}

impl std::error::Error for Unpriced {}

pub(crate) struct LoadRefused {
    pub(crate) device: DeviceId,
    pub(crate) reason: String,
}

pub(crate) struct ModelKnown {
    pub(crate) package: PackageAt,
    pub(crate) unpriced: Option<Unpriced>,
    pub(crate) refused: Option<LoadRefused>,
    pub(crate) crowded: BTreeMap<DeviceId, String>,
    pub(crate) beside: Option<ModelId>,
    pub(crate) lists: BTreeMap<DeviceId, ModelPriced>,
    pub(crate) lost: BTreeSet<DeviceId>,
}

impl ModelKnown {
    pub(crate) fn form(&self, device: DeviceId, size: u32) -> Option<&FormPriced> {
        self.lists.get(&device)?.forms.iter().find(|form| form.size == size)
    }

    pub(crate) fn widest(&self, device: DeviceId) -> Option<&FormPriced> {
        self.lists.get(&device)?.forms.iter().max_by_key(|form| form.size)
    }

    pub(crate) fn listed(&self) -> bool {
        self.lists.values().any(|list| !list.forms.is_empty())
    }

    pub(crate) fn serves(&self, device: DeviceId) -> bool {
        self.lists.get(&device).is_some_and(|list| !list.forms.is_empty())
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
pub(crate) struct Registry {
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
        self.models.insert(
            id,
            ModelKnown {
                package: package.clone(),
                unpriced: None,
                refused: None,
                crowded: BTreeMap::new(),
                beside,
                lists: BTreeMap::new(),
                lost: BTreeSet::new(),
            },
        );
        Some(id)
    }

    pub(crate) fn place(&mut self, model: ModelId, package: &PackageAt) -> FolderTaken {
        let Some(known) = self.models.get_mut(&model) else { return FolderTaken::AsBefore };
        if package.folder.is_empty() && !known.package.folder.is_empty() {
            return FolderTaken::AsBefore;
        }
        known.unpriced = None;
        if known.package.folder == package.folder {
            return FolderTaken::AsBefore;
        }
        known.package.folder.clone_from(&package.folder);
        for tried in built_on(self, model) {
            self.models.entry(tried).and_modify(|one| {
                one.refused = None;
                one.crowded.clear();
            });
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
        self.models.entry(hosting.model).and_modify(|known| match priced {
            Ok(list) => {
                known.lists.insert(hosting.device, list);
            }
            Err(unpriced) => {
                known.lists.remove(&hosting.device);
                known.unpriced = Some(unpriced);
            }
        });
    }

    pub(crate) fn record(&mut self, hosting: Hosting, tried: LoadTried<'_>) {
        let Some(known) = self.models.get_mut(&hosting.model) else { return };
        match tried {
            LoadTried::Landed => {
                known.refused.take_if(|refused| refused.device == hosting.device);
                known.crowded.remove(&hosting.device);
                known.lost.remove(&hosting.device);
            }
            LoadTried::Lost => {
                let room = known.lost.len() < MOST_DEVICES_KNOWN;
                known.lost.extend(room.then_some(hosting.device));
            }
            LoadTried::Crowded { reason } => {
                let room = known.crowded.len() < MOST_DEVICES_KNOWN || known.crowded.contains_key(&hosting.device);
                known.crowded.extend(room.then(|| (hosting.device, reason.to_owned())));
            }
            LoadTried::Refused { size, reason } => {
                known.refused = Some(LoadRefused { device: hosting.device, reason: reason.to_owned() });
                let list = known.lists.entry(hosting.device);
                list.and_modify(|list| list.forms.retain(|form| form.size != size));
                if !known.serves(hosting.device) {
                    known.crowded.remove(&hosting.device);
                }
            }
        }
    }

    pub(crate) fn forget(&mut self, device: DeviceId) {
        for known in self.models.values_mut() {
            known.lists.remove(&device);
            known.lost.remove(&device);
            known.refused.take_if(|refused| refused.device == device);
            known.crowded.remove(&device);
        }
    }

    pub(crate) fn prices(&self, hosting: Hosting) -> Option<Prices> {
        let known = self.models.get(&hosting.model)?;
        let list = known.lists.get(&hosting.device)?;
        let beside = known.beside.and_then(|beside| self.models.get(&beside));
        let companion = beside.and_then(|beside| beside.widest(hosting.device).zip(beside.lists.get(&hosting.device)));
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
