use sift_engine::reply::{AgentStatus, DeviceMemory, DeviceStatus, HostedState, ModelHosted};

use crate::wire::bodies::{AgentBody, DeviceBody, HostedBody};

struct StateWord {
    state: HostedState,
    word: &'static str,
}

const HOSTED_STATES: [StateWord; 4] = [
    StateWord { state: HostedState::Out, word: "out" },
    StateWord { state: HostedState::Loading, word: "loading" },
    StateWord { state: HostedState::Loaded, word: "loaded" },
    StateWord { state: HostedState::Leaving, word: "leaving" },
];

fn hosted_body(hosted: &ModelHosted) -> HostedBody {
    let said = HOSTED_STATES.iter().find(|known| known.state == hosted.state).map_or("", |known| known.word);
    HostedBody {
        model: hosted.package.clone(),
        state: said.to_owned(),
        rows: hosted.rows,
        bytes: hosted.bytes,
        why: hosted.why.clone(),
    }
}

fn hosted(body: HostedBody) -> ModelHosted {
    let known = HOSTED_STATES.iter().find(|known| known.word == body.state);
    let state = known.map_or(HostedState::Out, |known| known.state);
    ModelHosted { package: body.model, state, rows: body.rows, bytes: body.bytes, why: body.why }
}

fn device_body(device: &DeviceStatus) -> DeviceBody {
    DeviceBody {
        device: device.device.clone(),
        name: device.name.clone(),
        memory_bytes: device.memory.map(|memory| memory.total),
        free_bytes: device.memory.map(|memory| memory.free),
        models: device.models.iter().map(hosted_body).collect(),
    }
}

fn device(body: DeviceBody) -> DeviceStatus {
    DeviceStatus {
        memory: body.memory_bytes.zip(body.free_bytes).map(|(total, free)| DeviceMemory { total, free }),
        device: body.device,
        name: body.name,
        models: body.models.into_iter().map(hosted).collect(),
    }
}

pub(crate) fn agent_body(agent: &AgentStatus) -> AgentBody {
    AgentBody {
        agent: agent.agent.clone(),
        fault: agent.fault.clone(),
        refused: agent.refused,
        put_off: agent.put_off,
        devices: agent.devices.iter().map(device_body).collect(),
        unplaced: agent.unplaced.iter().map(hosted_body).collect(),
    }
}

pub(crate) fn agent(body: AgentBody) -> AgentStatus {
    AgentStatus {
        agent: body.agent,
        fault: body.fault,
        refused: body.refused,
        put_off: body.put_off,
        devices: body.devices.into_iter().map(device).collect(),
        unplaced: body.unplaced.into_iter().map(hosted).collect(),
    }
}
