use std::path::PathBuf;
use std::time::Duration;

use sift_core::time::{Clock, millis, spanned};
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::models::MODEL_LOADING;
use sift_engine::reply::{AgentStatus, ModelStatus, Models, PROCESSOR_WORD, Reply, Status};
use sift_model::libraries::ModelRoute;
use sift_serve::wire::setup::{SetupState, SetupStep};

use crate::models::ModelRole;
use crate::setup::console::{Console, unwritten};
use crate::setup::surroundings::Asking;
use crate::watching::watched;

const PREPARING: &str = "Preparing the models for this GPU";
const STARTING: &str = "Starting the models";
const NONE_TO_START: &str = "No model to start";
const RTX_EMBEDDING: LoadingTime = LoadingTime { first: Duration::from_secs(9), later: Duration::from_secs(6) };
const RTX_RANKING: LoadingTime = LoadingTime { first: Duration::from_secs(10), later: Duration::from_secs(6) };
const UNSTARTED: &str = "the engine did not start it";
const RESTS: &str = "it is loaded once pages wait to be read";
const RESTS_BESIDE_RTX: &str = "it is loaded once pages wait to be read, and runs on the processor then: the route rtx \
                                runs no reading model on the GPU";
const AWAITS_ROOM: &str = "it waits for memory and is loaded once enough is free";

#[derive(Default)]
pub(crate) struct Proof {
    pub(crate) unstarted: Vec<String>,
    pub(crate) slowed: Option<String>,
}

pub(crate) struct Startable {
    pub(crate) role: ModelRole,
    pub(crate) package: String,
    pub(crate) folder: PathBuf,
    pub(crate) worker: Option<String>,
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
            let LoadingTime { first, later } = match one.role {
                ModelRole::Encoder => RTX_EMBEDDING,
                ModelRole::Ranker => RTX_RANKING,
                ModelRole::Reader => return None,
            };
            Some(if self.fresh { first } else { later })
        };
        (self.route == ModelRoute::Rtx).then(|| self.startable.iter().filter_map(usual).sum())
    }

    pub(crate) fn title(&self) -> &'static str {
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

struct ModelsSeen {
    models: Models,
    reader: ModelStatus,
    agents: Vec<AgentStatus>,
}

fn unanswered(fault: &Fault) -> ModelsSeen {
    let status = ModelStatus::Failed(fault.to_string());
    let models = Models { model: status.clone(), ranker: status.clone() };
    ModelsSeen { models, reader: status, agents: Vec::new() }
}

fn hindrance(status: &ModelStatus) -> Option<String> {
    match status {
        ModelStatus::Ready { .. } | ModelStatus::Waiting(_) => None,
        ModelStatus::Failed(why) | ModelStatus::Unanswered(why) => Some(why.clone()),
        ModelStatus::Loading => Some(format!("it is still loading after {}", spanned(MODEL_LOADING))),
        ModelStatus::Unset | ModelStatus::Unloaded => Some(UNSTARTED.to_owned()),
    }
}

pub(crate) fn run_there(worker: &str) -> String {
    let port = worker.rsplit(':').next().unwrap_or_default();
    format!("`sift agent --listen HOST:{port} --certificate FILE --key FILE`")
}

fn turned_away(agent: &AgentStatus) -> Option<&str> {
    agent.fault.as_deref().filter(|_| agent.refused || agent.put_off)
}

fn awaited(one: &Startable, started: &ModelStarted<'_>) -> Option<String> {
    let worker = one.worker.as_ref()?;
    let reason = match (started.status, started.named(worker)) {
        (_, Some(agent)) if turned_away(agent).is_some() => None,
        (ModelStatus::Unanswered(_), Some(AgentStatus { fault: None, .. })) => None,
        (ModelStatus::Unanswered(reason), None) => Some(reason.clone()),
        (_, named) => named.and_then(|agent| agent.fault.clone()),
    }?;
    let command = run_there(worker);
    Some(format!(
        "the agent at {worker} does not answer yet: start there {command} once `sift setup` has run there ({reason})"
    ))
}

fn refused(one: &Startable, started: &ModelStarted<'_>) -> Option<String> {
    let worker = one.worker.as_ref()?;
    let reason = started.named(worker).and_then(turned_away)?;
    Some(format!("the agent at {worker} cannot be joined: {reason}"))
}

struct StartJudged {
    state: SetupState,
    why: Option<String>,
}

