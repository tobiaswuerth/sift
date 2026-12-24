use std::path::{Path, PathBuf, absolute};

use sift_core::time::Deadline;
use sift_engine::certificate::{PemFile, vouching};
use sift_engine::changes;
use sift_engine::config::{Config, ModelChoice, WorkerAt};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::model::MODEL_LOADING;
use sift_model::formula::Purpose;
use sift_model::gpu::gigabytes;
use sift_model::offered::Provided;
use sift_model::package::{Package, Trust};
use sift_serve::wire::printed::Notice;

use crate::addresses::check_far;
use crate::arguments::Elsewhere;
use crate::named::{Packages, Parcel, Whereabouts};

pub struct Chosen {
    pub kind: Purpose,
    pub package: Option<PathBuf>,
    pub elsewhere: Elsewhere,
}

struct RemoteRun {
    worker: WorkerAt,
    certificate: Option<PathBuf>,
}

pub(crate) struct Fitting {
    folder: PathBuf,
    width: u32,
}

pub(crate) const fn section(kind: Purpose) -> &'static str {
    match kind {
        Purpose::Embedding => "model",
        Purpose::Ranking => "ranker",
    }
}

fn absent(entry: &Provided) -> Fault {
    let (name, section, size) = (entry.name, section(entry.kind), gigabytes(entry.length()));
    Fault::Refused(format!(
        "`{name}` is not here, and only `sift setup` downloads: it brings the {size} where the settings name no other \
         `package` under `[{section}]`"
    ))
}

fn found(packages: &Packages<'_>, written: &Path, kind: Purpose) -> Result<Fitting, Fault> {
    match packages.whereabouts(written, kind)? {
        Whereabouts::Folder(folder) => fitting(packages.home, folder, kind, Trust::Contents),
        Whereabouts::Offered(Parcel { place, here: true, .. }) => fitting(packages.home, place, kind, packages.trust),
        Whereabouts::Offered(Parcel { entry, .. }) => Err(absent(entry)),
    }
}

fn remote(home: &Home, elsewhere: Elsewhere) -> Result<Option<RemoteRun>, Fault> {
    let Elsewhere { worker: Some(written), certificate } = elsewhere else { return Ok(None) };
    let worker = WorkerAt::parse(&written)?;
    check_far(&worker.address)?;
    let certificate = certificate.map(absolute).transpose().map_err(Fault::refused)?;
    if let Some(file) = &certificate {
        vouching(home, &PemFile { role: "`--certificate`", file })?;
    }
    Ok(Some(RemoteRun { worker, certificate }))
}

pub fn choose(home: &Home, chosen: Chosen, entries: &[Provided]) -> Result<String, Fault> {
    let Chosen { kind, package, elsewhere } = chosen;
    let remote = remote(home, elsewhere)?;
    home.read()?;
    let packages = Packages { home, entries, trust: Trust::Name };
    let fitting = package.map(|written| found(&packages, &written, kind)).transpose()?;
    changes::change(home, |config| {
        Ok(match kind {
            Purpose::Embedding => modelled(config, fitting, remote),
            Purpose::Ranking => ranked(config, fitting, remote),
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

fn run_elsewhere(config: &Config, kind: Purpose) -> Option<RemoteRun> {
    let (worker, certificate) = match kind {
        Purpose::Embedding => (&config.worker, &config.worker_certificate),
        Purpose::Ranking => (&config.ranker_worker, &config.ranker_certificate),
    };
    worker.clone().map(|worker| RemoteRun { worker, certificate: certificate.clone() })
}

pub(crate) fn exchange(home: &Home, was: &Config, kind: Purpose, fitting: Fitting) -> Result<bool, Fault> {
    changes::change(home, |config| {
        if choice(config, kind) != choice(was, kind) {
            return Ok(false);
        }
        let remote = run_elsewhere(config, kind);
        match kind {
            Purpose::Embedding => modelled(config, Some(fitting), remote),
            Purpose::Ranking => ranked(config, Some(fitting), remote),
        };
        Ok(true)
    })
}

fn modelled(config: &mut Config, fitting: Option<Fitting>, remote: Option<RemoteRun>) -> String {
    let Some(Fitting { folder, width }) = fitting else {
        config.model = ModelChoice::Without;
        (config.worker, config.worker_certificate) = (None, None);
        return Notice::new().with("model", None).shown();
    };
    let (shown, width) = (folder.to_string_lossy().into_owned(), width.to_string());
    let (worker, certificate) = remote.map(|run| (run.worker, run.certificate)).unzip();
    let address = worker.as_ref().map(|worker| worker.address.clone());
    config.model = ModelChoice::Package(folder);
    (config.worker, config.worker_certificate) = (worker, certificate.flatten());
    Notice::new().with("model", Some(&shown)).with("width", Some(&width)).with("worker", address.as_deref()).shown()
}

fn ranked(config: &mut Config, fitting: Option<Fitting>, remote: Option<RemoteRun>) -> String {
    let set = remote.filter(|_| fitting.is_some());
    let (worker, certificate) = set.map(|run| (run.worker, run.certificate)).unzip();
    let named = fitting.as_ref().map(|fitting| fitting.folder.to_string_lossy().into_owned());
    let address = worker.as_ref().map(|worker| worker.address.clone());
    config.ranker = fitting.map_or(ModelChoice::Without, |fitting| ModelChoice::Package(fitting.folder));
    (config.ranker_worker, config.ranker_certificate) = (worker, certificate.flatten());
    Notice::new().with("ranker", named.as_deref()).with("worker", address.as_deref()).shown()
}
