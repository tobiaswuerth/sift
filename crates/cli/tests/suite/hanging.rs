use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::Arc;

use serde_json::{Value, json};
use sift_core::time::Clock;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::lock::Lock;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::reader::PageLot;
use sift_testkit::reading_models::lay_stubs;
use sift_testkit::scan::{half_black, one_by_one};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::Serving as AgentElsewhere;

use crate::meaning::modelled;
use crate::rig::{Sandbox, Tested, at, command, json, led, sandbox, sift, text, waited};

const TOKEN: &str = "tok";

struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

struct DoorFile(PathBuf);

impl Drop for DoorFile {
    fn drop(&mut self) {
        fs::remove_file(&self.0).ok();
    }
}

struct Serving {
    engine: Killed,
    _door: DoorFile,
    _held: Lock,
}

fn agent_here(kit: &Sandbox, agent: &AgentElsewhere) -> Result<PathBuf, std::io::Error> {
    let folder = kit.root.join("agent-of-the-test");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("agent.door"), format!("{}\n{TOKEN}\n", agent.address))?;
    Ok(folder)
}

impl Serving {
    fn begin(kit: &Sandbox, agent: &AgentElsewhere) -> Result<Self, Box<dyn std::error::Error>> {
        let door = kit.home.join("door.json");
        let mut serving = command(Some(&kit.home), &["serve"]);
        let folder = agent_here(kit, agent)?;
        let held = Lock::hold(&folder)?;
        serving.env("SIFT4_AGENT", &folder);
        let engine = Killed(serving.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?);
        waited(|| door.is_file());
        Ok(Self { engine, _door: DoorFile(folder.join("agent.door")), _held: held })
    }
}

fn add_a_scan(kit: &Sandbox) -> Tested {
    let scans = kit.root.join("scans");
    fs::create_dir_all(&scans)?;
    fs::write(scans.join("half.bmp"), half_black()?)?;
    json(&sift(&kit.home, &["add", "scans", &text(&scans)])?)?;
    Ok(())
}

fn files() -> Disk {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    Disk::from(clock)
}

fn reading(kit: &Sandbox, agent: &AgentElsewhere) -> Result<Serving, Box<dyn std::error::Error>> {
    let serving = Serving::begin(kit, agent)?;
    json(&sift(&kit.home, &["sync"])?)?;
    waited(|| {
        let status = sift(&kit.home, &["status"]).ok().and_then(|output| json(&output).ok());
        status.is_some_and(|status| at(&status, "/collections/0/pages/at_work") == json!(1))
    });
    Ok(serving)
}

fn assert_stopped_with(kit: &Sandbox, serving: Serving, note: &str) -> Tested {
    let Serving { mut engine, .. } = serving;
    json(&sift(&kit.home, &["stop"])?)?;
    let mut told = String::new();
    engine.0.stdout.take().ok_or("the output")?.read_to_string(&mut told)?;
    assert_eq!(serde_json::from_str::<Value>(&told)?, json!({ "stopped": text(&kit.home), "note": note }));
    assert_eq!(engine.0.wait()?.code(), Some(0));
    Ok(())
}

#[test]
fn a_stop_that_cuts_off_a_page_ends_serve_with_success_and_names_the_sync_that_goes_on() -> Tested {
    let kit = sandbox()?;
    add_a_scan(&kit)?;
    let folder = kit.root.join("reader");
    lay_stubs(&files(), &folder, "one")?;
    json(&sift(&kit.home, &["reader", &text(&folder)])?)?;
    let fake = Arc::new(one_by_one());
    fake.stranger(PageLot::Silent);
    let mut script = WorkerScript::new(Fake::new("m"));
    script.reader = Some(fake);
    let agent = AgentElsewhere::local(TOKEN, script)?;
    let note = format!("pages were still being read: `{} sync` goes on with them", led(&kit.home));
    assert_stopped_with(&kit, reading(&kit, &agent)?, &note)
}

#[test]
fn a_stop_that_cuts_off_a_sync_ends_serve_with_success_and_names_the_sync_that_finishes_it() -> Tested {
    let (kit, model) = modelled()?;
    json(&sift(&kit.home, &["model", &model])?)?;
    let silent = Fake::with("silent", Manner { pausing_at: Some(0), ..Manner::default() });
    let agent = AgentElsewhere::local(TOKEN, WorkerScript::new(silent))?;
    let serving = Serving::begin(&kit, &agent)?;
    json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    waited(|| !agent.asked().is_empty());
    let note = format!("a sync was still running: `{} sync` finishes it", led(&kit.home));
    assert_stopped_with(&kit, serving, &note)?;
    agent.resume();
    Ok(())
}
