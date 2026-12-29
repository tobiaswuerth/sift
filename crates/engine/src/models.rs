use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::help::Helpers;
use sift_core::time::{Clock, Deadline};
use sift_encode::dial::{AgentAt, dialled};
use sift_encode::models::{CropKind, ModelAt, PageWork};
use sift_encode::paging::PageLooker;
use sift_encode::words::RowWords;
use sift_encode::{
    AgentPlace, AgentSite, AgentState, Agents, AgentsMade, Decoder, Encoder, JOIN_WAIT, ModelTold, ModelUsed, Outliner,
    Ranker, Reached, WorkerFault, awaited_for, name_models,
};
use sift_model::describing_package::DescribingPackage;
use sift_model::formula::Purpose;
use sift_model::layout_package::LayoutPackage;
use sift_model::lines_package::LinesPackage;
use sift_model::package::{PackageWords, Trust};
use sift_model::reading_folder::ReadingFolder;
use sift_proto::asks::PackageAt;
use sift_proto::reading::SCAN_LONGEST;
use sift_proto::worker::ModelKind;
use sift_reach::dial::Dialer;
use sift_tls::trust::Trusted;

use crate::certificate::{PemFile, vouching};
use crate::config::{AgentNamed, Config, ModelChoice};
use crate::fault::Fault;
use crate::home::Home;
use crate::hosting::{OWN_AGENT, agent_shown, told_status, unloaded_beside};
use crate::reply::{AgentStatus, ModelStatus};
use crate::starter::Starter;

pub const MODEL_LOADING: std::time::Duration = std::time::Duration::from_mins(12);
const UNTOLD_MODEL: &str = "the agent was not told of the model: this is a fault of sift";

pub type OwnAgent = Arc<dyn Fn() -> Result<Reached, WorkerFault> + Send + Sync>;

pub fn require_kind(formula: &sift_model::formula::Formula, kind: Purpose) -> Result<(), Fault> {
    if formula.kind == kind {
        return Ok(());
    }
    Err(Fault::Refused(match kind {
        Purpose::Embedding => "this model ranks and does not encode: set it with `sift ranker FOLDER`".to_owned(),
        Purpose::Ranking => "this model encodes and does not rank: set it with `sift model FOLDER`".to_owned(),
    }))
}

pub(crate) struct PagesRead {
    pub(crate) agents: Arc<Agents>,
    pub(crate) looker: Arc<PageLooker>,
    pub(crate) model: ContentHash,
    pub(crate) longest: u16,
}

#[derive(Clone, PartialEq, Eq)]
struct ModelsSite {
    model: ModelChoice,
    ranker: ModelChoice,
    reader: ModelChoice,
    agent: Option<AgentNamed>,
    certificate: Option<PathBuf>,
}

