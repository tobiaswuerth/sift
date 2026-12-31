use std::path::{Path, PathBuf, absolute};

use sift_core::time::Deadline;
use sift_engine::certificate::{PemFile, vouching};
use sift_engine::changes;
use sift_engine::config::{AgentNamed, Config, ModelChoice};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::models::{MODEL_LOADING, require_kind};
use sift_model::describing_package::DescribingPackage;
use sift_model::formula::Purpose;
use sift_model::layout_package::LayoutPackage;
use sift_model::lines_package::LinesPackage;
use sift_model::package::{Package, PackageWords, Trust};
use sift_model::reading_folder::ReadingFolder;
use sift_model::reading_package::ReadingPackage;

use crate::addresses::check_far;

const READS_NO_PAGES: &str =
    "this model encodes and reads no pages: write its folder as `package` under `[model]` in sift.toml";
const ONLY_RANKS: &str =
    "this model ranks and reads no pages: write its folder as `package` under `[ranker]` in sift.toml";
const WHOLE_READER: &str = "this folder holds a reading model, which neither encodes nor ranks: write it as `package` \
                            under `[reader]` in sift.toml";
const PART_OF_A_READER: &str = "this package is one part of a reading model and neither encodes nor ranks: write the \
                                folder in which all its parts lie as `package` under `[reader]` in sift.toml";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModelRole {
    Encoder,
    Ranker,
    Reader,
}

pub(crate) const ROLES: [ModelRole; 3] = [ModelRole::Encoder, ModelRole::Ranker, ModelRole::Reader];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RemoteRun {
    pub(crate) agent: AgentNamed,
    pub(crate) certificate: Option<PathBuf>,
}

impl ModelRole {
    pub(crate) const fn section(self) -> &'static str {
        match self {
            Self::Encoder => "model",
            Self::Ranker => "ranker",
            Self::Reader => "reader",
        }
    }

    pub(crate) const fn choice(self, config: &Config) -> &ModelChoice {
        match self {
            Self::Encoder => &config.model,
            Self::Ranker => &config.ranker,
            Self::Reader => &config.reader,
        }
    }

    pub(crate) const fn held(self, config: &Config) -> Option<&PathBuf> {
        self.choice(config).package()
    }

    const fn purpose(self) -> Option<Purpose> {
        match self {
            Self::Encoder => Some(Purpose::Embedding),
            Self::Ranker => Some(Purpose::Ranking),
            Self::Reader => None,
        }
    }

    const fn chosen(self, config: &mut Config) -> &mut ModelChoice {
        match self {
            Self::Encoder => &mut config.model,
            Self::Ranker => &mut config.ranker,
            Self::Reader => &mut config.reader,
        }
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

pub(crate) fn require_model(home: &Home, folder: &Path, role: ModelRole, trust: Trust<'_>) -> Result<(), Fault> {
    let (files, deadline) = (home.files.as_ref(), Deadline::within(home.clock.as_ref(), MODEL_LOADING));
    let Some(purpose) = role.purpose() else {
        let whole = ReadingFolder::open(files, folder, trust, deadline);
        return whole.map(drop).map_err(|unfit| no_reader(home, folder, deadline).unwrap_or_else(|| unfit.into()));
    };
    let package = Package::open(files, folder, trust, deadline)
        .map_err(|unfit| sent_to_reader(home, folder, deadline).unwrap_or_else(|| unfit.into()))?;
    require_kind(package.formula(), purpose)
}

pub(crate) fn require_words(home: &Home, folder: &Path, role: ModelRole) -> Result<(), Fault> {
    let (files, deadline) = (home.files.as_ref(), Deadline::within(home.clock.as_ref(), MODEL_LOADING));
    let Some(purpose) = role.purpose() else {
        return Ok(ReadingFolder::lying(files, folder, deadline).map(drop)?);
    };
    require_kind(PackageWords::open(files, folder, Trust::Name, deadline)?.formula(), purpose)
}

fn sent_to_reader(home: &Home, folder: &Path, deadline: Deadline) -> Option<Fault> {
    let files = home.files.as_ref();
    let kinds = [ReadingPackage::is_one, LayoutPackage::is_one, LinesPackage::is_one, DescribingPackage::is_one];
    let part = kinds.iter().any(|is_one| matches!(is_one(files, folder, deadline), Ok(true)));
    let whole = || ReadingFolder::lying(files, folder, deadline).is_ok();
    let said = if part { Some(PART_OF_A_READER) } else { whole().then_some(WHOLE_READER) };
    said.map(|said| Fault::Refused(said.to_owned()))
}

fn no_reader(home: &Home, folder: &Path, deadline: Deadline) -> Option<Fault> {
    let opened = Package::open(home.files.as_ref(), folder, Trust::Name, deadline);
    let of = |kind: Purpose| matches!(&opened, Ok(package) if package.formula().kind == kind);
    let said = [(Purpose::Embedding, READS_NO_PAGES), (Purpose::Ranking, ONLY_RANKS)];
    said.into_iter().find(|(kind, _)| of(*kind)).map(|(_, said)| Fault::Refused(said.to_owned()))
}

pub(crate) fn run_elsewhere(config: &Config) -> Option<RemoteRun> {
    config.agent.clone().map(|agent| RemoteRun { agent, certificate: config.agent_certificate.clone() })
}

pub(crate) fn exchange(home: &Home, was: &Config, role: ModelRole, folder: &Path) -> Result<bool, Fault> {
    changes::change(home, |config| {
        if role.choice(config) != role.choice(was) {
            return Ok(false);
        }
        *role.chosen(config) = ModelChoice::Package(folder.to_path_buf());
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
