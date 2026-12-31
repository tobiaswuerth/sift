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
use sift_model::layout_package::LayoutPackage;
use sift_model::libraries::ModelRoute;
use sift_model::lines_package::LinesPackage;
use sift_model::package::{Package, PackageWords, Trust};
use sift_model::reading_folder::ReadingFolder;
use sift_model::reading_package::ReadingPackage;
use sift_serve::wire::printed::Notice;

use crate::addresses::check_far;
use crate::engines::{EngineMaker, make_ready};

const READS_NO_PAGES: &str =
    "this model encodes and reads no pages: write its folder as `package` under `[model]` in sift.toml";
const ONLY_RANKS: &str =
    "this model ranks and reads no pages: write its folder as `package` under `[ranker]` in sift.toml";
const WHOLE_READER: &str =
    "this folder holds a reading model, which neither encodes nor ranks: set it with `sift reader FOLDER`";
const PART_OF_A_READER: &str = "this package is one part of a reading model and neither encodes nor ranks: set the \
                                folder in which all its parts lie with `sift reader FOLDER`";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RemoteRun {
    pub(crate) agent: AgentNamed,
    pub(crate) certificate: Option<PathBuf>,
}

pub(crate) const fn section(kind: Purpose) -> &'static str {
    match kind {
        Purpose::Embedding => "model",
        Purpose::Ranking => "ranker",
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

pub(crate) fn require_model(home: &Home, folder: &Path, kind: Purpose, trust: Trust<'_>) -> Result<(), Fault> {
    let deadline = Deadline::within(home.clock.as_ref(), MODEL_LOADING);
    let package = Package::open(home.files.as_ref(), folder, trust, deadline)
        .map_err(|unfit| sent_to_reader(home, folder, deadline).unwrap_or_else(|| unfit.into()))?;
    require_kind(package.formula(), kind)
}

pub(crate) fn require_words(home: &Home, folder: &Path, kind: Purpose) -> Result<(), Fault> {
    let deadline = Deadline::within(home.clock.as_ref(), MODEL_LOADING);
    let words = PackageWords::open(home.files.as_ref(), folder, Trust::Name, deadline)?;
    require_kind(words.formula(), kind)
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

pub fn choose_reader(home: &Home, folder: PathBuf, maker: &mut EngineMaker<'_>) -> Result<String, Fault> {
    let folder = absolute(folder).map_err(Fault::refused)?;
    let on_engines = brought(home)? == Some(ModelRoute::TensorRt) && home.read()?.agent.is_none();
    let deadline = Deadline::within(home.clock.as_ref(), MODEL_LOADING);
    let model = ReadingFolder::open(home.files.as_ref(), &folder, Trust::Contents, deadline)
        .map_err(|unfit| no_reader(home, &folder, deadline).unwrap_or_else(|| unfit.into()))?;
    let engines = on_engines.then(|| make_ready(home, &model, maker)).transpose()?;
    changes::change(home, |config| {
        let notice = Notice::new().with("reader", Some(&folder.to_string_lossy()));
        config.reader = ModelChoice::Package(folder);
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

pub(crate) fn exchange(home: &Home, was: &Config, kind: Purpose, folder: &Path) -> Result<bool, Fault> {
    changes::change(home, |config| {
        if choice(config, kind) != choice(was, kind) {
            return Ok(false);
        }
        let chosen = match kind {
            Purpose::Embedding => &mut config.model,
            Purpose::Ranking => &mut config.ranker,
        };
        *chosen = ModelChoice::Package(folder.to_path_buf());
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