impl ModelsSite {
    fn of(config: &Config) -> Self {
        Self {
            model: config.model.clone(),
            ranker: config.ranker.clone(),
            reader: config.reader.clone(),
            agent: config.agent.clone(),
            certificate: config.agent_certificate.clone(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct ModelsHeld {
    site: ModelsSite,
    pub(crate) agents: Option<Arc<Agents>>,
    pub(crate) encoders: Option<Result<Arc<dyn Encoder>, Fault>>,
    pub(crate) rankers: Option<Result<Arc<dyn Ranker>, Fault>>,
    pub(crate) readers: Option<Result<Arc<PagesRead>, Fault>>,
    packages: [Option<PackageAt>; 3],
    read_by: [Option<PackageAt>; 3],
    searched: u32,
}

struct RowsUsed {
    words: RowWords,
    package: PackageAt,
}

struct PagesUsed {
    weights: ContentHash,
    layout: PackageAt,
    lines: Option<PackageAt>,
    reader: PackageAt,
    describer: Option<PackageAt>,
}

fn at(hash: ContentHash, kind: ModelKind, folder: &Path) -> PackageAt {
    PackageAt { hash, kind, folder: folder.to_string_lossy().into_owned() }
}

fn rows(home: &Home, folder: &Path, kind: Purpose) -> Result<RowsUsed, Fault> {
    let deadline = Deadline::within(home.clock.as_ref(), MODEL_LOADING);
    let words = PackageWords::open(home.files.as_ref(), folder, Trust::Name, deadline)?;
    require_kind(words.formula(), kind)?;
    let told = match kind {
        Purpose::Embedding => ModelKind::Embedding,
        Purpose::Ranking => ModelKind::Ranking,
    };
    let package = at(words.name(), told, folder);
    Ok(RowsUsed { words: RowWords::load(&words).map_err(|fault| Fault::Refused(fault.to_string()))?, package })
}

fn pages(home: &Home, folder: &Path) -> Result<PagesUsed, Fault> {
    let files = home.files.as_ref();
    let deadline = Deadline::within(home.clock.as_ref(), MODEL_LOADING);
    let found = ReadingFolder::open(files, folder, Trust::Name, deadline)?;
    let layout = LayoutPackage::open(files, found.layout(), Trust::Name, deadline)?.name();
    let lines = found.lines().map(|part| {
        LinesPackage::open(files, part, Trust::Name, deadline).map(|lines| at(lines.name(), ModelKind::Lines, part))
    });
    let describer = found.describer().map(|part| {
        DescribingPackage::open(files, part, Trust::Name, deadline)
            .map(|package| at(package.name(), ModelKind::Describing, part))
    });
    Ok(PagesUsed {
        weights: found.weights(),
        layout: at(layout, ModelKind::Layout, found.layout()),
        lines: lines.transpose()?,
        reader: at(found.name(), ModelKind::Reading, found.reader()),
        describer: describer.transpose()?,
    })
}

fn remote(home: &Home, worker: &AgentNamed, certificate: Option<&PathBuf>) -> AgentSite {
    let (address, token) = (worker.address.clone(), worker.token.as_str().to_owned());
    let (held, named) = (home.clone(), certificate.cloned());
    let join = move || {
        let vouched = |file: &PathBuf| {
            let role = format!("the certificate named for the agent {address}");
            vouching(&held, &PemFile { role: &role, file }).map_err(|fault| WorkerFault::Refused(fault.to_string()))
        };
        let platform = || Trusted::platform().map_err(|mistrust| WorkerFault::Refused(mistrust.to_string()));
        let trusted = named.as_ref().map_or_else(platform, vouched)?;
        let reached = AgentAt { address: address.clone(), trusted: Some(trusted) };
        let wires = dialled(&Dialer::timed(Arc::clone(&held.clock)), &reached, &held.clock)?;
        Ok(Reached { wires, token: token.clone() })
    };
    AgentSite { name: worker.address.clone(), place: AgentPlace::Elsewhere, join: Box::new(join) }
}

fn sites(home: &Home, own: &OwnAgent, config: &Config) -> Vec<AgentSite> {
    let own = Arc::clone(own);
    let here = AgentSite { name: OWN_AGENT.to_owned(), place: AgentPlace::Here, join: Box::new(move || own()) };
    let far = config.agent.as_ref().map(|agent| remote(home, agent, config.agent_certificate.as_ref()));
    std::iter::once(here).chain(far).collect()
}

pub(crate) struct ModelsShown {
    pub(crate) models: [ModelStatus; 3],
    pub(crate) agents: Vec<AgentStatus>,
}

pub(crate) struct Outfit<'a> {
    pub(crate) own: &'a OwnAgent,
    pub(crate) converter: &'a Path,
    pub(crate) starter: &'a Starter,
    pub(crate) helpers: &'a Arc<dyn Helpers>,
    pub(crate) pulse: &'a Arc<dyn Clock>,
}

pub(crate) struct ModelsMade<'a> {
    pub(crate) home: &'a Home,
    pub(crate) outfit: &'a Outfit<'a>,
    pub(crate) config: &'a Config,
}

fn uses(rowed: &[&Result<RowsUsed, Fault>], reading: Option<&Result<PagesUsed, Fault>>) -> Vec<ModelUsed> {
    let alone = |package: &PackageAt| ModelUsed { package: package.clone(), beside: None };
    let mut uses: Vec<ModelUsed> =
        rowed.iter().filter_map(|used| used.as_ref().ok()).map(|used| alone(&used.package)).collect();
    if let Some(Ok(read)) = reading {
        uses.push(ModelUsed { package: read.layout.clone(), beside: read.lines.clone() });
        uses.push(alone(&read.reader));
        uses.extend(read.describer.iter().map(alone));
    }
    uses
}

impl ModelsHeld {
    pub(crate) fn build(made: &ModelsMade<'_>, before: Option<&Self>) -> Self {
        let ModelsMade { home, outfit: Outfit { own, starter, pulse, .. }, config } = *made;
        let site = ModelsSite::of(config);
        if let Some(kept) = before.filter(|earlier| earlier.site == site) {
            return kept.clone();
        }
        let encoding = config.model.package().map(|folder| rows(home, folder, Purpose::Embedding));
        let ranking = config.ranker.package().map(|folder| rows(home, folder, Purpose::Ranking));
        let reading = config.reader.package().map(|folder| pages(home, folder));
        let rowed: Vec<&Result<RowsUsed, Fault>> = encoding.iter().chain(&ranking).collect();
        let package = |used: Option<&Result<RowsUsed, Fault>>| Some(used?.as_ref().ok()?.package.clone());
        let paged = reading.as_ref().and_then(|used| used.as_ref().ok());
        let reader = paged.map(|used| used.reader.clone());
        let packages = [package(encoding.as_ref()), package(ranking.as_ref()), reader.clone()];
        let read_by = [paged.map(|used| used.layout.clone()), reader, paged.and_then(|used| used.describer.clone())];
        let agents = Agents::new(AgentsMade {
            sites: sites(home, own, config),
            uses: uses(&rowed, reading.as_ref()),
            engine: home.folder.to_string_lossy().into_owned(),
            clock: Arc::clone(pulse),
            starting: Arc::clone(starter),
            join_wait: JOIN_WAIT,
        });
        let searched = u32::try_from(rowed.iter().filter(|used| used.is_ok()).count()).unwrap_or(0);
        let linked = Linking { agents: &agents };
        let set = encoding.is_some() || ranking.is_some() || reading.is_some();
        Self {
            site,
            encoders: encoding.map(|used| used.and_then(|rows| linked.encoder(rows))),
            rankers: ranking.map(|used| used.and_then(|rows| linked.ranker(rows))),
            readers: reading.map(|used| used.and_then(|read| linked.pages(&read))),
            agents: set.then_some(agents),
            packages,
            read_by,
            searched,
        }
    }

    fn status(states: &[AgentState], package: Option<&PackageAt>, failed: Option<&Fault>) -> ModelStatus {
        if let Some(why) = failed {
            return ModelStatus::Failed(why.to_string());
        }
        let Some(package) = package else { return ModelStatus::Unset };
        told_status(states, package.hash)
    }

    pub(crate) fn statuses(&self) -> [ModelStatus; 3] {
        self.told(&self.states())
    }

    fn states(&self) -> Vec<AgentState> {
        self.agents.as_ref().map_or_default(|agents| agents.states())
    }

    fn told(&self, states: &[AgentState]) -> [ModelStatus; 3] {
        let failed = [
            self.encoders.as_ref().and_then(|held| held.as_ref().err()),
            self.rankers.as_ref().and_then(|held| held.as_ref().err()),
            self.readers.as_ref().and_then(|held| held.as_ref().err()),
        ];
        let mut places = self.packages.iter().zip(failed);
        std::array::from_fn(|_| {
            let next = places.next();
            next.map_or(ModelStatus::Unset, |(package, why)| Self::status(states, package.as_ref(), why))
        })
    }

    pub(crate) fn shown(&self) -> ModelsShown {
        let states = self.states();
        let models = self.told(&states).map(|status| unloaded_beside(&states, status));
        ModelsShown { models, agents: states.into_iter().map(agent_shown).collect() }
    }

    pub(crate) fn awaited(&self) -> [Option<String>; 3] {
        let awaited = |package: &Option<PackageAt>| awaited_for(self.agents.as_ref()?, package.as_ref()?);
        let [encoder, ranker, _] = &self.packages;
        [awaited(encoder), awaited(ranker), self.read_by.iter().find_map(awaited)]
    }

    pub(crate) fn name_again(&self) {
        if let Some(agents) = &self.agents {
            name_models(agents);
        }
    }

    pub(crate) fn seek(&self) {
        let Some(agents) = &self.agents else { return };
        let searched: Vec<u32> = (1..=self.searched).collect();
        agents.seek(&searched);
    }
}

struct Linking<'a> {
    agents: &'a Arc<Agents>,
}

impl Linking<'_> {
    fn model(&self, package: &PackageAt, told: ModelTold) -> Result<ModelAt, Fault> {
        let number = self.agents.model(package).ok_or_else(|| Fault::failed(UNTOLD_MODEL))?;
        Ok(ModelAt::new(Arc::clone(self.agents), number, told))
    }

