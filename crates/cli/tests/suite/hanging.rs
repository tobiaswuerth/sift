use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Stdio};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use sift_core::time::{Clock, Deadline};
use sift_model::package::{Package, Trust};
use sift_model::reading_folder::ReadingFolder;
use sift_model::unfit::Unfit;
use sift_sched::pool::alongside;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::far_reader::listening;
use sift_testkit::reader::{PageLot, become_folder};
use sift_testkit::reading_models::{lay_stubs, pack_both};
use sift_testkit::scan::{half_black, one_by_one};
use sift_testkit::stuck::{stuck_on, stuck_on_black};
use sift_testkit::tiny::{TinyModel, packaged};
use sift_testkit::vouched::papers_in;
use sift_testkit::wire::request;
use sift_testkit::worker::Serving as EncodingElsewhere;

use crate::meaning::modelled;
use crate::rig::{
    Sandbox, Tested, at, command, configure_runtime, hits, json, led, sandbox, sift, text, waited, worker,
};

const PARTED: &str = "sift-model: the caller is gone and the model did not come to an end within 1 s: the program ends \
                      without it";

const TOKEN: &str = "tok";
const SEARCHES: usize = 12;
const NAMING: Duration = Duration::from_mins(1);

struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

struct Serving {
    door: PathBuf,
    engine: Killed,
    log: ChildStderr,
}

impl Serving {
    fn begin(home: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let door = home.join("door.json");
        let mut serving = command(Some(home), &["serve", "--deadline", "300"]);
        let mut engine = Killed(serving.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?);
        let log = engine.0.stderr.take().ok_or("a log")?;
        waited(|| door.is_file());
        Ok(Self { door, engine, log })
    }

    fn search(&self, query: &str) -> Result<Value, Box<dyn std::error::Error>> {
        let door: Value = serde_json::from_slice(&fs::read(&self.door)?)?;
        let (address, token) = (at(&door, "/address"), at(&door, "/token"));
        let address = address.as_str().ok_or("an address")?;
        let answer = request(address, "/v1/search", token.as_str(), &json!({ "query": query }).to_string())?;
        Ok(serde_json::from_slice(&answer.body)?)
    }

    fn assert_worker_ends_after_the_kill(self) -> Tested {
        let Self { door, engine, mut log } = self;
        drop(engine);
        let mut told = String::new();
        log.read_to_string(&mut told)?;
        assert!(told.lines().any(|line| line == PARTED), "{told}");
        Ok(fs::remove_file(door)?)
    }
}

#[test]
fn a_model_worker_whose_call_never_ends_is_gone_soon_after_its_engine_was_killed_however_many_searches_wait() -> Tested
{
    let (kit, model) = modelled()?;
    let stuck = stuck_on(Path::new(&model), "quartz")?;
    json(&sift(&kit.home, &["model", &text(&stuck)])?)?;
    let serving = Serving::begin(&kit.home)?;
    let synced = json(&sift(&kit.home, &["sync"])?)?;
    assert_eq!(at(&synced, "/synced/0/fault"), json!(null), "{synced}");
    assert_eq!(at(&synced, "/synced/0/encoded"), at(&synced, "/synced/0/passages"));
    let search = || serving.search("quartz").ok();
    for searched in alongside("sift-search", vec![search; SEARCHES], |_refused| ()).jobs {
        let answer = searched?.ok_or("an answer")?;
        assert!(at(&answer, "/partial").as_str().is_some_and(|lacks| lacks.contains("meaning")), "{answer}");
    }
    serving.assert_worker_ends_after_the_kill()
}

