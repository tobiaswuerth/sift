use std::fs;

use serde_json::{Value, json};
use sift_testkit::wire::request;

use crate::hanging::{Serving, paused, syncing};
use crate::meaning::modelled;
use crate::rig::{Tested, at, quiet, set_section, waited};

#[test]
fn a_door_answers_after_the_settings_time_while_the_sync_goes_on_and_the_command_line_waits_on() -> Tested {
    let (kit, model) = modelled()?;
    let agent = paused(&kit, &model)?;
    set_section(&kit.home, "door", "answer_seconds = 1")?;
    let _serving = Serving::begin(&kit, &agent)?;
    let mut command = syncing(&kit.home)?;
    waited(|| !agent.asked().is_empty());
    let door: Value = serde_json::from_slice(&fs::read(kit.home.join("door.json"))?)?;
    let written = |key: &str| door.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let (address, token) = (written("address"), written("token"));
    for _ in 0..2 {
        let answered = request(&address, "/v1/sync", Some(&token), "{}")?;
        let told: Value = serde_json::from_slice(&answered.body)?;
        assert_eq!((answered.status, at(&told, "/synced/0/state")), (200, json!("encoding")), "{told}");
    }
    let waiting = command.0.try_wait()?;
    agent.resume();
    assert_eq!(waiting, None, "the command line waits until all is done");
    assert_eq!(command.0.wait()?.code(), Some(0));
    Ok(quiet(&kit.home)?)
}
