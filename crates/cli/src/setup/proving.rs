use std::time::Duration;

use sift_core::time::{Clock, millis, spanned};
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::model::MODEL_LOADING;
use sift_engine::reply::{ModelStatus, Models, Reply};
use sift_model::formula::Purpose;
use sift_model::libraries::ModelRoute;
use sift_serve::wire::setup::{SetupState, SetupStep};

use crate::setup::console::{Console, unwritten};
use crate::setup::surroundings::Asking;
use crate::watching::watched;

const PREPARING: &str = "Preparing the models for this GPU";
const STARTING: &str = "Starting the models";
const NONE_TO_START: &str = "No model to start";
const RTX_EMBEDDING: LoadingTime = LoadingTime { first: Duration::from_secs(9), later: Duration::from_secs(6) };
const RTX_RANKING: LoadingTime = LoadingTime { first: Duration::from_secs(10), later: Duration::from_secs(6) };
const UNSTARTED: &str = "the engine did not start it";

#[derive(Default)]
pub(crate) struct Proof {
    pub(crate) unstarted: Vec<String>,
    pub(crate) slowed: Option<String>,
}

pub(crate) struct Startable {
    pub(crate) kind: Purpose,
    pub(crate) package: String,
}

struct LoadingTime {
    first: Duration,
    later: Duration,
}

pub(crate) struct ModelTrial<'a> {
    pub(crate) startable: &'a [Startable],
    pub(crate) route: ModelRoute,
    pub(crate) fresh: bool,
    pub(crate) clock: &'a dyn Clock,
}

impl ModelTrial<'_> {
    fn usual(&self) -> Option<Duration> {
        let usual = |one: &Startable| {
            let LoadingTime { first, later } = if one.kind == Purpose::Embedding { RTX_EMBEDDING } else { RTX_RANKING };
            if self.fresh { first } else { later }
        };
        (self.route == ModelRoute::Rtx).then(|| self.startable.iter().map(usual).sum())
    }

    fn title(&self) -> &'static str {
        if self.startable.is_empty() {
            NONE_TO_START
        } else if self.route == ModelRoute::Cpu {
            STARTING
        } else {
            PREPARING
        }
    }
}

fn answered(reply: Reply) -> Result<Models, Fault> {
    let Reply::Loaded(models) = reply else {
        return Err(Fault::Failed(format!("the engine answered a load with {reply:?}")));
    };
    Ok(models)
}

fn unanswered(fault: &Fault) -> Models {
    let status = ModelStatus::Failed(fault.to_string());
    Models { model: status.clone(), ranker: status }
}

fn hindrance(status: &ModelStatus) -> Option<String> {
    match status {
        ModelStatus::Ready { .. } => None,
        ModelStatus::Failed(why) => Some(why.clone()),
        ModelStatus::Loading => Some(format!("it is still loading after {}", spanned(MODEL_LOADING))),
        ModelStatus::Unset | ModelStatus::Unloaded => Some(UNSTARTED.to_owned()),
    }
}

fn told(package: &str, status: &ModelStatus, took: Duration, console: &mut Console<'_>) -> Result<bool, Fault> {
    let device = if let ModelStatus::Ready { device, .. } = status { Some(device.as_str()) } else { None };
    let hindrance = hindrance(status);
    let state = if hindrance.is_none() { SetupState::Done } else { SetupState::Failed };
    let (elapsed_ms, why) = (Some(millis(took)), hindrance.as_deref().or_else(|| status.note()));
    console.tell(&SetupStep::Start { package, device, state, elapsed_ms, why })?;
    Ok(hindrance.is_none())
}

pub(crate) fn plan(startable: &[Startable], console: &mut Console<'_>) -> Result<(), Fault> {
    console.mark(4, STARTING)?;
    let wanted =
        |package| SetupStep::Start { package, device: None, state: SetupState::Wanted, elapsed_ms: None, why: None };
    startable.iter().try_for_each(|one| console.tell(&wanted(&one.package)))
}

pub(crate) fn prove(trial: &ModelTrial<'_>, console: &mut Console<'_>, asking: Asking<'_>) -> Result<Proof, Fault> {
    let mut proof = Proof::default();
    console.mark(4, trial.title())?;
    if trial.startable.is_empty() {
        return Ok(proof);
    }
    let began = trial.clock.now();
    let loaded = watched(console.look(), trial.clock, trial.usual(), || asking(&Call::Load(MODEL_LOADING)))
        .map_err(unwritten)?;
    let took = trial.clock.now().since(began);
    let models = loaded.and_then(answered).unwrap_or_else(|fault| unanswered(&fault));
    for Startable { kind, package } in trial.startable {
        let status = match kind {
            Purpose::Embedding => &models.model,
            Purpose::Ranking => &models.ranker,
        };
        if !told(package, status, took, console)? {
            proof.unstarted.push(package.clone());
        }
        if let ModelStatus::Ready { device, note: Some(_) } = status {
            proof.slowed = Some(device.clone());
        }
    }
    Ok(proof)
}