#[test]
fn a_ranking_worker_whose_call_never_ends_is_gone_soon_after_its_engine_was_killed() -> Tested {
    worker()?;
    let kit = sandbox()?;
    configure_runtime(&kit.home)?;
    json(&sift(&kit.home, &["add", "notes", &text(&kit.notes)])?)?;
    json(&sift(&kit.home, &["ranker", &text(&stuck_on(&packaged(&kit.root, TinyModel::Ranker)?, "quartz")?)])?)?;
    let serving = Serving::begin(&kit.home)?;
    json(&sift(&kit.home, &["sync"])?)?;
    waited(|| serving.search("basalt").is_ok_and(|found| at(&found, "/partial") == json!(null)));
    let found = serving.search("basalt quartz")?;
    assert_eq!(hits(&found).len(), 1, "{found}");
    assert!(at(&found, "/partial").as_str().is_some_and(|lacks| lacks.contains("rank")), "{found}");
    serving.assert_worker_ends_after_the_kill()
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

fn opened(folder: &Path) -> Result<ReadingFolder, Unfit> {
    ReadingFolder::open(&files(), folder, Trust::Contents, Deadline::within(&SystemClock::default(), NAMING))
}

fn with_a_page_that_never_ends() -> Result<Sandbox, Box<dyn std::error::Error>> {
    worker()?;
    let kit = sandbox()?;
    configure_runtime(&kit.home)?;
    add_a_scan(&kit)?;
    let folder = kit.root.join("reader");
    pack_both(&folder)?;
    stuck_on_black(opened(&folder)?.layout())?;
    json(&sift(&kit.home, &["reader", &text(&folder)])?)?;
    Ok(kit)
}

fn set_elsewhere(kit: &Sandbox, kind: &str, model: &str, address: &str) -> Tested {
    let (worker, certificate) = (format!("{TOKEN}@{address}"), text(&papers_in(&kit.root)?.certificate));
    json(&sift(&kit.home, &[kind, model, "--worker", &worker, "--certificate", &certificate])?)?;
    Ok(())
}

fn reading(kit: &Sandbox) -> Result<Serving, Box<dyn std::error::Error>> {
    let serving = Serving::begin(&kit.home)?;
    json(&sift(&kit.home, &["sync"])?)?;
    waited(|| {
        let status = sift(&kit.home, &["status"]).ok().and_then(|output| json(&output).ok());
        status.is_some_and(|status| at(&status, "/collections/0/pages/at_work") == json!(1))
    });
    Ok(serving)
}

#[test]
fn a_reading_worker_whose_page_never_ends_is_gone_soon_after_its_engine_was_killed() -> Tested {
    let kit = with_a_page_that_never_ends()?;
    reading(&kit)?.assert_worker_ends_after_the_kill()
}

fn assert_stopped_with(kit: &Sandbox, serving: Serving, note: &str) -> Tested {
    let Serving { mut engine, log: _log, .. } = serving;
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
    let fake = Arc::new(one_by_one());
    become_folder(&fake, &opened(&folder)?);
    fake.stranger(PageLot::Silent);
    let elsewhere = listening(&fake, TOKEN)?;
    set_elsewhere(&kit, "reader", &text(&folder), &elsewhere.address)?;
    let note = format!("pages were still being read: `{} sync` goes on with them", led(&kit.home));
    assert_stopped_with(&kit, reading(&kit)?, &note)
}

#[test]
fn a_stop_that_cuts_off_a_sync_ends_serve_with_success_and_names_the_sync_that_finishes_it() -> Tested {
    let (kit, model) = modelled()?;
    let deadline = Deadline::within(&SystemClock::default(), NAMING);
    let name = Package::open(&files(), Path::new(&model), Trust::Contents, deadline)?.name();
    let silent = Fake::with("silent", Manner { pausing_at: Some(0), ..Manner::default() });
    let elsewhere = EncodingElsewhere::with(name, TOKEN, silent)?;
    set_elsewhere(&kit, "model", &model, &elsewhere.address)?;
    let serving = Serving::begin(&kit.home)?;
    json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    waited(|| !elsewhere.asked().is_empty());
    let note = format!("a sync was still running: `{} sync` finishes it", led(&kit.home));
    assert_stopped_with(&kit, serving, &note)?;
    elsewhere.resume();
    Ok(())
}
