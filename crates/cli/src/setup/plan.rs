use std::cell::OnceCell;
use std::fmt::{self, Display, Formatter};
use std::path::{Path, PathBuf};

use sift_engine::config::{Config, ModelChoice, Origin};
use sift_engine::fault::Fault;
use sift_engine::home::{Home, stored_source};
use sift_fetch::fetch::{Load, WordsLoad};
use sift_fetch::libraries::RouteLibraries;
use sift_model::formula::Purpose;
use sift_model::gpu::gigabytes;
use sift_model::offered::Provided;
use sift_sync::folder::Folder;

use crate::models::{RemoteRun, choice, fitting, held, section};
use crate::named::{Deliveries, Offering, Packages, Parcel, Whereabouts, hauled, place, room};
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
    pub(crate) provision: Provision<'a>,
    pub(crate) remote: Option<RemoteRun>,
}

pub(crate) struct Agenda<'a> {
    pub(crate) runtime: Option<Supplies<'a>>,
    pub(crate) course: Option<Course<'a>>,
    pub(crate) model: ModelPlan<'a>,
    pub(crate) ranker: ModelPlan<'a>,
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

fn unfit(folder: PathBuf, kind: Purpose, fault: &Fault) -> Provision<'static> {
    let section = section(kind);
    let why = format!("{fault}: set another with `sift {section} FOLDER`, or take `package` out of `[{section}]`");
    Provision::Unfit { folder, why }
}

impl<'a> Findings<'a> {
    pub(crate) const fn over(packages: Packages<'a>, config: Config, scout: &'a Scout<'a>) -> Self {
        let Packages { home, trust, .. } = packages;
        let directions = Directions { home, scout, trust, set: config.route, found: OnceCell::new() };
        Self { packages, config, directions }
    }

    pub(crate) fn wants(&self, kind: Purpose) -> bool {
        match choice(&self.config, kind) {
            ModelChoice::Without => false,
            ModelChoice::Open => self.packages.entries.iter().any(|entry| entry.kind == kind),
            ModelChoice::Package(_) => true,
        }
    }

    pub(crate) fn shown(&self, folder: &Path) -> String {
        let entry = self.packages.entries.iter().find(|entry| Folder::same(&place(self.packages.home, entry), folder));
        entry.map_or_else(|| folder.to_string_lossy().into_owned(), |entry| entry.name.to_owned())
    }

