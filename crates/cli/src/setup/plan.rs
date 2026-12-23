use std::path::{Path, PathBuf};

use sift_encode::worker::WorkerDevice;
use sift_engine::config::{Config, Origin, check_name};
use sift_engine::fault::Fault;
use sift_engine::home::{CONFIG, Home, stored_source};
use sift_model::formula::Purpose;
use sift_model::offered::Provided;
use sift_sync::folder::Folder;

use crate::models::{fitting, flag, held};
use crate::named::{Packages, Parcel, Whereabouts, place};
use crate::settle::local;
use crate::setup::answers::{Answers, NamedFolder, Pick};

pub(crate) struct Findings<'a> {
    pub(crate) packages: Packages<'a>,
    pub(crate) config: Config,
    pub(crate) fresh: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Provision<'a> {
    Kept(Option<PathBuf>),
    Cleared,
    Folder(PathBuf),
    Unfit { folder: PathBuf, why: String },
    Offered(Parcel<'a>),
}

pub(crate) struct Agenda<'a> {
    pub(crate) folders: Vec<NamedFolder>,
    pub(crate) route: Option<WorkerDevice>,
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
    pub(crate) fn begin(packages: Packages<'a>) -> Result<Self, Fault> {
        let config = packages.home.read()?;
        let fresh = packages.home.get(CONFIG)?.is_none();
        Ok(Self { packages, config, fresh })
    }

    pub(crate) fn shown(&self, folder: &Path) -> String {
        let entry = self.packages.entries.iter().find(|entry| Folder::same(&place(self.packages.home, entry), folder));
        entry.map_or_else(|| folder.to_string_lossy().into_owned(), |entry| entry.name.to_owned())
    }

    pub(crate) fn lacking(&self, wanted: NamedFolder) -> Result<Option<NamedFolder>, Fault> {
        let NamedFolder { name, folder } = wanted;
        check_name(&name)?;
        let folder = local(self.packages.home, folder)?;
        match self.config.collections.get(&name) {
            None => Ok(Some(NamedFolder { name, folder })),
            Some(Origin::Folder(held)) if Folder::same(held, &folder) => Ok(None),
            Some(_) => Err(Fault::Refused(format!(
                "the collection `{name}` holds another folder: point it there with `sift move {name} FOLDER`, or \
                 pick another name"
            ))),
        }
    }

    pub(crate) fn provision(&self, pick: Option<Pick>, kind: Purpose) -> Result<Provision<'a>, Fault> {
        let held = held(&self.config, kind);
        let unasked = pick.is_none();
        let found = match (pick, held) {
            (Some(Pick::Package(written)), _) => self.packages.whereabouts(&written, kind)?,
            (Some(Pick::Nothing), Some(_)) => return Ok(Provision::Cleared),
            (None, Some(folder)) => self.packages.held(folder)?,
            (Some(Pick::Nothing) | None, None) => return Ok(Provision::Kept(None)),
        };
        match found {
            Whereabouts::Offered(offered) if offered.here && self.set(&offered.place, kind) => {
                Ok(Provision::Kept(Some(offered.place)))
            }
            Whereabouts::Offered(offered) => Ok(Provision::Offered(offered)),
            Whereabouts::Folder(folder) => match self.own(folder.clone(), kind) {
                Err(fault) if unasked => Ok(unfit(folder, kind, &fault)),
                judged => judged,
            },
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
            route: answers.route.filter(|route| self.config.device != Some(*route)),
            model: self.provision(answers.model, Purpose::Embedding)?,
            ranker: self.provision(answers.ranker, Purpose::Ranking)?,
        })
    }
}

impl<'a> Agenda<'a> {
    pub(crate) fn downloads(&self) -> impl Iterator<Item = &'a Provided> {
        [&self.model, &self.ranker].into_iter().filter_map(|provision| match provision {
            Provision::Offered(Parcel { entry, here: false, .. }) => Some(*entry),
            Provision::Offered(_)
            | Provision::Kept(_)
            | Provision::Cleared
            | Provision::Folder(_)
            | Provision::Unfit { .. } => None,
        })
    }
}
