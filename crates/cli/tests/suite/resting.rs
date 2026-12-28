use std::fs;
use std::path::Path;
use std::process::Output;

use serde_json::json;
use sift_testkit::clock::until;

use crate::meaning::modelled;
use crate::rig::{Tested, at, command, json as json_of};

const IDLE: &str = "2";

fn sift(home: &Path, arguments: &[&str]) -> Result<Output, std::io::Error> {
    command(Some(home), arguments).env("SIFT4_IDLE_S", IDLE).output()
}

#[test]
fn an_engine_that_serves_lets_go_of_a_model_that_no_search_asked_for_once_its_work_is_done() -> Tested {
    let (kit, model) = modelled()?;
    json_of(&sift(&kit.home, &["model", &model])?)?;
    let synced = json_of(&sift(&kit.home, &["sync", "--wait", "meaning"])?)?;
    assert_eq!(at(&synced, "/synced/0/encoded"), at(&synced, "/synced/0/passages"));
    let door = || fs::read_to_string(kit.home.join("door.json"));
    let served = door()?;
    let status = || sift(&kit.home, &["status"]).ok().and_then(|output| json_of(&output).ok());
    until(|| status().is_some_and(|status| at(&status, "/model") == json!("not loaded")));
    assert_eq!(door()?, served, "one engine served from the sync on");
    Ok(())
}
