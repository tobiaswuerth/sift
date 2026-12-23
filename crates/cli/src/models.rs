use std::path::{Path, PathBuf};

use sift_core::time::Deadline;
use sift_engine::changes;
use sift_engine::config::{Config, ModelChoice, WorkerAt};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::model::MODEL_LOADING;
use sift_model::formula::Purpose;
use sift_model::offered::Provided;
use sift_model::package::{Package, Trust};
use sift_serve::wire::printed::Notice;

use crate::named::{Packages, Parcel, Whereabouts};

const TENTH: u64 = 100_000_000;

pub struct Chosen {
    pub kind: Purpose,
    pub package: Option<PathBuf>,
    pub worker: Option<String>,
}

pub(crate) struct Fitting {
    folder: PathBuf,
    width: u32,
}

pub(crate) fn gigabytes(bytes: u64) -> String {
    let tenths = bytes.div_ceil(TENTH);
    format!("{}.{} GB", tenths / 10, tenths % 10)
}

pub(crate) const fn flag(kind: Purpose) -> &'static str {
    match kind {
        Purpose::Embedding => "--model",
        Purpose::Ranking => "--ranker",
    }
}

fn absent(entry: &Provided) -> Fault {
    let Provided { name, kind, licence, .. } = entry;
    let (flag, size) = (flag(*kind), gigabytes(entry.length()));
    Fault::Refused(format!(
        "`{name}` is not here, and only `sift setup` downloads: `sift setup {flag} {name} --accept {licence}` brings \
         its {size} and accepts its licence, {licence}"
    ))
}

fn found(packages: &Packages<'_>, written: &Path, kind: Purpose) -> Result<Fitting, Fault> {
    match packages.whereabouts(written, kind)? {
        Whereabouts::Folder(folder) => fitting(packages.home, folder, kind, Trust::Contents),
        Whereabouts::Offered(Parcel { place, here: true, .. }) => fitting(packages.home, place, kind, packages.trust),
        Whereabouts::Offered(Parcel { entry, .. }) => Err(absent(entry)),
    }
}

pub fn choose(home: &Home, chosen: Chosen, entries: &[Provided]) -> Result<String, Fault> {
    let Chosen { kind, package, worker } = chosen;
    let worker = worker.as_deref().map(WorkerAt::parse).transpose()?;
    home.read()?;
    let packages = Packages { home, entries, trust: Trust::Name };
    let fitting = package.map(|written| found(&packages, &written, kind)).transpose()?;
    changes::change(home, |config| {
        Ok(match kind {
            Purpose::Embedding => modelled(config, fitting, worker),
            Purpose::Ranking => ranked(config, fitting, worker),
        })
    })
}

pub(crate) fn fitting(home: &Home, folder: PathBuf, kind: Purpose, trust: Trust) -> Result<Fitting, Fault> {
    let deadline = Deadline::within(home.clock.as_ref(), MODEL_LOADING);
    let package = Package::open(home.files.as_ref(), &folder, trust, deadline)?;
    let formula = package.formula();
    if formula.kind == kind {
        return Ok(Fitting { folder, width: formula.width });
    }
    let fitted = match kind {
        Purpose::Embedding => "this model ranks and does not encode: set it with `sift ranker FOLDER`",
        Purpose::Ranking => "this model encodes and does not rank: set it with `sift model FOLDER`",
    };
    Err(Fault::Refused(fitted.to_owned()))
}

pub(crate) const fn choice(config: &Config, kind: Purpose) -> &ModelChoice {
    match kind {
        Purpose::Embedding => &config.model,
        Purpose::Ranking => &config.ranker,
    }
}

pub(crate) const fn held(config: &Config, kind: Purpose) -> Option<&PathBuf> {
    choice(config, kind).package()
}

pub(crate) fn exchange(home: &Home, kind: Purpose, fitting: Option<Fitting>) -> Result<(), Fault> {
    changes::change(home, |config| {
        match kind {
            Purpose::Embedding => modelled(config, fitting, None),
            Purpose::Ranking => ranked(config, fitting, None),
        };
        Ok(())
    })
}

fn modelled(config: &mut Config, fitting: Option<Fitting>, worker: Option<WorkerAt>) -> String {
    let Some(Fitting { folder, width }) = fitting else {
        config.model = ModelChoice::Without;
        config.worker = None;
        return Notice::new().with("model", None).shown();
    };
    let (shown, width) = (folder.to_string_lossy().into_owned(), width.to_string());
    let address = worker.as_ref().map(|worker| worker.address.clone());
    config.model = ModelChoice::Package(folder);
    config.worker = worker;
    Notice::new().with("model", Some(&shown)).with("width", Some(&width)).with("worker", address.as_deref()).shown()
}

fn ranked(config: &mut Config, fitting: Option<Fitting>, worker: Option<WorkerAt>) -> String {
    let worker = worker.filter(|_| fitting.is_some());
    let named = fitting.as_ref().map(|fitting| fitting.folder.to_string_lossy().into_owned());
    let address = worker.as_ref().map(|worker| worker.address.clone());
    config.ranker = fitting.map_or(ModelChoice::Without, |fitting| ModelChoice::Package(fitting.folder));
    config.ranker_worker = worker;
    Notice::new().with("ranker", named.as_deref()).with("worker", address.as_deref()).shown()
}