    fn provision(&self, kind: Purpose, remote: Option<&RemoteRun>) -> Result<Provision<'a>, Fault> {
        let found = match choice(&self.config, kind) {
            ModelChoice::Without => return Ok(Provision::Kept(None)),
            ModelChoice::Open => match self.packages.entries.iter().find(|entry| entry.kind == kind) {
                None => return Ok(Provision::Kept(None)),
                Some(entry) => self.packages.offered(entry)?,
            },
            ModelChoice::Package(folder) => self.packages.held(folder)?,
        };
        let found = match found {
            Whereabouts::Offered(parcel) if remote.is_some() => Whereabouts::Offered(self.packages.callable(parcel)?),
            Whereabouts::Folder(_) | Whereabouts::Offered(_) => found,
        };
        Ok(match found {
            Whereabouts::Folder(folder) => {
                let fits = fitting(self.packages.home, folder.clone(), kind, self.packages.trust);
                fits.map_or_else(|fault| unfit(folder.clone(), kind, &fault), |_| Provision::Kept(Some(folder.clone())))
            }
            Whereabouts::Offered(offered) if offered.here && self.set(&offered.place, kind) => {
                Provision::Kept(Some(offered.place))
            }
            Whereabouts::Offered(offered) => Provision::Offered(offered),
        })
    }

    pub(crate) fn set(&self, folder: &Path, kind: Purpose) -> bool {
        held(&self.config, kind).is_some_and(|held| Folder::same(held, folder))
    }

    fn placing(&self, kind: Purpose, siting: &Siting) -> Result<ModelPlan<'a>, Fault> {
        let remote = siting.remote(kind).filter(|_| self.wants(kind)).cloned();
        Ok(ModelPlan { provision: self.provision(kind, remote.as_ref())?, remote })
    }

    fn away(&self, siting: &Siting) -> bool {
        let mut wanted = [Purpose::Embedding, Purpose::Ranking].into_iter().filter(|kind| self.wants(*kind)).peekable();
        let read_here = self.config.reader.package().is_some() && self.config.reader_worker.is_none();
        !read_here && wanted.peek().is_some() && wanted.all(|kind| siting.remote(kind).is_some())
    }

    pub(crate) fn settled(&self) -> bool {
        self.config.route.is_some() || self.away(&Siting::as_set(&self.config))
    }

    pub(crate) fn require_workers(&self, siting: &Siting) -> Result<(), Fault> {
        if !matches!(siting, Siting::Away(_)) {
            return Ok(());
        }
        for kind in [Purpose::Embedding, Purpose::Ranking] {
            let (model, section) = (kind.word(), section(kind));
            let flag = if kind == Purpose::Embedding { "--worker" } else { "--ranker-worker" };
            match (self.wants(kind), siting.remote(kind).is_some()) {
                (true, false) => {
                    return Err(Fault::Refused(format!(
                        "one sift-model runs one model, and the {model} model has no worker yet: name its own with \
                         {flag} TOKEN@HOST:PORT, or leave that model out with `sift {section} --none`"
                    )));
                }
                (false, true) => {
                    return Err(Fault::Refused(format!(
                        "{flag} names a worker, and this sift is set to use no {model} model: leave {flag} out, or \
                         take `package` out of `[{section}]`"
                    )));
                }
                (true, true) | (false, false) => {}
            }
        }
        Ok(())
    }

    pub(crate) fn plan(&self, siting: &Siting) -> Result<Agenda<'a>, Fault> {
        let away = self.away(siting);
        let runtime = if away || self.config.runtime.is_some() { None } else { self.directions.runtime()? };
        let device = || siting.hardware().unwrap_or_else(|| self.directions.usual());
        Ok(Agenda {
            runtime,
            course: if away { None } else { Some(self.directions.course(device())?) },
            model: self.placing(Purpose::Embedding, siting)?,
            ranker: self.placing(Purpose::Ranking, siting)?,
        })
    }
}

impl<'a> Agenda<'a> {
    fn supplies(&self) -> impl Iterator<Item = &Supplies<'a>> {
        self.runtime
            .iter()
            .chain(self.course.iter().flat_map(|course| &course.supplies))
            .filter(|supplies| !supplies.here)
    }

    fn packages(&self) -> Vec<Box<dyn Load + '_>> {
        let awaited = |planned: &ModelPlan<'a>| {
            let Provision::Offered(Parcel { entry, here: false, .. }) = &planned.provision else { return None };
            Some(load(entry, planned.remote.as_ref()))
        };
        [&self.model, &self.ranker].into_iter().filter_map(awaited).collect()
    }

    pub(crate) fn awaited(&self) -> Vec<String> {
        let libraries = self.supplies().map(Supplies::named);
        libraries.chain(self.packages().iter().map(|load| load.label().to_owned())).collect()
    }

    fn libraries(&self) -> Vec<RouteLibraries<'_>> {
        self.supplies().map(|supplies| RouteLibraries::new(supplies.route(), &supplies.needed)).collect()
    }

    pub(crate) fn hauled(&self, home: &Home, offering: &mut Offering<'_>) -> Deliveries {
        let packages = self.packages();
        hauled(home, &self.libraries(), &packages.iter().map(AsRef::as_ref).collect::<Vec<_>>(), offering)
    }

    pub(crate) fn demand(&self) -> Demand {
        let libraries = self.supplies().map(|supplies| Demand { bytes: supplies.bytes(), disk: supplies.disk() });
        let packages = self.packages();
        let sized = packages.iter().map(|load| arriving(load.as_ref())).map(|bytes| Demand { bytes, disk: bytes });
        libraries.chain(sized).fold(Demand::default(), Demand::and)
    }

    pub(crate) fn fits(&self, home: &Home) -> Result<(), Fault> {
        let packages = self.packages();
        let room = room(home, &self.libraries(), &packages.iter().map(AsRef::as_ref).collect::<Vec<_>>());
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
