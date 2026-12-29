use std::time::Duration;

use sift_core::time::{Clock, millis, spanned};
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::models::MODEL_LOADING;
use sift_engine::reply::{AgentStatus, ModelStatus, Models, PROCESSOR_WORD, Reply};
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
const AWAITS_ROOM: &str = "it waits for memory and is loaded once enough is free";

#[derive(Default)]
pub(crate) struct Proof {
    pub(crate) unstarted: Vec<String>,
    pub(crate) slowed: Option<String>,
}

pub(crate) struct Startable {
    pub(crate) kind: Purpose,
    pub(crate) package: String,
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

    fn slowed(&self) -> Option<&str> {
        let ModelStatus::Ready { device, note } = self.status else { return None };
        (self.route != ModelRoute::Cpu && device == PROCESSOR_WORD).then(|| note.as_deref().unwrap_or_default())
    }
}

fn told(one: &Startable, started: &ModelStarted<'_>, console: &mut Console<'_>) -> Result<bool, Fault> {
    let package = one.package.as_str();
    let device = if let ModelStatus::Ready { device, .. } = started.status { Some(device.as_str()) } else { None };
    let failed = refused(one, started).or_else(|| hindrance(started.status));
    let waits =
        if let ModelStatus::Waiting(why) = started.status { Some(format!("{AWAITS_ROOM} ({why})")) } else { None };
    let (state, hindrance) = match (awaited(one, started).or(waits), failed) {
        (Some(why), _) => (SetupState::Awaited, Some(why)),
        (None, Some(why)) => (SetupState::Failed, Some(why)),
        (None, None) => (SetupState::Done, None),
    };
    let slowed = started.slowed().filter(|why| !why.is_empty());
    let (elapsed_ms, why) = (Some(millis(started.took)), hindrance.as_deref().or(slowed));
    console.tell(&SetupStep::Start { package, device, state, elapsed_ms, why })?;
    Ok(state != SetupState::Failed)
}

fn agents(asking: Asking<'_>) -> Result<Vec<AgentStatus>, Fault> {
    let reply = asking(&Call::Status)?;
    let Reply::Status(status) = reply else {
        return Err(Fault::Failed(format!("the engine answered a status with {reply:?}")));
    };
    Ok(status.agents)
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
    let loaded = loaded.and_then(answered);
    let far = trial.startable.iter().any(|one| one.worker.is_some());
    let agents = if far && loaded.is_ok() { agents(asking)? } else { Vec::new() };
    let models = loaded.unwrap_or_else(|fault| unanswered(&fault));
    for one in trial.startable {
        let status = match one.kind {
            Purpose::Embedding => &models.model,
            Purpose::Ranking => &models.ranker,
        };
        let started = ModelStarted { status, agents: &agents, took, route: trial.route };
        if !told(one, &started, console)? {
            proof.unstarted.push(one.package.clone());
        }
        proof.slowed = proof.slowed.or_else(|| started.slowed().map(|_| PROCESSOR_WORD.to_owned()));
    }
    Ok(proof)
}
