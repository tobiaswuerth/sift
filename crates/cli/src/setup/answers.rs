use std::path::{Path, PathBuf};

use sift_encode::worker::WorkerDevice;
use sift_engine::config::check_name;
use sift_engine::fault::Fault;
use sift_model::formula::Purpose;
use sift_model::offered::Provided;

use crate::arguments::SetupArguments;

pub(crate) const WITHOUT: &str = "none";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NamedFolder {
    pub(crate) name: String,
    pub(crate) folder: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    Nothing,
    Package(PathBuf),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Answers {
    pub(crate) collections: Option<Vec<NamedFolder>>,
    pub(crate) route: Option<WorkerDevice>,
    pub(crate) model: Option<Pick>,
    pub(crate) ranker: Option<Pick>,
}

fn collection(written: &str) -> Result<NamedFolder, Fault> {
    let parted = written.split_once('=').filter(|(_, folder)| !folder.is_empty());
    let (name, folder) = parted
        .ok_or_else(|| Fault::Refused(format!("`{written}` names no folder: write NAME=FOLDER, or {WITHOUT}")))?;
    check_name(name)?;
    Ok(NamedFolder { name: name.to_owned(), folder: PathBuf::from(folder) })
}

fn collections(written: &[String]) -> Result<Option<Vec<NamedFolder>>, Fault> {
    match written {
        [] => Ok(None),
        [only] if only == WITHOUT => Ok(Some(Vec::new())),
        several => several.iter().map(|one| collection(one)).collect::<Result<_, _>>().map(Some),
    }
}

pub(crate) fn route(written: &str) -> Result<WorkerDevice, Fault> {
    WorkerDevice::parse(written)
        .ok_or_else(|| Fault::Refused(format!("`{written}` is no route: give auto, gpu or cpu")))
}

impl Pick {
    pub(crate) fn of(written: &Path) -> Self {
        if written == Path::new(WITHOUT) { Self::Nothing } else { Self::Package(written.to_owned()) }
    }

    fn usual(entries: &[Provided], kind: Purpose) -> Self {
        let first = entries.iter().find(|entry| entry.kind == kind);
        first.map_or(Self::Nothing, |entry| Self::Package(PathBuf::from(entry.name)))
    }
}

impl Answers {
    pub(crate) fn given(flags: &SetupArguments) -> Result<Self, Fault> {
        Ok(Self {
            collections: collections(&flags.collections)?,
            route: flags.route.as_deref().map(route).transpose()?,
            model: flags.model.as_deref().map(Pick::of),
            ranker: flags.ranker.as_deref().map(Pick::of),
        })
    }

    pub(crate) fn usual(entries: &[Provided]) -> Self {
        Self {
            collections: Some(Vec::new()),
            route: Some(WorkerDevice::Auto),
            model: Some(Pick::usual(entries, Purpose::Embedding)),
            ranker: Some(Pick::usual(entries, Purpose::Ranking)),
        }
    }

    pub(crate) fn or(self, other: Self) -> Self {
        Self {
            collections: self.collections.or(other.collections),
            route: self.route.or(other.route),
            model: self.model.or(other.model),
            ranker: self.ranker.or(other.ranker),
        }
    }

    pub(crate) fn missing(&self) -> Vec<&'static str> {
        [
            self.collections.is_none().then_some("--collection NAME=FOLDER"),
            self.route.is_none().then_some("--route ROUTE"),
            self.model.is_none().then_some("--model PACKAGE"),
            self.ranker.is_none().then_some("--ranker PACKAGE"),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}
