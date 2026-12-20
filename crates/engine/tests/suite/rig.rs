use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::{awaited, locked};
use sift_core::time::Clock;
use sift_core::time::Deadline;
use sift_encode::worker::{Program, WorkerDevice};
use sift_engine::call::{Call, Reading, Searched, Syncing, View, Wait};
use sift_engine::config::WorkerAt;
use sift_engine::config::{Config, Origin};
use sift_engine::engine::{Engine, Options};
use sift_engine::far::Far;
use sift_engine::home::Home;
use sift_engine::reply::{Described, Documents, ModelStatus, Reply, Status, Synced};
use sift_engine::starter::{Starter, threaded};
use sift_model::package::{Package, Trust};
use sift_sched::pool::Task;
use sift_search::answer::Answer;
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, until};
use sift_testkit::tiny::{Pooled, TinyModel, packaged};

pub(crate) type Tested = Result<(), Box<dyn Error>>;

pub(crate) const PATIENCE: Duration = Duration::from_secs(30);

pub(crate) struct Rig {
    pub(crate) dir: tempfile::TempDir,
    pub(crate) clock: Arc<Still>,
    pub(crate) home: Home,
    built: Mutex<Option<PathBuf>>,
}

impl Rig {
    pub(crate) fn new() -> Result<Self, Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let clock = Arc::new(Still::default());
        let shared: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
        let home = Home::new(&dir.path().join("home"), Arc::new(Disk::from(Arc::clone(&shared))), shared);
        Ok(Self { dir, clock, home, built: Mutex::new(None) })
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
        self.home.change(|config| {
            config.collections.insert(name.to_owned(), Origin::Folder(folder.to_path_buf()));
            Ok(())
        })?;
        Ok(())
    }

    pub(crate) fn configure(&self, change: impl FnOnce(&mut Config)) -> Result<(), Box<dyn Error>> {
        self.home.change(|config| {
            change(config);
            Ok(())
        })?;
        Ok(())
    }

    pub(crate) fn model(&self) -> Result<ContentHash, Box<dyn Error>> {
        let folder = packaged(self.dir.path(), TinyModel::Qwen3, Pooled::Last)?;
        *locked(&self.built) = Some(folder.clone());
        self.configure(|config| {
            config.model = Some(folder.clone());
        })?;
        let clock: Arc<dyn Clock> = Arc::<Still>::clone(&self.clock);
        let deadline = Deadline::within(clock.as_ref(), PATIENCE);
        Ok(Package::open(&Disk::from(clock), &folder, Trust::Contents, deadline)?.name())
    }

    pub(crate) fn serve(&self, written: &str) -> Result<(), Box<dyn Error>> {
        if locked(&self.built).is_none() {
            let _hash = self.model()?;
        }
        let folder = locked(&self.built).clone().ok_or("a model package was built first")?;
        let worker = WorkerAt::parse(written)?;
        self.configure(|config| {
            config.model = Some(folder);
            config.worker = Some(worker);
        })
    }

    pub(crate) fn engine(&self) -> Result<Engine, Box<dyn Error>> {
        Ok(Engine::open(self.home.clone(), options(), Arc::new(Unplugged))?)
    }

    pub(crate) fn engine_with(&self, far: Arc<dyn Far>) -> Result<Engine, Box<dyn Error>> {
        Ok(Engine::open(self.home.clone(), options(), far)?)
    }
}

pub(crate) fn options() -> Options {
    let program = Program {
        path: PathBuf::from("a-worker-program-that-does-not-exist"),
        runtime: None,
        device: WorkerDevice::Auto,
    };
    Options {
        program,
        converter: PathBuf::from("a-converter-that-does-not-exist"),
        deadline: PATIENCE,
        threads: 2,
        starter: threaded(),
    }
}

fn find_worker() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .skip(1)
        .take(6)
        .map(|folder| folder.join(format!("sift-model{}", std::env::consts::EXE_SUFFIX)))
        .find(|path| path.is_file())
}

fn find_converter() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .skip(1)
        .take(6)
        .map(|folder| folder.join(format!("sift-convert{}", std::env::consts::EXE_SUFFIX)))
        .find(|path| path.is_file())
}

pub(crate) fn converter_program() -> Result<PathBuf, Box<dyn Error>> {
    if let Some(path) = find_converter() {
        return Ok(path);
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let built = Command::new("cargo")
        .args(["build", "--locked", "--package", "sift-convert", "--bin", "sift-convert"])
        .current_dir(root)
        .status()?;
    if !built.success() {
        return Err("sift-convert could not be built for the engine tests".into());
    }
    find_converter().ok_or_else(|| "sift-convert lies beside the tests after its build".into())
}

pub(crate) fn worker_program() -> Result<Program, Box<dyn Error>> {
    if let Some(path) = find_worker() {
        return Ok(Program { path, runtime: None, device: WorkerDevice::Auto });
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let built = Command::new("cargo")
        .args(["build", "--locked", "--package", "sift-infer", "--bin", "sift-model"])
        .current_dir(root)
        .status()?;
    if !built.success() {
        return Err("sift-model could not be built for the model tests".into());
    }
    let path = find_worker().ok_or("sift-model lies beside the tests after its build")?;
    Ok(Program { path, runtime: None, device: WorkerDevice::Auto })
}

pub(crate) fn runtime_folder() -> Result<PathBuf, Box<dyn Error>> {
    let Some(library) = sift_testkit::runtime::library() else {
        return Err("ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`".into());
    };
    Ok(library.parent().map_or_else(|| PathBuf::from("."), Path::to_path_buf))
}

pub(crate) fn timing_options(rig: &Rig, span: Duration) -> Options {
    let mut chosen = options();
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

pub(crate) fn gated_options(gate: Arc<Gate>, gated: usize) -> Options {
    let mut chosen = options();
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
        _patience: Duration,
    ) -> Result<Reply, sift_engine::fault::Fault> {
        Err(sift_engine::fault::Fault::Unreachable(format!("no engine listens at {}", remote.address)))
    }
}

fn owned(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

pub(crate) fn searching(queries: &[&str], collections: &[&str], size: usize) -> Call {
    Call::Search(Searched {
        queries: owned(queries),
        filter: None,
        collections: owned(collections),
        size,
        compact: false,
        fields: Vec::new(),
        deadline: None,
    })
}

pub(crate) fn reading(pointers: &[&str], size: usize) -> Call {
    Call::Read(Reading { pointers: owned(pointers), size, shape: View::Lines, fields: Vec::new() })
}

pub(crate) fn syncing(collections: &[&str], wait: Wait) -> Call {
    Call::Sync(Syncing { collections: owned(collections), wait, patience: PATIENCE })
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

pub(crate) fn resting(engine: &Arc<Engine>) {
    let engine = Arc::clone(engine);
    drop(std::thread::spawn(move || engine.rest()));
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
