use serde_json::{Value, json};
use sift_engine::call::Call;
use sift_engine::reply::{AgentStatus, DeviceMemory, DeviceStatus, HostedState, ModelHosted, Reply, Status};
use sift_serve::wire::printed::shown;

use crate::far::through;
use crate::replies::{assert_round, status};
use crate::rig::Tested;

fn model_hosted(package: &str, state: HostedState, why: &str) -> ModelHosted {
    ModelHosted { package: package.to_owned(), state, rows: 8, bytes: 4_096, why: why.to_owned() }
}

fn agents_of_every_kind() -> Vec<AgentStatus> {
    let card = DeviceStatus {
        device: "GPU 0".to_owned(),
        name: "an invented card".to_owned(),
        memory: Some(DeviceMemory { total: 100, free: Some(40) }),
        models: vec![
            model_hosted("alder", HostedState::Loading, "work waits for it"),
            model_hosted("birch", HostedState::Loaded, ""),
            model_hosted("cedar", HostedState::Leaving, "room is wanted"),
        ],
    };
    let processor = DeviceStatus {
        device: "the processor".to_owned(),
        name: "an invented processor".to_owned(),
        memory: None,
        models: Vec::new(),
    };
    let here = AgentStatus {
        agent: "this machine".to_owned(),
        fault: None,
        refused: false,
        put_off: false,
        devices: vec![card, processor],
        unplaced: vec![model_hosted("elm", HostedState::Out, "no device has room")],
    };
    let far = AgentStatus {
        agent: "gpu.example:7463".to_owned(),
        fault: Some("nothing answers at gpu.example:7463".to_owned()),
        refused: false,
        put_off: false,
        devices: Vec::new(),
        unplaced: Vec::new(),
    };
    let refusing = AgentStatus {
        agent: "other.example:7463".to_owned(),
        fault: Some("the token is wrong".to_owned()),
        refused: true,
        put_off: false,
        devices: Vec::new(),
        unplaced: Vec::new(),
    };
    let full = AgentStatus {
        agent: "full.example:7463".to_owned(),
        fault: Some("the agent serves as many engines as it can".to_owned()),
        refused: false,
        put_off: true,
        devices: Vec::new(),
        unplaced: Vec::new(),
    };
    vec![here, far, refusing, full]
}

fn printed(agents: Vec<AgentStatus>) -> Result<Value, serde_json::Error> {
    serde_json::from_str(&shown(&Reply::Status(Box::new(Status { agents, ..status() }))))
}

fn hosted_line(model: &str, state: &str, why: Option<&str>) -> Value {
    let mut line = json!({ "model": model, "state": state, "rows": 8, "bytes": 4096 });
    if let (Some(why), Some(object)) = (why, line.as_object_mut()) {
        object.insert("why".to_owned(), json!(why));
    }
    line
}

#[test]
fn a_status_prints_each_agent_with_its_devices_and_what_each_hosts() -> Tested {
    let here = json!({
        "agent": "this machine",
        "devices": [
            {
                "device": "GPU 0",
                "name": "an invented card",
                "memory_bytes": 100,
                "free_bytes": 40,
                "models": [
                    hosted_line("alder", "loading", Some("work waits for it")),
                    hosted_line("birch", "loaded", None),
                    hosted_line("cedar", "leaving", Some("room is wanted")),
                ],
            },
            { "device": "the processor", "name": "an invented processor", "models": [] },
        ],
        "unplaced": [hosted_line("elm", "out", Some("no device has room"))],
    });
    let far = json!({ "agent": "gpu.example:7463", "fault": "nothing answers at gpu.example:7463", "devices": [] });
    let refusing = json!({
        "agent": "other.example:7463",
        "fault": "the token is wrong",
        "refused": true,
        "devices": [],
    });
    let full = json!({
        "agent": "full.example:7463",
        "fault": "the agent serves as many engines as it can",
        "put_off": true,
        "devices": [],
    });
    assert_eq!(printed(agents_of_every_kind())?.pointer("/agents"), Some(&json!([here, far, refusing, full])));
    assert_eq!(printed(Vec::new())?.pointer("/agents"), None);
    Ok(())
}

#[test]
fn the_agents_of_a_status_survive_the_trip_through_its_json() -> Tested {
    let reply = Reply::Status(Box::new(Status { agents: agents_of_every_kind(), ..status() }));
    assert_round(&Call::Status, &reply)
}

#[test]
fn what_a_newer_or_older_engine_says_of_an_agent_is_read_as_far_as_it_goes() -> Tested {
    let body = r#"{"home": "h", "agents": [{"agent": "a", "devices": [
        {"device": "GPU 1", "memory_bytes": 9, "models": [{"model": "fir", "state": "melting"}]}]}]}"#;
    let Reply::Status(told) = through("/v1/status", 200, body, &Call::Status)?? else {
        return Err("no status".into());
    };
    let strange =
        ModelHosted { package: "fir".to_owned(), state: HostedState::Out, rows: 0, bytes: 0, why: String::new() };
    let device = DeviceStatus {
        device: "GPU 1".to_owned(),
        name: String::new(),
        memory: Some(DeviceMemory { total: 9, free: None }),
        models: vec![strange],
    };
    let agent = AgentStatus {
        agent: "a".to_owned(),
        fault: None,
        refused: false,
        put_off: false,
        devices: vec![device],
        unplaced: Vec::new(),
    };
    assert_eq!(told.agents, [agent]);
    let Reply::Status(silent) = through("/v1/status", 200, r#"{"home": "h"}"#, &Call::Status)?? else {
        return Err("no status".into());
    };
    assert_eq!(silent.agents, []);
    Ok(())
}
