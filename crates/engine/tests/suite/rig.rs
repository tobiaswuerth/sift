use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::{awaited, locked};
use sift_core::time::Clock;
use sift_core::time::Deadline;
use sift_encode::{Reached, WorkerFault};
use sift_engine::call::{Call, Reading, Searched, Syncing, View, Wait};
use sift_engine::changes;
use sift_engine::config::{AgentNamed, Config, ModelChoice, Origin};
use sift_engine::engine::{Engine, Options};
use sift_engine::far::{CallWait, Far};
use sift_engine::home::Home;
use sift_engine::models::OwnAgent;
use sift_engine::reply::{Described, Documents, ModelStatus, Reply, Status, Synced};
use sift_engine::starter::{Starter, threaded};
use sift_model::package::{Package, Trust};
use sift_sched::pool::{Naps, Task};
use sift_search::answer::Answer;
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, until};
use sift_testkit::encoder::FAKE_WIDTH;
use sift_testkit::programs::CONVERT_WORKER;
use sift_testkit::tiny::{TinyModel, packaged};
use sift_testkit::vouched::papers_in;
use sift_testkit::worker::Serving;

pub(crate) const STOPPED_SYNC: &str = "the engine stopped while a sync was running: run `sift sync` again to finish it";

pub(crate) type Tested = Result<(), Box<dyn Error>>;

pub(crate) const PATIENCE: Duration = Duration::from_secs(30);
pub(crate) const NOW: Duration = Duration::from_secs(2_000_000_000);

fn widened(folder: &Path) -> Result<(), Box<dyn Error>> {
    let recipe = folder.join("package.json");
    let written = fs::read_to_string(&recipe)?;
    let wide = written.replace("\"width\":16,", &format!("\"width\":{FAKE_WIDTH},"));
    if wide == written {
        return Err("the tiny model states a width of 16".into());
    }
    Ok(fs::write(recipe, wide)?)
}

pub(crate) struct Rig {
    pub(crate) dir: tempfile::TempDir,
    pub(crate) clock: Arc<Still>,
    pub(crate) home: Home,
    built: Mutex<Option<PathBuf>>,
    plugged: Mutex<Plugged>,
}

#[derive(Default)]
struct Plugged {
    hosted: Option<(OwnAgent, Arc<dyn Clock>)>,
    named: Option<Arc<dyn Clock>>,
}

impl Rig {
    pub(crate) fn new() -> Result<Self, Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let clock = Arc::new(Still::default());
        let shared: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
        let home = Home::new(&dir.path().join("home"), Arc::new(Disk::from(Arc::clone(&shared))), shared);
        Ok(Self { dir, clock, home, built: Mutex::new(None), plugged: Mutex::default() })
    }

    pub(crate) fn folder(&self, name: &str, files: &[(&str, &str)]) -> Result<PathBuf, Box<dyn Error>> {
        let root = self.dir.path().join("data").join(name);
        fs::create_dir_all(&root)?;
        for (path, text) in files {
            let place = root.join(path);
            if let Some(parent) = place.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(place, text)?;
        }
        Ok(root)
    }

    pub(crate) fn add(&self, name: &str, folder: &Path) -> Result<(), Box<dyn Error>> {
        changes::change(&self.home, |config| {
            config.collections.insert(name.to_owned(), Origin::Folder(folder.to_path_buf()));
            Ok(())
        })?;
        Ok(())
    }

    pub(crate) fn configure(&self, change: impl FnOnce(&mut Config)) -> Result<(), Box<dyn Error>> {
        changes::change(&self.home, |config| {
            change(config);
            Ok(())
        })?;
        Ok(())
    }

    pub(crate) fn model(&self) -> Result<ContentHash, Box<dyn Error>> {
        let folder = packaged(self.dir.path(), TinyModel::Qwen3)?;
        *locked(&self.built) = Some(folder.clone());
        self.configure(|config| {
            config.model = ModelChoice::Package(folder.clone());
        })?;
        let name = self.name_of(&folder)?;
        widened(&folder)?;
        Ok(name)
    }

    pub(crate) fn name_of(&self, folder: &Path) -> Result<ContentHash, Box<dyn Error>> {
        let clock: Arc<dyn Clock> = Arc::<Still>::clone(&self.clock);
        let deadline = Deadline::within(clock.as_ref(), PATIENCE);
        Ok(Package::open(&Disk::from(clock), folder, Trust::Contents, deadline)?.name())
    }

    pub(crate) fn serve(&self, written: &str) -> Result<(), Box<dyn Error>> {
        if locked(&self.built).is_none() {
            let _hash = self.model()?;
        }
        let folder = locked(&self.built).clone().ok_or("a model package was built first")?;
        let (agent, certificate) = (AgentNamed::parse(written)?, papers_in(self.dir.path())?.certificate);
        locked(&self.plugged).named = None;
        self.configure(|config| {
            config.model = ModelChoice::Package(folder);
            (config.agent, config.agent_certificate) = (Some(agent), Some(certificate));
        })
    }

    pub(crate) fn engine(&self) -> Result<Engine, Box<dyn Error>> {
        self.engine_with(Arc::new(Unplugged))
    }

    pub(crate) fn engine_with(&self, far: Arc<dyn Far>) -> Result<Engine, Box<dyn Error>> {
        Ok(Engine::open(self.home.clone(), options(self), far)?)
    }
}

