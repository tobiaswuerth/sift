use std::cell::OnceCell;
use std::fmt::{self, Display, Formatter};
use std::path::{Path, PathBuf};

use sift_engine::config::{Config, ModelChoice, Origin};
use sift_engine::fault::Fault;
use sift_engine::home::{Home, stored_source};
use sift_fetch::fetch::{Load, WordsLoad};
use sift_fetch::libraries::RouteLibraries;
use sift_fetch::named::ShelvedLoad;
use sift_model::gpu::gigabytes;
use sift_model::offered::Provided;
use sift_sync::folder::Folder;

use crate::models::{ModelRole, ROLES, RemoteRun, require_model, require_words};
use crate::named::{Deliveries, Offering, Packages, Parcel, Whereabouts, hauled, room};
use crate::setup::directions::{Course, Directions, Scout, Supplies};
use crate::setup::dwelling::free;
use crate::setup::siting::Siting;

pub(crate) struct Findings<'a> {
    pub(crate) packages: Packages<'a>,
    pub(crate) config: Config,
    pub(crate) directions: Directions<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Provision<'a> {
    Kept(Option<PathBuf>),
    Unfit { folder: PathBuf, why: String },
    Offered(Parcel<'a>),
}

pub(crate) struct ModelPlan<'a> {
    pub(crate) role: ModelRole,
    pub(crate) provision: Provision<'a>,
    pub(crate) remote: Option<RemoteRun>,
}

pub(crate) struct Agenda<'a> {
    pub(crate) runtime: Option<Supplies<'a>>,
    pub(crate) course: Option<Course<'a>>,
    pub(crate) models: [ModelPlan<'a>; ROLES.len()],
}

struct LoadAwaited<'a> {
    shelf: &'a Path,
    load: Box<dyn Load + 'a>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Demand {
    pub(crate) bytes: u64,
    pub(crate) disk: u64,
}

impl Demand {
    const fn and(self, other: Self) -> Self {
        Self { bytes: self.bytes.saturating_add(other.bytes), disk: self.disk.saturating_add(other.disk) }
    }
}

impl Display for Demand {
    fn fmt(&self, out: &mut Formatter<'_>) -> fmt::Result {
        if *self == Self::default() {
            return out.write_str("nothing to download");
        }
        write!(out, "{} to download, {} on the disk", gigabytes(self.bytes), gigabytes(self.disk))
    }
}

pub(crate) fn unsynced(home: &Home, config: &Config) -> bool {
    let mut folders = config.collections.iter().filter(|(_, origin)| matches!(origin, Origin::Folder(_)));
    folders.any(|(name, _)| !matches!(stored_source(home, name), Ok(Some(_))))
}

pub(crate) fn load<'a>(entry: &'a Provided, remote: Option<&RemoteRun>) -> Box<dyn Load + 'a> {
    if remote.is_some() { Box::new(WordsLoad::new(entry)) } else { Box::new(*entry) }
}

pub(crate) fn arriving(load: &dyn Load) -> u64 {
    load.shares().iter().map(|share| share.arriving()).fold(0, u64::saturating_add)
}

fn unfit(folder: PathBuf, role: ModelRole, fault: &Fault) -> Provision<'static> {
    let section = role.section();
    let why =
        format!("{fault}: write another folder as `package` under `[{section}]` in sift.toml, or take that line out");
    Provision::Unfit { folder, why }
}

impl<'a> Findings<'a> {
    pub(crate) const fn over(packages: Packages<'a>, config: Config, scout: &'a Scout<'a>) -> Self {
        let Packages { home, trust, .. } = packages;
        let directions = Directions { home, scout, trust, set: config.route, found: OnceCell::new() };
        Self { packages, config, directions }
    }

    pub(crate) fn wants(&self, role: ModelRole) -> bool {
        match role.choice(&self.config) {
            ModelChoice::Without => false,
            ModelChoice::Open => !self.packages.offers(role).is_empty(),
            ModelChoice::Package(_) => true,
        }
    }

    pub(crate) fn shown(&self, folder: &Path) -> String {
        self.packages.named(folder).map_or_else(|| folder.to_string_lossy().into_owned(), str::to_owned)
    }

