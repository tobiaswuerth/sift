use std::path::{Path, PathBuf};

use sift_engine::config::check_name;
use sift_engine::fault::Fault;
use sift_model::libraries::ModelRoute;

use crate::arguments::SetupArguments;
use crate::setup::directions::Supplies;

pub(crate) const WITHOUT: &str = "none";
pub(crate) const ROUTE_OWED: &str = "--route ROUTE";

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
    pub(crate) route: Option<ModelRoute>,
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

pub(crate) fn route(written: &str) -> Result<ModelRoute, Fault> {
    ModelRoute::named(written)
        .ok_or_else(|| Fault::Refused(format!("`{written}` is no route: give tensorrt, rtx or cpu")))
}

impl Pick {
    pub(crate) fn of(written: &Path) -> Self {
        if written == Path::new(WITHOUT) { Self::Nothing } else { Self::Package(written.to_owned()) }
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

    pub(crate) fn or(self, other: Self) -> Self {
        Self {
            collections: self.collections.or(other.collections),
            route: self.route.or(other.route),
            model: self.model.or(other.model),
            ranker: self.ranker.or(other.ranker),
        }
    }

    pub(crate) fn missing(&self, offered: &[Supplies<'_>]) -> Vec<&'static str> {
        [
            self.collections.is_none().then_some("--collection NAME=FOLDER"),
            (self.route.is_none() && !offered.is_empty()).then_some(ROUTE_OWED),
            self.model.is_none().then_some("--model PACKAGE"),
            self.ranker.is_none().then_some("--ranker PACKAGE"),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}
