use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};

use serde_json::json;
use sift_testkit::clock::until;

use crate::meaning::modelled;
use crate::rig::{Tested, at, command, json as json_of, let_leave, quiet, set_package, sift};

const IDLE: &str = "2";

struct Serving(Child, PathBuf);

impl Drop for Serving {
    fn drop(&mut self) {
        let_leave(&mut self.0, &self.1);
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

fn serving(home: &Path) -> Result<Serving, std::io::Error> {
    let mut engine = command(Some(home), &["serve", "--idle", IDLE]);
    let engine = engine.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    until(|| home.join("door.json").is_file());
    Ok(Serving(engine, home.to_owned()))
}

#[test]
fn an_engine_that_serves_lets_go_of_a_model_that_no_search_asked_for_once_its_work_is_done() -> Tested {
    let (kit, model) = modelled()?;
    set_package(&kit.home, "model", &model)?;
    let _serving = serving(&kit.home)?;
    let door = || fs::read_to_string(kit.home.join("door.json"));
    let served = door()?;
    let synced = json_of(&sift(&kit.home, &["sync"])?)?;
    assert_eq!(at(&synced, "/synced/0/encoded"), at(&synced, "/synced/0/passages"));
    let status = || sift(&kit.home, &["status"]).ok().and_then(|output| json_of(&output).ok());
    until(|| status().is_some_and(|status| at(&status, "/model") == json!("not loaded")));
    assert_eq!(door()?, served, "one engine served from the sync on");
    Ok(quiet(&kit.home)?)
}
