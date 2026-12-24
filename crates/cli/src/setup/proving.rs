use sift_core::time::spanned;
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::model::MODEL_LOADING;
use sift_engine::reply::{ModelStatus, Models, Reply};
use sift_model::formula::Purpose;
use sift_serve::wire::setup::{SetupState, SetupStep};

use crate::setup::console::Console;
use crate::setup::surroundings::Asking;

const STARTING: &str = "Starting the models";
const ONCE: &str = "Once, to see that they run, which may take minutes:";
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

fn told(package: &str, status: &ModelStatus, console: &mut Console<'_>) -> Result<bool, Fault> {
    let device = if let ModelStatus::Ready { device, .. } = status { Some(device.as_str()) } else { None };
    let hindrance = hindrance(status);
    let state = if hindrance.is_none() { SetupState::Done } else { SetupState::Failed };
    console.tell(&SetupStep::Start { package, device, state, why: hindrance.as_deref().or_else(|| status.note()) })?;
    Ok(hindrance.is_none())
}

pub(crate) fn plan(startable: &[Startable], console: &mut Console<'_>) -> Result<(), Fault> {
    let wanted = |package| SetupStep::Start { package, device: None, state: SetupState::Wanted, why: None };
    startable.iter().try_for_each(|one| console.tell(&wanted(&one.package)))
}

pub(crate) fn prove(startable: &[Startable], console: &mut Console<'_>, asking: Asking<'_>) -> Result<Proof, Fault> {
    let mut proof = Proof::default();
    if startable.is_empty() {
        return Ok(proof);
    }
    if console.attended {
        let names: Vec<&str> = startable.iter().map(|one| one.package.as_str()).collect();
        console.title(4, STARTING)?;
        console.say(&format!("  {ONCE} {}", names.join(", ")))?;
    }
    let models = asking(&Call::Load(MODEL_LOADING)).and_then(answered).unwrap_or_else(|fault| unanswered(&fault));
    for Startable { kind, package } in startable {
        let status = match kind {
            Purpose::Embedding => &models.model,
            Purpose::Ranking => &models.ranker,
        };
        if !told(package, status, console)? {
            proof.unstarted.push(package.clone());
        }
        if let ModelStatus::Ready { device, note: Some(_) } = status {
            proof.slowed = Some(device.clone());
        }
    }
    Ok(proof)
}
