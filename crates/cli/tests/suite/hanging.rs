use std::fs;
use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Arc;

use serde_json::{Value, json};
use sift_core::hash::ContentHash;
use sift_core::time::Clock;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::calls::{CallHead, CallWork, ModelCall};
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelKind, VERSION};
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::lock::Lock;
use sift_testkit::encoder::{FAKE_WIDTH, Fake, Manner};
use sift_testkit::reader::PageLot;
use sift_testkit::reading_models::lay_stubs;
use sift_testkit::scan::{half_black, one_by_one};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::{Serving as AgentElsewhere, has_ended};

use crate::meaning::modelled;
use crate::rig::{
    Sandbox, Tested, at, command, end_agent, json, led, let_leave, quiet, sandbox, set_package, sift, text, waited,
};

pub(crate) const TOKEN: &str = "tok";

pub(crate) struct Killed(pub(crate) Child);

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

pub(crate) struct Serving {
    engine: Killed,
    home: PathBuf,
    _door: DoorFile,
    _held: Lock,
}

impl Drop for Serving {
    fn drop(&mut self) {
        let_leave(&mut self.engine.0, &self.home);
    }
}

pub(crate) fn door_of(agent: &AgentElsewhere) -> String {
    format!("{}\n{TOKEN}\n", agent.address)
}

fn agent_at(kit: &Sandbox, door: &str) -> Result<PathBuf, std::io::Error> {
    let folder = kit.root.join("agent-of-the-test");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("agent.door"), door)?;
    Ok(folder)
}

impl Serving {
    pub(crate) fn begin(kit: &Sandbox, agent: &AgentElsewhere) -> Result<Self, Box<dyn std::error::Error>> {
        Self::at(kit, &door_of(agent))
    }

    pub(crate) fn at(kit: &Sandbox, door: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let opened = kit.home.join("door.json");
        let mut serving = command(Some(&kit.home), &["serve"]);
        let folder = agent_at(kit, door)?;
        let held = Lock::hold(&folder)?;
        serving.env("SIFT4_AGENT", &folder);
        let engine = Killed(serving.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?);
        waited(|| opened.is_file());
        let written = DoorFile(folder.join("agent.door"));
        Ok(Self { engine, home: kit.home.clone(), _door: written, _held: held })
    }
}

fn add_a_scan(kit: &Sandbox) -> Tested {
    let scans = kit.root.join("scans");
    fs::create_dir_all(&scans)?;
    fs::write(scans.join("half.bmp"), half_black()?)?;
    json(&sift(&kit.home, &["add", "scans", &text(&scans)])?)?;
    Ok(())
}

pub(crate) fn files() -> Disk {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    Disk::from(clock)
}

fn reading(kit: &Sandbox, agent: &AgentElsewhere) -> Result<Serving, Box<dyn std::error::Error>> {
    let serving = Serving::begin(kit, agent)?;
    let _syncing = syncing(&kit.home)?;
    waited(|| {
        let status = sift(&kit.home, &["status"]).ok().and_then(|output| json(&output).ok());
        status.is_some_and(|status| at(&status, "/collections/0/syncing") == json!("reading pages"))
    });
    Ok(serving)
}

pub(crate) fn assert_stopped_with(kit: &Sandbox, mut serving: Serving, note: impl Fn(&str) -> String) -> Tested {
    let stopping = sift(&kit.home, &["stop"])?;
    assert_eq!(json(&stopping)?, json!({ "stopping": true, "note": note("sift") }));
    assert_eq!(stopping.status.code(), Some(0));
    let mut told = String::new();
    serving.engine.0.stdout.take().ok_or("the output")?.read_to_string(&mut told)?;
    assert_eq!(
        serde_json::from_str::<Value>(&told)?,
        json!({ "stopped": text(&kit.home), "note": note(&led(&kit.home)) })
    );
    assert_eq!(serving.engine.0.wait()?.code(), Some(0));
    Ok(())
}

#[test]
fn a_stop_that_cuts_off_a_page_says_so_and_ends_serve_with_success_and_names_the_sync_that_goes_on() -> Tested {
    let kit = sandbox()?;
    add_a_scan(&kit)?;
    let folder = kit.root.join("reader");
    lay_stubs(&files(), &folder, "one")?;
    set_package(&kit.home, "reader", &text(&folder))?;
    let fake = Arc::new(one_by_one());
    fake.stranger(PageLot::Silent);
    let mut script = WorkerScript::new(Fake::new("m"));
    script.reader = Some(fake);
    let agent = AgentElsewhere::local(TOKEN, script)?;
    let note = |invoked: &str| format!("pages were still being read: `{invoked} sync` goes on with them");
    assert_stopped_with(&kit, reading(&kit, &agent)?, note)
}

pub(crate) fn syncing(home: &Path) -> Result<Killed, std::io::Error> {
    let mut sync = command(Some(home), &["sync"]);
    Ok(Killed(sync.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?))
}

fn interrupted_sync(kit: &Sandbox, agent: &AgentElsewhere) -> Tested {
    let mut syncing = syncing(&kit.home)?;
    waited(|| !agent.asked().is_empty());
    assert_eq!(syncing.0.try_wait()?, None, "a sync returns once all of it is done");
    syncing.0.kill()?;
    syncing.0.wait()?;
    Ok(())
}

