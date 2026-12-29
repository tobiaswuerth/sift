use sift_core::hash::ContentHash;
use sift_encode::{Absence, AgentState, WorkerFault, absence_told};
use sift_proto::agent::{HostingStands, HostingTold};

use crate::reply::{AgentStatus, DeviceMemory, DeviceStatus, HostedState, ModelHosted, ModelStatus, device_word};

pub(crate) const OWN_AGENT: &str = "this machine";

fn hosted(told: &HostingTold) -> ModelHosted {
    let state = match told.stands {
        HostingStands::Out | HostingStands::Awaited => HostedState::Out,
        HostingStands::Loading | HostingStands::Fetching => HostedState::Loading,
        HostingStands::In => HostedState::Loaded,
        HostingStands::Leaving => HostedState::Leaving,
    };
    ModelHosted { package: told.package.to_string(), state, rows: told.size, bytes: told.bytes, why: told.why.clone() }
}

fn hosting_status(told: &HostingTold) -> ModelStatus {
    match told.stands {
        HostingStands::In => {
            let note = Some(told.why.clone()).filter(|why| !why.is_empty());
            ModelStatus::Ready { device: device_word(told.card), note }
        }
        HostingStands::Loading | HostingStands::Fetching => ModelStatus::Loading,
        HostingStands::Awaited => ModelStatus::Waiting(told.why.clone()),
        HostingStands::Out if !told.why.is_empty() => ModelStatus::Failed(told.why.clone()),
        HostingStands::Out | HostingStands::Leaving => ModelStatus::Unloaded,
    }
}

const fn rank(status: &ModelStatus) -> u8 {
    match status {
        ModelStatus::Ready { .. } => 5,
        ModelStatus::Loading => 4,
        ModelStatus::Waiting(_) => 3,
        ModelStatus::Unloaded => 2,
        ModelStatus::Unanswered(_) => 1,
        ModelStatus::Failed(_) | ModelStatus::Unset => 0,
    }
}

fn better(best: ModelStatus, next: ModelStatus) -> ModelStatus {
    match (&best, &next) {
        (ModelStatus::Failed(one), ModelStatus::Failed(other)) => ModelStatus::Failed(format!("{one}; {other}")),
        (ModelStatus::Unanswered(one), ModelStatus::Unanswered(other) | ModelStatus::Failed(other))
        | (ModelStatus::Failed(one), ModelStatus::Unanswered(other)) => {
            ModelStatus::Unanswered(format!("{one}; {other}"))
        }
        _ if rank(&next) > rank(&best) => next,
        _ => best,
    }
}

fn agent_named(name: &str, status: ModelStatus) -> ModelStatus {
    match status {
        ModelStatus::Failed(why) => ModelStatus::Failed(format!("{name}: {why}")),
        ModelStatus::Unanswered(why) => ModelStatus::Unanswered(format!("{name}: {why}")),
        ModelStatus::Waiting(why) => ModelStatus::Waiting(format!("{name}: {why}")),
        ModelStatus::Unset | ModelStatus::Unloaded | ModelStatus::Loading | ModelStatus::Ready { .. } => status,
    }
}

fn placed_at(name: &str, status: ModelStatus) -> ModelStatus {
    match status {
        ModelStatus::Ready { device, note } if name != OWN_AGENT => {
            ModelStatus::Ready { device: format!("{device} at {name}"), note }
        }
        ModelStatus::Unset
        | ModelStatus::Unloaded
        | ModelStatus::Loading
        | ModelStatus::Waiting(_)
        | ModelStatus::Ready { .. }
        | ModelStatus::Unanswered(_)
        | ModelStatus::Failed(_) => status,
    }
}

fn silence(state: &AgentState) -> Option<String> {
    let fault = state.state.as_ref().err()?;
    absence_told(&state.name, fault, state.absence?)
}

fn agent_statuses(state: &AgentState, hash: ContentHash) -> Vec<ModelStatus> {
    match &state.state {
        Ok(machine) => {
            let own = machine.hostings.iter().filter(|hosting| hosting.package == hash);
            let told: Vec<ModelStatus> = own.map(hosting_status).collect();
            if told.is_empty() { vec![ModelStatus::Unloaded] } else { told }
        }
        Err(fault) => vec![ModelStatus::Unanswered(silence(state).unwrap_or_else(|| fault.to_string()))],
    }
}

pub(crate) fn told_status(states: &[AgentState], hash: ContentHash) -> ModelStatus {
    let alone = states.len() < 2;
    let (silent, others): (Vec<&AgentState>, Vec<&AgentState>) =
        states.iter().partition(|state| silence(state).is_some());
    let told = silent.into_iter().chain(others).flat_map(|state| {
        let bare = alone || silence(state).is_some();
        let own = agent_statuses(state, hash).into_iter();
        let placed = own.map(|status| placed_at(&state.name, status));
        placed.map(move |status| if bare { status } else { agent_named(&state.name, status) })
    });
    told.reduce(better).unwrap_or(ModelStatus::Unloaded)
}

pub(crate) fn unloaded_beside(agents: &[AgentState], model: ModelStatus) -> ModelStatus {
    let silent = agents.iter().find_map(silence).filter(|_| model == ModelStatus::Unloaded);
    silent.map_or(model, ModelStatus::Unanswered)
}

pub(crate) fn agent_shown(state: AgentState) -> AgentStatus {
    let AgentState { name, state, absence } = state;
    let machine = match state {
        Ok(machine) => machine,
        Err(fault) => {
            return AgentStatus {
                agent: name,
                refused: absence == Some(Absence::Settled) && matches!(fault, WorkerFault::Refused(_)),
                put_off: absence == Some(Absence::PutOff),
                fault: Some(fault.to_string()),
                devices: Vec::new(),
                unplaced: Vec::new(),
            };
        }
    };
    let placed = |hosting: &&HostingTold| {
        !matches!(hosting.stands, HostingStands::Out | HostingStands::Fetching | HostingStands::Awaited)
    };
    let on = |card: Option<u32>| machine.hostings.iter().filter(placed).filter(move |hosting| hosting.card == card);
    let devices = machine.devices.iter().map(|device| DeviceStatus {
        device: device_word(device.card),
        name: device.name.clone(),
        memory: device.card.map(|_| DeviceMemory { total: device.total, free: device.free }),
        models: on(device.card).map(hosted).collect(),
    });
    let unplaced = machine.hostings.iter().filter(|hosting| !placed(hosting)).map(hosted);
    AgentStatus {
        agent: name,
        fault: None,
        refused: false,
        put_off: false,
        devices: devices.collect(),
        unplaced: unplaced.collect(),
    }
}