pub(crate) const NO_OWN_AGENT: &str = "a test gives the engine no agent of its own";

fn no_agent() -> OwnAgent {
    Arc::new(|| Err(WorkerFault::Unreachable(NO_OWN_AGENT.to_owned())))
}

fn agent_of(served: &Serving) -> OwnAgent {
    let site = served.site("this machine");
    Arc::new(move || -> Result<Reached, WorkerFault> { (site.join)() })
}

pub(crate) fn host(rig: &Rig, served: &Serving) {
    locked(&rig.plugged).hosted = Some((agent_of(served), served.pulse()));
}

pub(crate) fn unhost(rig: &Rig) {
    locked(&rig.plugged).hosted = None;
}

pub(crate) fn follow(rig: &Rig, served: &Serving) {
    locked(&rig.plugged).named = Some(served.pulse());
}

pub(crate) fn served_by(rig: &Rig, served: &Serving) -> Result<(), Box<dyn Error>> {
    rig.serve(&format!("tok@{}", served.address))?;
    follow(rig, served);
    Ok(())
}

pub(crate) fn options(rig: &Rig) -> Options {
    let plugged = locked(&rig.plugged);
    let still: Arc<dyn Clock> = Arc::<Still>::clone(&rig.clock);
    let (agent, hosted) = match &plugged.hosted {
        Some((agent, pulse)) => (Arc::clone(agent), Some(pulse)),
        None => (no_agent(), None),
    };
    let pulse = hosted.or(plugged.named.as_ref()).map_or(still, Arc::clone);
    Options {
        agent,
        converter: PathBuf::from("a-converter-that-does-not-exist"),
        threads: 2,
        starter: threaded(),
        calendar: Arc::new(|| NOW),
        naps: Naps::default(),
        pulse,
    }
}

pub(crate) fn converter_program() -> Result<PathBuf, Box<dyn Error>> {
    Ok(CONVERT_WORKER.found()?)
}

pub(crate) fn timing_options(rig: &Rig, span: Duration) -> Options {
    let mut chosen = options(rig);
    let clock = Arc::clone(&rig.clock);
    let standard = threaded();
    chosen.starter = Arc::new(move |name, work| {
        if name.starts_with("sift-sync") {
            clock.advance(span);
        }
        standard(name, work)
    });
    chosen
}

pub(crate) struct Gate {
    passed: Mutex<bool>,
    changed: Condvar,
}

impl Gate {
    pub(crate) fn closed() -> Arc<Self> {
        Arc::new(Self { passed: Mutex::new(false), changed: Condvar::new() })
    }

    pub(crate) fn open(&self) {
        *locked(&self.passed) = true;
        self.changed.notify_all();
    }

    pub(crate) fn pass(&self) {
        drop(awaited(&self.changed, locked(&self.passed), Duration::from_secs(30), |passed| !*passed));
    }
}

pub(crate) fn gated_options(rig: &Rig, gate: Arc<Gate>, gated: usize) -> Options {
    let mut chosen = options(rig);
    let standard = threaded();
    let count = Arc::new(AtomicUsize::new(0));
    chosen.starter = Arc::new(move |name, work| {
        if name.starts_with("sift-sync") {
            let number = count.fetch_add(1, Ordering::SeqCst).saturating_add(1);
            if number == gated {
                return standard(name, held_work(Arc::clone(&gate), work));
            }
        }
        standard(name, work)
    });
    chosen
}

pub(crate) fn gated(prefix: &'static str, gate: Arc<Gate>) -> Starter {
    let standard = threaded();
    Arc::new(move |name, work| {
        let work = if name.starts_with(prefix) { held_work(Arc::clone(&gate), work) } else { work };
        standard(name, work)
    })
}