struct ModelStarted<'a> {
    status: &'a ModelStatus,
    agents: &'a [AgentStatus],
    took: Duration,
    route: ModelRoute,
}

impl ModelStarted<'_> {
    fn named(&self, worker: &str) -> Option<&AgentStatus> {
        self.agents.iter().find(|agent| agent.agent == worker)
    }

    fn slowed(&self, role: ModelRole) -> Option<&str> {
        let ModelStatus::Ready { device, note } = self.status else { return None };
        let on_a_card = match self.route {
            ModelRoute::TensorRt => true,
            ModelRoute::Rtx => role != ModelRole::Reader,
            ModelRoute::Cpu => false,
        };
        (on_a_card && device == PROCESSOR_WORD).then(|| note.as_deref().unwrap_or_default())
    }

    fn resting(&self, one: &Startable) -> Option<String> {
        let rests =
            one.role == ModelRole::Reader && matches!(self.status, ModelStatus::Unloaded | ModelStatus::Loading);
        rests.then(|| if self.route == ModelRoute::Rtx { RESTS_BESIDE_RTX } else { RESTS }.to_owned())
    }

    fn judged(&self, one: &Startable) -> StartJudged {
        let waits =
            if let ModelStatus::Waiting(why) = self.status { Some(format!("{AWAITS_ROOM} ({why})")) } else { None };
        let held_up = |state| move |why| StartJudged { state, why: Some(why) };
        let awaited = awaited(one, self).or(waits).map(held_up(SetupState::Awaited));
        let refused = || refused(one, self).map(held_up(SetupState::Failed));
        let resting = || self.resting(one).map(held_up(SetupState::Awaited));
        let failed = || hindrance(self.status).map(held_up(SetupState::Failed));
        let none = StartJudged { state: SetupState::Done, why: None };
        awaited.or_else(refused).or_else(resting).or_else(failed).unwrap_or(none)
    }
}

fn told(one: &Startable, started: &ModelStarted<'_>, console: &mut Console<'_>) -> Result<bool, Fault> {
    let package = one.package.as_str();
    let device = if let ModelStatus::Ready { device, .. } = started.status { Some(device.as_str()) } else { None };
    let StartJudged { state, why } = started.judged(one);
    let slowed = started.slowed(one.role).filter(|note| !note.is_empty());
    let (elapsed_ms, why) = (Some(millis(started.took)), why.as_deref().or(slowed));
    console.tell(&SetupStep::Start { package, device, state, elapsed_ms, why })?;
    Ok(state != SetupState::Failed)
}

fn status(asking: Asking<'_>) -> Result<Status, Fault> {
    let reply = asking(&Call::Status)?;
    let Reply::Status(status) = reply else {
        return Err(Fault::Failed(format!("the engine answered a status with {reply:?}")));
    };
    Ok(*status)
}

fn seen(startable: &[Startable], loaded: Result<Models, Fault>, asking: Asking<'_>) -> Result<ModelsSeen, Fault> {
    let models = match loaded {
        Ok(models) => models,
        Err(fault) => return Ok(unanswered(&fault)),
    };
    let asks = startable.iter().any(|one| one.worker.is_some() || one.role == ModelRole::Reader);
    let Status { reader, agents, .. } = if asks { status(asking)? } else { Status::default() };
    Ok(ModelsSeen { models, reader, agents })
}

pub(crate) fn prove(trial: &ModelTrial<'_>, console: &mut Console<'_>, asking: Asking<'_>) -> Result<Proof, Fault> {
    let mut proof = Proof::default();
    if trial.startable.is_empty() {
        return Ok(proof);
    }
    let began = trial.clock.now();
    let loaded = watched(console.look(), trial.clock, trial.usual(), || asking(&Call::Load(MODEL_LOADING)))
        .map_err(unwritten)?;
    let took = trial.clock.now().since(began);
    let ModelsSeen { models, reader, agents } = seen(trial.startable, loaded.and_then(answered), asking)?;
    for one in trial.startable {
        let status = match one.role {
            ModelRole::Encoder => &models.model,
            ModelRole::Ranker => &models.ranker,
            ModelRole::Reader => &reader,
        };
        let started = ModelStarted { status, agents: &agents, took, route: trial.route };
        if !told(one, &started, console)? {
            proof.unstarted.push(one.package.clone());
        }
        proof.slowed = proof.slowed.or_else(|| started.slowed(one.role).map(|_| PROCESSOR_WORD.to_owned()));
    }
    Ok(proof)
}