    fn own(&self, folder: PathBuf, role: ModelRole, remote: Option<&RemoteRun>) -> Provision<'a> {
        let Packages { home, trust, .. } = self.packages;
        let fits = if remote.is_some() {
            require_words(home, &folder, role)
        } else {
            require_model(home, &folder, role, trust)
        };
        match fits {
            Ok(()) => Provision::Kept(Some(folder)),
            Err(fault) => unfit(folder, role, &fault),
        }
    }

    fn provision(&self, role: ModelRole, remote: Option<&RemoteRun>) -> Result<Provision<'a>, Fault> {
        let found = match role.choice(&self.config) {
            ModelChoice::Without => return Ok(Provision::Kept(None)),
            ModelChoice::Open => match self.packages.offers(role).first() {
                None => return Ok(Provision::Kept(None)),
                Some(offer) => self.packages.offered(offer)?,
            },
            ModelChoice::Package(folder) => self.packages.held(folder, role)?,
        };
        let parcel = match found {
            Whereabouts::Folder(folder) => return Ok(self.own(folder, role, remote)),
            Whereabouts::Offered(parcel) if remote.is_some() => self.packages.callable(parcel)?,
            Whereabouts::Offered(parcel) => parcel,
        };
        let stays = parcel.here() && self.set(&parcel.place, role);
        Ok(if stays { Provision::Kept(Some(parcel.place)) } else { Provision::Offered(parcel) })
    }

    pub(crate) fn set(&self, folder: &Path, role: ModelRole) -> bool {
        role.held(&self.config).is_some_and(|held| Folder::same(held, folder))
    }

    fn placing(&self, role: ModelRole, siting: &Siting) -> Result<ModelPlan<'a>, Fault> {
        let remote = siting.remote().filter(|_| self.wants(role)).cloned();
        Ok(ModelPlan { role, provision: self.provision(role, remote.as_ref())?, remote })
    }

    fn away(&self, siting: &Siting) -> bool {
        siting.remote().is_some() && ROLES.into_iter().any(|role| self.wants(role))
    }

    pub(crate) fn plan(&self, siting: &Siting) -> Result<Agenda<'a>, Fault> {
        let away = self.away(siting);
        let runtime = if away || self.config.runtime.is_some() { None } else { self.directions.runtime()? };
        let device = || siting.hardware().unwrap_or_else(|| self.directions.usual());
        let course = if away { None } else { Some(self.directions.course(device())?) };
        let [encoder, ranker, reader] = ROLES.map(|role| self.placing(role, siting));
        Ok(Agenda { runtime, course, models: [encoder?, ranker?, reader?] })
    }
}

impl LoadAwaited<'_> {
    fn shelved(&self) -> ShelvedLoad<'_> {
        ShelvedLoad { shelf: self.shelf, load: self.load.as_ref() }
    }
}

impl<'a> Agenda<'a> {
    fn supplies(&self) -> impl Iterator<Item = &Supplies<'a>> {
        self.runtime
            .iter()
            .chain(self.course.iter().flat_map(|course| &course.supplies))
            .filter(|supplies| !supplies.here)
    }

    fn packages(&self) -> Vec<LoadAwaited<'_>> {
        let mut awaited = Vec::new();
        for ModelPlan { provision, remote, .. } in &self.models {
            let Provision::Offered(parcel) = provision else { continue };
            let missing = parcel.parts.iter().filter(|part| !part.here);
            let loads = missing.map(|part| load(part.entry, remote.as_ref()));
            awaited.extend(loads.map(|load| LoadAwaited { shelf: &parcel.shelf, load }));
        }
        awaited
    }

    pub(crate) fn whole(&self) -> bool {
        self.supplies().next().is_none() && self.packages().is_empty()
    }

    fn libraries(&self) -> Vec<RouteLibraries<'_>> {
        self.supplies().map(|supplies| RouteLibraries::new(supplies.route(), &supplies.needed)).collect()
    }

    pub(crate) fn hauled(&self, home: &Home, offering: &mut Offering<'_>) -> Deliveries {
        let packages = self.packages();
        hauled(home, &self.libraries(), &packages.iter().map(LoadAwaited::shelved).collect::<Vec<_>>(), offering)
    }

    pub(crate) fn demand(&self) -> Demand {
        let libraries = self.supplies().map(|supplies| Demand { bytes: supplies.bytes(), disk: supplies.disk() });
        let packages = self.packages();
        let sized =
            packages.iter().map(|awaited| arriving(awaited.load.as_ref())).map(|bytes| Demand { bytes, disk: bytes });
        libraries.chain(sized).fold(Demand::default(), Demand::and)
    }

    pub(crate) fn fits(&self, home: &Home) -> Result<(), Fault> {
        let packages = self.packages();
        let room = room(home, &self.libraries(), &packages.iter().map(LoadAwaited::shelved).collect::<Vec<_>>());
        let needed = room.map_err(Fault::failed)?;
        let Some(short) = needed.checked_sub(free(home)?).filter(|short| *short > 0) else { return Ok(()) };
        Err(Fault::Refused(format!(
            "nothing was changed: the disk of {} is {} short of the {} that are still to come: make room there, or \
             have sift keep its data on another disk: name a folder there with `--data`, or, where `--home` or the \
             environment named this one, with that",
            home.folder.display(),
            gigabytes(short),
            gigabytes(needed)
        )))
    }
}