pub(crate) fn counting(prefix: &'static str, running: Arc<AtomicUsize>) -> Starter {
    let standard = threaded();
    Arc::new(move |name, work| {
        if !name.starts_with(prefix) {
            return standard(name, work);
        }
        running.fetch_add(1, Ordering::SeqCst);
        let ended = Arc::clone(&running);
        let counted = move || {
            work();
            ended.fetch_sub(1, Ordering::SeqCst);
        };
        standard(name, Box::new(counted))
    })
}

fn held_work(gate: Arc<Gate>, work: Task) -> Task {
    Box::new(move || {
        gate.pass();
        work();
    })
}

pub(crate) struct Unplugged;

impl Far for Unplugged {
    fn call(
        &self,
        remote: &sift_engine::config::Remote,
        _call: &Call,
        _wait: CallWait,
    ) -> Result<Reply, sift_engine::fault::Fault> {
        Err(sift_engine::fault::Fault::Unreachable(format!("no engine listens at {}", remote.address)))
    }
}

fn owned(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

pub(crate) fn searched(queries: &[&str], collections: &[&str], size: usize) -> Searched {
    Searched {
        queries: owned(queries),
        filter: None,
        collections: owned(collections),
        size,
        compact: false,
        fields: Vec::new(),
        timed: false,
    }
}

pub(crate) fn searching(queries: &[&str], collections: &[&str], size: usize) -> Call {
    Call::Search(searched(queries, collections, size))
}

pub(crate) fn reading(pointers: &[&str], size: usize) -> Call {
    Call::Read(Reading { pointers: owned(pointers), size, shape: View::Lines, fields: Vec::new() })
}

pub(crate) fn syncing(collections: &[&str], wait: Wait) -> Call {
    Call::Sync(Syncing {
        collections: owned(collections),
        wait,
        patience: PATIENCE,
        left_out: sift_engine::call::LeftOutPassages::Stay,
    })
}

pub(crate) fn answered(engine: &Engine, call: &Call) -> Result<Answer, Box<dyn Error>> {
    let reply = engine.call(call)?;
    let Reply::Answer(answer) = reply else { return Err(format!("a search was answered with {reply:?}").into()) };
    Ok(answer)
}

pub(crate) fn read(engine: &Engine, pointers: &[&str], size: usize) -> Result<Documents, Box<dyn Error>> {
    let reply = engine.call(&reading(pointers, size))?;
    let Reply::Documents(documents) = reply else { return Err(format!("a read was answered with {reply:?}").into()) };
    Ok(documents)
}

pub(crate) fn sync(engine: &Engine, collections: &[&str], wait: Wait) -> Result<Vec<Synced>, Box<dyn Error>> {
    let reply = engine.call(&syncing(collections, wait))?;
    let Reply::Synced(synced) = reply else { return Err(format!("a sync was answered with {reply:?}").into()) };
    Ok(synced)
}

pub(crate) fn listed(engine: &Engine) -> Result<Vec<Described>, Box<dyn Error>> {
    let reply = engine.call(&Call::Collections)?;
    let Reply::Collections(listed) = reply else {
        return Err(format!("collections were answered with {reply:?}").into());
    };
    Ok(listed)
}

pub(crate) fn status(engine: &Engine) -> Result<Status, Box<dyn Error>> {
    let reply = engine.call(&Call::Status)?;
    let Reply::Status(status) = reply else { return Err(format!("status was answered with {reply:?}").into()) };
    Ok(*status)
}

pub(crate) fn places(answer: &Answer) -> Vec<&str> {
    answer.hits.iter().map(|hit| hit.at.as_str()).collect()
}

pub(crate) fn settled(engine: &Engine) {
    until(|| listed(engine).is_ok_and(|all| all.iter().all(|each| each.syncing.is_none())));
}

pub(crate) fn modelled(engine: &Engine, wanted: impl Fn(&ModelStatus) -> bool) {
    until(|| status(engine).is_ok_and(|seen| wanted(&seen.model)));
}

pub(crate) fn abandoned(engine: Arc<Engine>) {
    drop(std::thread::spawn(move || drop(engine)));
}

pub(crate) fn refusing(prefix: &'static str) -> Starter {
    let standard = threaded();
    Arc::new(move |name, work| {
        if name.starts_with(prefix) {
            return Err(std::io::Error::other("the test refuses to start it"));
        }
        standard(name, work)
    })
}

pub(crate) fn modelled_ranker(engine: &Engine, wanted: impl Fn(&ModelStatus) -> bool) {
    until(|| status(engine).is_ok_and(|seen| wanted(&seen.ranker)));
}
