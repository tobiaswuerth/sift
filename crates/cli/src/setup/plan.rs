use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use sift_engine::config::{Config, ModelChoice, Origin, check_name};
use sift_engine::fault::Fault;
use sift_engine::home::{CONFIG, Home, stored_source};
use sift_model::formula::Purpose;
use sift_model::libraries::Libraries;
use sift_model::offered::Provided;
use sift_sync::folder::Folder;

use crate::models::{choice, fitting, flag, held};
use crate::named::{Packages, Parcel, Whereabouts, place};
use crate::settle::{kept, local};
use crate::setup::answers::{Answers, NamedFolder, Pick};
use crate::setup::consents::Downloads;
use crate::setup::directions::{Course, Directions, GpuProbe};

pub(crate) struct Findings<'a> {
    pub(crate) packages: Packages<'a>,
    pub(crate) config: Config,
    pub(crate) fresh: bool,
    pub(crate) directions: Directions<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Provision<'a> {
    Kept(Option<PathBuf>),
    Open(&'a Provided),
    Cleared,
    Folder(PathBuf),
    Unfit { folder: PathBuf, why: String },
    Offered(Parcel<'a>),
}

pub(crate) struct Agenda<'a> {
    pub(crate) folders: Vec<NamedFolder>,
    pub(crate) course: Course<'a>,
    pub(crate) model: Provision<'a>,
    pub(crate) ranker: Provision<'a>,
}

pub(crate) fn unsynced(home: &Home, config: &Config) -> Vec<String> {
    let folders = config.collections.iter().filter(|(_, origin)| matches!(origin, Origin::Folder(_)));
    let names = folders.map(|(name, _)| name);
    names.filter(|name| !matches!(stored_source(home, name), Ok(Some(_)))).cloned().collect()
}

fn unfit(folder: PathBuf, kind: Purpose, fault: &Fault) -> Provision<'static> {
    let flag = flag(kind);
    Provision::Unfit { folder, why: format!("{fault}: give another with {flag}, or {flag} none") }
}

impl<'a> Findings<'a> {
    pub(crate) fn begin(packages: Packages<'a>, tables: &'a [Libraries], probe: GpuProbe<'a>) -> Result<Self, Fault> {
        let config = packages.home.read()?;
        let fresh = packages.home.get(CONFIG)?.is_none();
        let Packages { home, trust, .. } = packages;
        let directions = Directions { home, tables, probe, trust, set: config.route, found: OnceCell::new() };
        Ok(Self { packages, config, fresh, directions })
    }

    pub(crate) fn shown(&self, folder: &Path) -> String {
        let entry = self.packages.entries.iter().find(|entry| Folder::same(&place(self.packages.home, entry), folder));
        entry.map_or_else(|| folder.to_string_lossy().into_owned(), |entry| entry.name.to_owned())
    }

    pub(crate) fn lacking(&self, wanted: NamedFolder) -> Result<Option<NamedFolder>, Fault> {
        let NamedFolder { name, folder } = wanted;
        check_name(&name)?;
        let folder = local(self.packages.home, folder)?;
        Ok(if kept(&self.config, &name, &folder)? { None } else { Some(NamedFolder { name, folder }) })
    }

    pub(crate) fn owed(&self, kind: Purpose) -> Option<&'a Provided> {
        let open = *choice(&self.config, kind) == ModelChoice::Open;
        self.packages.entries.iter().find(|entry| open && entry.kind == kind)
    }

    pub(crate) fn usual(&self, accepted: &BTreeSet<String>) -> Result<Answers, Fault> {
        let owed = |kind| self.owed(kind).map(|entry| Pick::Package(PathBuf::from(entry.name)));
        Ok(Answers {
            collections: Some(Vec::new()),
            route: self.directions.usual(accepted)?,
            model: owed(Purpose::Embedding),
            ranker: owed(Purpose::Ranking),
        })
    }

    pub(crate) fn provision(&self, pick: Option<Pick>, kind: Purpose) -> Result<Provision<'a>, Fault> {
        match (pick, choice(&self.config, kind)) {
            (Some(Pick::Package(written)), _) => self.provided(self.packages.whereabouts(&written, kind)?, kind),
            (Some(Pick::Nothing), ModelChoice::Open | ModelChoice::Package(_)) => Ok(Provision::Cleared),
            (None, ModelChoice::Package(folder)) => match self.packages.held(folder)? {
                Whereabouts::Folder(folder) => {
                    Ok(self.own(folder.clone(), kind).unwrap_or_else(|fault| unfit(folder, kind, &fault)))
                }
                offered @ Whereabouts::Offered(_) => self.provided(offered, kind),
            },
            (None, ModelChoice::Open) => Ok(self.owed(kind).map_or(Provision::Kept(None), Provision::Open)),
            (Some(Pick::Nothing) | None, ModelChoice::Without) => Ok(Provision::Kept(None)),
        }
    }

    fn provided(&self, found: Whereabouts<'a>, kind: Purpose) -> Result<Provision<'a>, Fault> {
        match found {
            Whereabouts::Folder(folder) => self.own(folder, kind),
            Whereabouts::Offered(offered) if offered.here && self.set(&offered.place, kind) => {
                Ok(Provision::Kept(Some(offered.place)))
            }
            Whereabouts::Offered(offered) => Ok(Provision::Offered(offered)),
        }
    }

    pub(crate) fn set(&self, folder: &Path, kind: Purpose) -> bool {
        held(&self.config, kind).is_some_and(|held| Folder::same(held, folder))
    }

    fn own(&self, folder: PathBuf, kind: Purpose) -> Result<Provision<'a>, Fault> {
        drop(fitting(self.packages.home, folder.clone(), kind, self.packages.trust)?);
        Ok(if self.set(&folder, kind) { Provision::Kept(Some(folder)) } else { Provision::Folder(folder) })
    }

    pub(crate) fn plan(&self, answers: Answers) -> Result<Agenda<'a>, Fault> {
        let mut folders: Vec<NamedFolder> = Vec::new();
        for wanted in answers.collections.into_iter().flatten() {
            if folders.iter().any(|earlier| earlier.name == wanted.name) {
                return Err(Fault::Refused(format!("the collection `{}` is given twice: name it once", wanted.name)));
            }
            folders.extend(self.lacking(wanted)?);
        }
        Ok(Agenda {
            folders,
            course: self.directions.course(answers.route)?,
            model: self.provision(answers.model, Purpose::Embedding)?,
            ranker: self.provision(answers.ranker, Purpose::Ranking)?,
        })
    }
}

impl<'a> Agenda<'a> {
    pub(crate) fn downloads(&self) -> Downloads<'a> {
        let supplies = if let Course::Owed(supplies) = &self.course { Some(supplies.clone()) } else { None };
        let packages = [&self.model, &self.ranker].into_iter().filter_map(|provision| match provision {
            Provision::Offered(Parcel { entry, here: false, .. }) => Some(*entry),
            Provision::Offered(_)
            | Provision::Kept(_)
            | Provision::Open(_)
            | Provision::Cleared
            | Provision::Folder(_)
            | Provision::Unfit { .. } => None,
        });
        Downloads { packages: packages.collect(), supplies }
    }
}
