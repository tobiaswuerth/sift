use std::cell::OnceCell;
use std::fmt::{self, Display, Formatter};
use std::path::{Path, PathBuf};

use sift_engine::config::{Config, ModelChoice, Origin};
use sift_engine::fault::Fault;
use sift_engine::home::{Home, stored_source};
use sift_fetch::libraries::RouteLibraries;
use sift_model::formula::Purpose;
use sift_model::gpu::gigabytes;
use sift_model::libraries::Libraries;
use sift_model::offered::Provided;
use sift_sync::folder::Folder;

use crate::arguments::Hardware;
use crate::models::{choice, fitting, held, section};
use crate::named::{Deliveries, Offering, Packages, Parcel, Whereabouts, hauled, place};
use crate::setup::directions::{Course, Directions, GpuProbe, Supplies};
use crate::setup::dwelling::free;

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

pub(crate) struct Agenda<'a> {
    pub(crate) runtime: Option<Supplies<'a>>,
    pub(crate) course: Course<'a>,
    pub(crate) model: Provision<'a>,
    pub(crate) ranker: Provision<'a>,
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

fn unfit(folder: PathBuf, kind: Purpose, fault: &Fault) -> Provision<'static> {
    let section = section(kind);
    let why = format!("{fault}: set another with `sift {section} FOLDER`, or take `package` out of `[{section}]`");
    Provision::Unfit { folder, why }
}

impl<'a> Findings<'a> {
    pub(crate) fn begin(packages: Packages<'a>, tables: &'a [Libraries], probe: GpuProbe<'a>) -> Result<Self, Fault> {
        let config = packages.home.read()?;
        let Packages { home, trust, .. } = packages;
        let directions = Directions { home, tables, probe, trust, set: config.route, found: OnceCell::new() };
        Ok(Self { packages, config, directions })
    }

    pub(crate) fn shown(&self, folder: &Path) -> String {
        let entry = self.packages.entries.iter().find(|entry| Folder::same(&place(self.packages.home, entry), folder));
        entry.map_or_else(|| folder.to_string_lossy().into_owned(), |entry| entry.name.to_owned())
    }

    fn provision(&self, kind: Purpose) -> Result<Provision<'a>, Fault> {
        let found = match choice(&self.config, kind) {
            ModelChoice::Without => return Ok(Provision::Kept(None)),
            ModelChoice::Open => match self.packages.entries.iter().find(|entry| entry.kind == kind) {
                None => return Ok(Provision::Kept(None)),
                Some(entry) => self.packages.offered(entry)?,
            },
            ModelChoice::Package(folder) => self.packages.held(folder)?,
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

    pub(crate) fn plan(&self, device: Hardware) -> Result<Agenda<'a>, Fault> {
        let elsewhere = self.config.runtime.is_some();
        Ok(Agenda {
            runtime: if elsewhere { None } else { self.directions.runtime()? },
            course: self.directions.course(device)?,
            model: self.provision(Purpose::Embedding)?,
            ranker: self.provision(Purpose::Ranking)?,
        })
    }
}

impl Agenda<'_> {
    fn supplies(&self) -> impl Iterator<Item = &Supplies<'_>> {
        self.runtime.iter().chain(&self.course.supplies).filter(|supplies| !supplies.here)
    }

    fn packages(&self) -> impl Iterator<Item = &Provided> {
        [&self.model, &self.ranker].into_iter().filter_map(|provision| {
            let Provision::Offered(Parcel { entry, here: false, .. }) = provision else { return None };
            Some(*entry)
        })
    }

    pub(crate) fn awaited(&self) -> Vec<String> {
        let libraries = self.supplies().map(Supplies::named);
        libraries.chain(self.packages().map(|entry| entry.name.to_owned())).collect()
    }

    pub(crate) fn hauled(&self, home: &Home, offering: &mut Offering<'_>) -> Deliveries {
        let libraries = self.supplies().map(|supplies| RouteLibraries::new(supplies.route(), &supplies.needed));
        let libraries: Vec<RouteLibraries<'_>> = libraries.collect();
        hauled(home, &libraries, &self.packages().collect::<Vec<_>>(), offering)
    }

    pub(crate) fn demand(&self) -> Demand {
        let libraries = self.supplies().map(|supplies| Demand { bytes: supplies.bytes(), disk: supplies.disk() });
        let packages = self.packages().map(|entry| Demand { bytes: entry.length(), disk: entry.length() });
        libraries.chain(packages).fold(Demand::default(), Demand::and)
    }

    fn room(&self) -> u64 {
        let libraries = self.supplies().map(|supplies| supplies.bytes().saturating_add(supplies.disk()));
        libraries.chain(self.packages().map(Provided::length)).fold(0, u64::saturating_add)
    }

    pub(crate) fn fits(&self, home: &Home) -> Result<(), Fault> {
        let needed = self.room();
        let Some(short) = needed.checked_sub(free(home)?).filter(|short| *short > 0) else { return Ok(()) };
        Err(Fault::Refused(format!(
            "nothing was changed: the disk of {} is {} short of the {} that are still to come: make room there, or have \
             sift keep its data elsewhere with `sift setup --data FOLDER`",
            home.folder.display(),
            gigabytes(short),
            gigabytes(needed)
        )))
    }
}