pub(crate) fn paused(kit: &Sandbox, model: &str) -> Result<AgentElsewhere, Box<dyn std::error::Error>> {
    let recipe = Path::new(model).join("package.json");
    let widened = format!("\"width\":{FAKE_WIDTH},");
    fs::write(&recipe, fs::read_to_string(&recipe)?.replace("\"width\":16,", &widened))?;
    set_package(&kit.home, "model", model)?;
    let silent = Fake::with("silent", Manner { pausing_at: Some(0), ..Manner::default() });
    Ok(AgentElsewhere::local(TOKEN, WorkerScript::new(silent))?)
}

#[test]
fn a_sync_whose_command_is_interrupted_goes_on_in_the_engine_and_a_status_shows_it_until_it_is_done() -> Tested {
    let (kit, model) = modelled()?;
    let agent = paused(&kit, &model)?;
    let _serving = Serving::begin(&kit, &agent)?;
    interrupted_sync(&kit, &agent)?;
    let seen = || -> Result<Value, Box<dyn std::error::Error>> {
        Ok(at(&json(&sift(&kit.home, &["status"])?)?, "/collections/0"))
    };
    let shown = seen()?;
    assert_eq!((at(&shown, "/syncing"), at(&shown, "/encoded")), (json!("encoding"), json!(0)), "{shown}");
    agent.resume();
    waited(|| seen().is_ok_and(|now| at(&now, "/syncing") == Value::Null));
    let done = seen()?;
    assert_eq!(
        (at(&done, "/encoded"), at(&done, "/last_sync/state")),
        (at(&done, "/passages"), json!("done")),
        "{done}"
    );
    Ok(quiet(&kit.home)?)
}

#[test]
fn a_stop_that_cuts_off_a_sync_says_so_and_ends_serve_with_success_and_names_the_sync_that_finishes_it() -> Tested {
    let (kit, model) = modelled()?;
    set_package(&kit.home, "model", &model)?;
    let silent = Fake::with("silent", Manner { pausing_at: Some(0), ..Manner::default() });
    let agent = AgentElsewhere::local(TOKEN, WorkerScript::new(silent))?;
    let serving = Serving::begin(&kit, &agent)?;
    interrupted_sync(&kit, &agent)?;
    let note = |invoked: &str| format!("a sync of `notes` was still running: `{invoked} sync` finishes it");
    assert_stopped_with(&kit, serving, note)?;
    agent.resume();
    Ok(())
}

fn calling(agent: &AgentElsewhere, package: ContentHash) -> std::io::Result<TcpStream> {
    let mut engine = TcpStream::connect(&agent.address)?;
    let package = PackageAt { hash: package, kind: ModelKind::Embedding, folder: "model".to_owned() };
    let call = ModelCall {
        head: CallHead { id: 1, model: 1, search: false },
        work: CallWork::Encode { rows: vec![vec![1, 2]] },
    };
    for ask in [
        EngineAsk::Join { version: VERSION, token: TOKEN.to_owned(), engine: "by hand".to_owned() },
        EngineAsk::Uses { model: 1, package, beside: None },
        EngineAsk::Call(call),
    ] {
        send(&mut engine, &ask)?;
    }
    waited(|| !agent.asked().is_empty());
    Ok(engine)
}

#[test]
fn an_agent_that_is_ended_with_a_call_in_hand_says_which_model_it_held_where_and_that_the_call_was_cut_off() -> Tested {
    let kit = sandbox()?;
    let silent = Fake::with("silent", Manner { pausing_at: Some(0), ..Manner::default() });
    let agent = AgentElsewhere::local(TOKEN, WorkerScript::new(silent))?;
    let folder = agent_at(&kit, &door_of(&agent))?;
    let held = Lock::hold(&folder)?;
    let package = ContentHash::of(b"a model");
    let _engine = calling(&agent, package)?;
    let ending = std::thread::spawn(move || end_agent(&folder).map_err(|error| error.to_string()));
    waited(|| has_ended(&agent));
    drop(held);
    let output = ending.join().map_err(|_panicked| "the end panicked")??;
    agent.resume();
    let said = format!(
        "the agent ended: it held the model {package} on the processor; 2 engines were joined and a call was cut off"
    );
    assert_eq!((String::from_utf8_lossy(&output.stdout).trim(), output.status.code()), (said.as_str(), Some(0)));
    Ok(())
}

#[test]
fn an_agent_that_ends_without_a_word_is_told_only_as_ended() -> Tested {
    let kit = sandbox()?;
    let folder = kit.root.join("agent-of-the-test");
    fs::create_dir_all(&folder)?;
    let held = Lock::hold(&folder)?;
    let mute = TcpListener::bind("127.0.0.1:0")?;
    fs::write(folder.join("agent.door"), format!("{}\n{TOKEN}\n", mute.local_addr()?))?;
    let leaving = std::thread::spawn(move || -> std::io::Result<Option<EngineAsk>> {
        let (mut stream, _) = mute.accept()?;
        let asked = receive::<EngineAsk>(&mut stream)?;
        drop(held);
        Ok(asked)
    });
    let output = end_agent(&folder)?;
    assert_eq!((String::from_utf8_lossy(&output.stdout).trim(), output.status.code()), ("the agent ended", Some(0)));
    let asked = leaving.join().map_err(|_panicked| "the mute agent panicked")??;
    assert_eq!(asked, Some(EngineAsk::Close { token: TOKEN.to_owned() }));
    Ok(())
}