    fn encoder(&self, used: RowsUsed) -> Result<Arc<dyn Encoder>, Fault> {
        let model = self.model(&used.package, used.words.told())?;
        Ok(Arc::new(model.doing(used.words)))
    }

    fn ranker(&self, used: RowsUsed) -> Result<Arc<dyn Ranker>, Fault> {
        let model = self.model(&used.package, used.words.told())?;
        Ok(Arc::new(model.doing(used.words)))
    }

    fn pages(&self, used: &PagesUsed) -> Result<Arc<PagesRead>, Fault> {
        let told = |package: &PackageAt| ModelTold { package: package.hash, width: 0, longest: 0 };
        let outliner: Arc<dyn Outliner> = Arc::new(self.model(&used.layout, told(&used.layout))?.doing(PageWork));
        let reader: Arc<dyn Decoder> =
            Arc::new(self.model(&used.reader, told(&used.reader))?.doing(CropKind { describes: false }));
        let describer = match &used.describer {
            Some(package) => {
                let model = self.model(package, told(package))?;
                let describing: Arc<dyn Decoder> = Arc::new(model.doing(CropKind { describes: true }));
                Some(describing)
            }
            None => None,
        };
        let looker = Arc::new(PageLooker { outliner, reader, describer, lined: used.lines.is_some() });
        let agents = Arc::clone(self.agents);
        Ok(Arc::new(PagesRead { agents, looker, model: used.weights, longest: SCAN_LONGEST }))
    }
}
