use std::path::{Path, PathBuf, absolute};

use sift_core::time::Deadline;
use sift_engine::certificate::{PemFile, vouching};
use sift_engine::changes;
use sift_engine::config::{AgentNamed, Config, ModelChoice};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::models::{MODEL_LOADING, require_kind};
use sift_engine::runtimes::brought;
use sift_model::describing_package::DescribingPackage;
use sift_model::formula::Purpose;
use sift_model::gpu::gigabytes;
use sift_model::layout_package::LayoutPackage;
use sift_model::libraries::ModelRoute;
use sift_model::lines_package::LinesPackage;
use sift_model::offered::Provided;
use sift_model::package::{Package, PackageWords, Trust};
use sift_model::reading_folder::ReadingFolder;
use sift_model::reading_package::ReadingPackage;
use sift_serve::wire::printed::Notice;

use crate::addresses::check_far;
use crate::engines::{EngineMaker, make_ready};
use crate::named::{Packages, Parcel, Whereabouts};

const READS_NO_PAGES: &str = "this model encodes and reads no pages: set it with `sift model FOLDER`";
const ONLY_RANKS: &str = "this model ranks and reads no pages: set it with `sift ranker FOLDER`";
const WHOLE_READER: &str =
    "this folder holds a reading model, which neither encodes nor ranks: set it with `sift reader FOLDER`";
const PART_OF_A_READER: &str = "this package is one part of a reading model and neither encodes nor ranks: set the \
                                folder in which all its parts lie with `sift reader FOLDER`";

