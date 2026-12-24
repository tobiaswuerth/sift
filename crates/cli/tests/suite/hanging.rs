use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Stdio};

use serde_json::{Value, json};
use sift_sched::pool::alongside;
use sift_testkit::stuck::stuck_on;
use sift_testkit::wire::request;

use crate::meaning::modelled;
use crate::rig::{Tested, at, command, json, sift, text, waited};

const PARTED: &str = "sift-model: the caller is gone and the model did not come to an end within 1 s: the program ends \
                      without it";

const SEARCHES: usize = 12;

struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

#[test]
fn a_model_worker_whose_call_never_ends_is_gone_soon_after_its_engine_was_killed_however_many_searches_wait() -> Tested
{
    let (kit, model) = modelled()?;
    let stuck = stuck_on(Path::new(&model), "quartz")?;
    json(&sift(&kit.home, &["model", &text(&stuck)])?)?;
    let mut serving = command(Some(&kit.home), &["serve", "--deadline", "300"]);
    let mut engine = Killed(serving.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?);
    let mut log = engine.0.stderr.take().ok_or("a log")?;
    waited(|| kit.home.join("door.json").is_file());
    let synced = json(&sift(&kit.home, &["sync"])?)?;
    assert_eq!(at(&synced, "/synced/0/fault"), json!(null), "{synced}");
    assert_eq!(at(&synced, "/synced/0/encoded"), at(&synced, "/synced/0/passages"));
    let door: Value = serde_json::from_slice(&fs::read(kit.home.join("door.json"))?)?;
    let (address, token) = (at(&door, "/address"), at(&door, "/token"));
    let search = || request(address.as_str()?, "/v1/search", token.as_str(), "{\"query\": \"quartz\"}").ok();
    for searched in alongside("sift-search", vec![search; SEARCHES], |_refused| ()).jobs {
        let answer: Value = serde_json::from_slice(&searched?.ok_or("an answer")?.body)?;
        assert!(at(&answer, "/partial").as_str().is_some_and(|lacks| lacks.contains("meaning")), "{answer}");
    }
    drop(engine);
    let mut told = String::new();
    log.read_to_string(&mut told)?;
    assert!(told.lines().any(|line| line == PARTED), "{told}");
    fs::remove_file(kit.home.join("door.json"))?;
    Ok(())
}