pub struct Chosen {
    pub kind: Purpose,
    pub package: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RemoteRun {
    pub(crate) agent: AgentNamed,
    pub(crate) certificate: Option<PathBuf>,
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

fn found(packages: &Packages<'_>, written: &Path, kind: Purpose, remote: Option<&RemoteRun>) -> Result<Fitting, Fault> {
    match packages.whereabouts(written, kind)? {
        Whereabouts::Folder(folder) => fitting(packages.home, folder, kind, Trust::Contents),
        Whereabouts::Offered(parcel) if remote.is_some() => {
            let Parcel { entry, place, here } = packages.callable(parcel)?;
            if here { called(packages.home, place, kind) } else { Err(absent(entry)) }
        }
        Whereabouts::Offered(Parcel { place, here: true, .. }) => fitting(packages.home, place, kind, packages.trust),
        Whereabouts::Offered(Parcel { entry, .. }) => Err(absent(entry)),
    }
}

pub(crate) fn agent_at(written: &str) -> Result<AgentNamed, Fault> {
    let agent = AgentNamed::parse(written)?;
    check_far(&agent.address)?;
    Ok(agent)
}

pub(crate) fn vouched(home: &Home, certificate: Option<PathBuf>) -> Result<Option<PathBuf>, Fault> {
    let certificate = certificate.map(absolute).transpose().map_err(Fault::refused)?;
    if let Some(file) = &certificate {
        vouching(home, &PemFile { role: "`--certificate`", file })?;
    }
    Ok(certificate)
}

pub fn choose(home: &Home, chosen: Chosen, entries: &[Provided]) -> Result<String, Fault> {
    let Chosen { kind, package } = chosen;
    let remote = run_elsewhere(&home.read()?);
    let packages = Packages { home, entries, trust: Trust::Name };
    let fitting = package.map(|written| found(&packages, &written, kind, remote.as_ref())).transpose()?;
    changes::change(home, |config| {
        Ok(match kind {
            Purpose::Embedding => modelled(config, fitting),
            Purpose::Ranking => ranked(config, fitting),
        })
    })
}

pub(crate) fn fitting(home: &Home, folder: PathBuf, kind: Purpose, trust: Trust<'_>) -> Result<Fitting, Fault> {
    let deadline = Deadline::within(home.clock.as_ref(), MODEL_LOADING);
    let package = Package::open(home.files.as_ref(), &folder, trust, deadline)
        .map_err(|unfit| sent_to_reader(home, &folder, deadline).unwrap_or_else(|| unfit.into()))?;
    require_kind(package.formula(), kind)?;
    Ok(Fitting { folder, width: package.formula().width })
}

pub(crate) fn called(home: &Home, folder: PathBuf, kind: Purpose) -> Result<Fitting, Fault> {
    let deadline = Deadline::within(home.clock.as_ref(), MODEL_LOADING);
    let words = PackageWords::open(home.files.as_ref(), &folder, Trust::Name, deadline)?;
    require_kind(words.formula(), kind)?;
    Ok(Fitting { folder, width: words.formula().width })
}

fn sent_to_reader(home: &Home, folder: &Path, deadline: Deadline) -> Option<Fault> {
    let files = home.files.as_ref();
    let kinds = [ReadingPackage::is_one, LayoutPackage::is_one, LinesPackage::is_one, DescribingPackage::is_one];
    let part = kinds.iter().any(|is_one| matches!(is_one(files, folder, deadline), Ok(true)));
    let whole = || ReadingFolder::open(files, folder, Trust::Name, deadline).is_ok();
    let said = if part { Some(PART_OF_A_READER) } else { whole().then_some(WHOLE_READER) };
    said.map(|said| Fault::Refused(said.to_owned()))
}

fn no_reader(home: &Home, folder: &Path, deadline: Deadline) -> Option<Fault> {
    let opened = Package::open(home.files.as_ref(), folder, Trust::Name, deadline);
    let of = |kind: Purpose| matches!(&opened, Ok(package) if package.formula().kind == kind);
    let said = [(Purpose::Embedding, READS_NO_PAGES), (Purpose::Ranking, ONLY_RANKS)];
    said.into_iter().find(|(kind, _)| of(*kind)).map(|(_, said)| Fault::Refused(said.to_owned()))
}

pub fn choose_reader(home: &Home, folder: Option<PathBuf>, maker: &mut EngineMaker<'_>) -> Result<String, Fault> {
    let folder = folder.map(absolute).transpose().map_err(Fault::refused)?;
    let on_engines = brought(home)? == Some(ModelRoute::TensorRt) && home.read()?.agent.is_none();
    let engines = if let Some(folder) = &folder {
        let deadline = Deadline::within(home.clock.as_ref(), MODEL_LOADING);
        let model = ReadingFolder::open(home.files.as_ref(), folder, Trust::Contents, deadline)
            .map_err(|unfit| no_reader(home, folder, deadline).unwrap_or_else(|| unfit.into()))?;
        on_engines.then(|| make_ready(home, &model, maker)).transpose()?
    } else {
        None
    };
    changes::change(home, |config| {
        let shown = folder.as_ref().map(|folder| folder.to_string_lossy().into_owned());
        config.reader = folder.map_or(ModelChoice::Without, ModelChoice::Package);
        let notice = Notice::new().with("reader", shown.as_deref());
        Ok(engines.iter().fold(notice, |notice, built| notice.with("engines", Some(built))).shown())
    })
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

pub(crate) fn run_elsewhere(config: &Config) -> Option<RemoteRun> {
    config.agent.clone().map(|agent| RemoteRun { agent, certificate: config.agent_certificate.clone() })
}

pub(crate) fn exchange(home: &Home, was: &Config, kind: Purpose, fitting: Fitting) -> Result<bool, Fault> {
    changes::change(home, |config| {
        if choice(config, kind) != choice(was, kind) {
            return Ok(false);
        }
        match kind {
            Purpose::Embedding => modelled(config, Some(fitting)),
            Purpose::Ranking => ranked(config, Some(fitting)),
        };
        Ok(true)
    })
}

pub(crate) fn station(home: &Home, was: &Config, remote: Option<&RemoteRun>) -> Result<bool, Fault> {
    changes::change(home, |config| {
        if run_elsewhere(config) != run_elsewhere(was) {
            return Ok(false);
        }
        config.agent = remote.map(|run| run.agent.clone());
        config.agent_certificate = remote.and_then(|run| run.certificate.clone());
        Ok(true)
    })
}

fn modelled(config: &mut Config, fitting: Option<Fitting>) -> String {
    let Some(Fitting { folder, width }) = fitting else {
        config.model = ModelChoice::Without;
        return Notice::new().with("model", None).shown();
    };
    let (shown, width) = (folder.to_string_lossy().into_owned(), width.to_string());
    config.model = ModelChoice::Package(folder);
    Notice::new().with("model", Some(&shown)).with("width", Some(&width)).shown()
}

fn ranked(config: &mut Config, fitting: Option<Fitting>) -> String {
    let named = fitting.as_ref().map(|fitting| fitting.folder.to_string_lossy().into_owned());
    config.ranker = fitting.map_or(ModelChoice::Without, |fitting| ModelChoice::Package(fitting.folder));
    Notice::new().with("ranker", named.as_deref()).shown()
}
