use std::cell::RefCell;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, from_str, json};
use sift_cli::arguments::{Hardware, SetupArguments};
use sift_cli::engines::{EngineAsked, EngineMaker, InstalledMaker};
use sift_cli::named::Offering;
use sift_cli::setup::{Abode, Answers, Asking, Console, Premises, Scout, Surroundings, setup};
use sift_core::time::{Clock, Deadline};
use sift_engine::call::Call;
use sift_engine::config::{Config, ModelChoice};
use sift_engine::fault::Fault;
use sift_engine::home::{Home, RUNTIMES};
use sift_engine::reply::{AgentStatus, ModelStatus, Models, PROCESSOR_WORD, Reply, Status};
use sift_engine::runtimes::brought;
use sift_fetch::progress::Silent;
use sift_fetch::screen::Screen;
use sift_model::gpu::Gpu;
use sift_model::libraries::ModelRoute;
use sift_model::offered::ModelKind;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, OpenFiles, Space};
use sift_store::manifest::{FORMAT, Manifest};
use sift_store::publish::publish;
use sift_testkit::tiny::TinyModel;
use tempfile::TempDir;

use crate::named::{Counter, Serving};
use crate::rig::{Tested, at, text};
use crate::wheels::{TABLES, served};

pub(crate) const NO_GPU: &str = "no NVIDIA GPU answers here: nvidia-smi lists none";
const AMPLE: u64 = 500_000_000_000;
const BUILDER: &str = "trtexec";
pub(crate) const HERE: &str = "harbour-rtx-10.16.1";
const WHERE_SET: &str = "where the home is set";
pub(crate) const BRIEF: Duration = Duration::from_millis(5);

pub(crate) struct Installed {
    pub(crate) searched: PathBuf,
    pub(crate) worker: PathBuf,
    pub(crate) clock: Arc<dyn Clock>,
}

pub(crate) type Loading = fn(Duration) -> Result<Reply, Fault>;

pub(crate) struct Scene {
    pub(crate) counter: Counter,
    pub(crate) folder: TempDir,
    pub(crate) serving: Serving,
    pub(crate) gpu: Result<Gpu, Fault>,
    pub(crate) loading: Loading,
    pub(crate) agents: fn() -> Vec<AgentStatus>,
    pub(crate) reader: fn() -> ModelStatus,
    pub(crate) builder: fn() -> Result<PathBuf, Fault>,
    pub(crate) building: fn(&EngineAsked<'_>) -> Result<(), Fault>,
    pub(crate) built: RefCell<Vec<PathBuf>>,
    pub(crate) installed: Option<Installed>,
    pub(crate) invoked: &'static str,
    pub(crate) noted: Result<Option<PathBuf>, Fault>,
    pub(crate) named: Option<PathBuf>,
    pub(crate) free: u64,
    pub(crate) meanwhile: fn(&Home) -> Result<(), Fault>,
}

pub(crate) struct Seen {
    pub(crate) ready: Result<bool, Fault>,
    pub(crate) said: String,
    pub(crate) told: String,
    pub(crate) loads: Vec<Duration>,
}

struct Roomy {
    inner: Arc<dyn Files>,
    free: u64,
}

impl Space for Roomy {
    fn free(&self, _folder: &Path) -> Result<u64, Failure> {
        Ok(self.free)
    }

    fn kept(&self) -> Option<&dyn OpenFiles> {
        self.inner.kept()
    }
}

impl Files for Roomy {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }
}

pub(crate) fn engine_in(package: &Path, built: &str) -> std::io::Result<()> {
    let rung = package.join("engines").join(built).join("8x4096");
    fs::create_dir_all(&rung)?;
    fs::write(rung.join("engine.json"), "{}")
}

fn running() -> ModelStatus {
    ModelStatus::Ready { device: WHERE_SET.to_owned(), note: None }
}

fn placed(reply: Reply, home: &Home) -> Result<Reply, Fault> {
    let Reply::Loaded(Models { model, ranker }) = reply else { return Ok(reply) };
    let card = brought(home)?.is_some_and(|route| route != ModelRoute::Cpu);
    let word = if card { "GPU 0" } else { PROCESSOR_WORD };
    let there = home.read()?.agent.map_or_else(String::new, |agent| format!(" at {}", agent.address));
    let moved = |status| match status {
        ModelStatus::Ready { device, note } if device == WHERE_SET => {
            ModelStatus::Ready { device: format!("{word}{there}"), note }
        }
        other @ (ModelStatus::Unset
        | ModelStatus::Unloaded
        | ModelStatus::Loading
        | ModelStatus::Waiting(_)
        | ModelStatus::Ready { .. }
        | ModelStatus::Unanswered(_)
        | ModelStatus::Failed(_)) => other,
    };
    Ok(Reply::Loaded(Models { model: moved(model), ranker: moved(ranker) }))
}

fn shown(scene: &Scene, bytes: &[u8]) -> String {
    let places = [(scene.counter.home.folder.as_path(), "USUAL"), (scene.folder.path(), "PLACE")];
    places.into_iter().fold(String::from_utf8_lossy(bytes).into_owned(), |shown, (folder, name)| {
        let written = text(folder);
        let quoted = json!(written).to_string();
        shown.replace(quoted.trim_matches('"'), name).replace(&written, name)
    })
}

struct StagedMaker<'a>(&'a Scene);

impl EngineMaker for StagedMaker<'_> {
    fn builder(&self) -> Result<PathBuf, Fault> {
        (self.0.builder)()
    }

    fn build(&self, asked: &EngineAsked<'_>) -> Result<(), Fault> {
        self.0.built.borrow_mut().push(asked.package.to_owned());
        (self.0.building)(asked)
    }
}

fn staged(counter: Counter) -> Result<Scene, Box<dyn std::error::Error>> {
    Ok(Scene {
        counter,
        folder: tempfile::tempdir()?,
        serving: served,
        gpu: Err(Fault::Failed(NO_GPU.to_owned())),
        loading: |_| Ok(Reply::Loaded(Models { model: running(), ranker: running() })),
        agents: Vec::new,
        reader: || ModelStatus::Unloaded,
        builder: || Ok(PathBuf::from(BUILDER)),
        building: |asked| engine_in(asked.package, HERE).map_err(Fault::failed),
        built: RefCell::default(),
        installed: None,
        invoked: "sift",
        noted: Ok(None),
        named: None,
        free: AMPLE,
        meanwhile: |_home| Ok(()),
    })
}

pub(crate) fn beside_a_reader() -> Result<Scene, Box<dyn std::error::Error>> {
    staged(Scene::begin()?.counter.with_a_reader()?)
}

impl Scene {
    pub(crate) fn begin() -> Result<Self, Box<dyn std::error::Error>> {
        Self::offering(TinyModel::Qwen3, ModelKind::Embedding)
    }

    pub(crate) fn offering(model: TinyModel, kind: ModelKind) -> Result<Self, Box<dyn std::error::Error>> {
        staged(Counter::holding(model, kind)?)
    }

    pub(crate) fn elsewhere(&self) -> Result<Self, Box<dyn std::error::Error>> {
        staged(self.counter.elsewhere()?)
    }

    pub(crate) fn place(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub(crate) fn housed(&self, folder: &Path) -> Home {
        let Home { files, clock, .. } = &self.counter.home;
        Home::new(folder, Arc::new(Roomy { inner: Arc::clone(files), free: self.free }), Arc::clone(clock))
    }

    pub(crate) fn run(&self, flags: &SetupArguments, answers: Option<&str>) -> Seen {
        let mut input = Cursor::new(answers.unwrap_or_default());
        let (mut said, mut told, mut loads) = (Vec::new(), Vec::new(), Vec::new());
        let console = Console {
            input: &mut input,
            said: &mut said,
            told: &mut told,
            attended: answers.is_some(),
            screen: Screen::Lines,
            invoked: self.invoked,
            watched_every: BRIEF,
        };
        let asking = &mut |call: &Call| {
            if let Call::Load(patience) = call {
                loads.push(*patience);
            }
            self.asked(call)
        };
        let ready = self.led(console, flags, asking);
        Seen { ready, said: shown(self, &said), told: shown(self, &told), loads }
    }

    pub(crate) fn led(&self, held: Console<'_>, flags: &SetupArguments, asking: Asking<'_>) -> Result<bool, Fault> {
        let Console { input, said, told, attended, screen, invoked, watched_every } = held;
        premised(self, |premises, abode| {
            let (input, said, told) = (&mut *input, &mut *said, &mut *told);
            let mut console = Console { input, said, told, attended, screen, invoked, watched_every };
            console.open()?;
            let Premises { housing, scout, .. } = premises;
            let answers = &Answers::sought(&mut console, premises, abode, flags)?;
            let home = &self.housed(&answers.dwelling().folder);
            let dial = || Ok(self.counter.dialled(self.serving));
            let offering =
                Offering { entries: self.counter.entries(), libraries: TABLES, dial: &dial, onlooker: &mut Silent };
            let engine = &mut |call: &Call| asking(call).and_then(|reply| placed(reply, home));
            let installed = self.installed.as_ref().map(|Installed { searched, worker, clock }| {
                let (searched, worker) = (searched.clone().into_os_string(), worker.clone());
                InstalledMaker { home, searched, worker, clock: clock.as_ref() }
            });
            let staged = StagedMaker(self);
            let maker: &dyn EngineMaker = installed.as_ref().map_or(&staged, |installed| installed);
            let around = &mut Surroundings { home, answers, housing, offering, scout, maker, console, asking: engine };
            setup(around, flags)
        })
    }

    pub(crate) fn asked(&self, call: &Call) -> Result<Reply, Fault> {
        match call {
            Call::Load(patience) => (self.loading)(*patience),
            Call::Status => {
                let (agents, reader) = ((self.agents)(), (self.reader)());
                Ok(Reply::Status(Box::new(Status { agents, reader, ..Status::default() })))
            }
            Call::Search(_) | Call::Read(_) | Call::Collections | Call::Sync(_) | Call::Stop => {
                Err(Fault::Failed(format!("setup asked for {}", call.name())))
            }
        }
    }

    pub(crate) fn whole(&self) -> Config {
        Config { model: ModelChoice::Package(self.counter.resting_place()), ..kept() }
    }

    pub(crate) fn brought(&self, route: ModelRoute) -> Result<Vec<PathBuf>, std::io::Error> {
        let runtimes = self.counter.home.folder.join(RUNTIMES);
        if !runtimes.is_dir() {
            return Ok(Vec::new());
        }
        let marked = format!("{}-", route.word());
        let mut folders = Vec::new();
        for entry in fs::read_dir(runtimes)? {
            let entry = entry?;
            folders.extend(entry.file_name().to_string_lossy().starts_with(&marked).then(|| entry.path()));
        }
        folders.sort_unstable();
        Ok(folders)
    }
}

pub(crate) fn kept() -> Config {
    Config { route: Some(ModelRoute::Cpu), ..Config::default() }
}

pub(crate) fn published(home: &Home, name: &str, folder: &Path) -> Tested {
    let manifest = Manifest { number: 1, source: text(folder), format: FORMAT, ..Manifest::default() };
    Ok(publish(home.files.as_ref(), &home.store(name), &manifest)?.settle()?)
}

fn premised<T>(scene: &Scene, act: impl FnOnce(Premises<'_>, Abode) -> Result<T, Fault>) -> Result<T, Fault> {
    let housing = &|folder: &Path| scene.housed(folder);
    let usual = scene.counter.home.folder.clone();
    let abode = scene.named.clone().map_or_else(|| Abode::Usual { usual, noted: scene.noted.clone() }, Abode::Named);
    let probe = &|| (scene.meanwhile)(&scene.housed(&scene.counter.home.folder)).and_then(|()| scene.gpu.clone());
    let scout = &Scout::new(TABLES, probe);
    act(Premises { housing, entries: scene.counter.entries(), scout }, abode)
}

pub(crate) fn answered(scene: &Scene, answers: &str) -> Result<(), Fault> {
    let (input, said, told) = (&mut Cursor::new(answers), &mut Vec::new(), &mut Vec::new());
    let (screen, invoked, watched_every) = (Screen::Lines, scene.invoked, BRIEF);
    let mut console = Console { input, said, told, attended: true, screen, invoked, watched_every };
    let flags = SetupArguments::default();
    premised(scene, |premises, abode| Answers::sought(&mut console, premises, abode, &flags).map(drop))
}

pub(crate) fn defaults() -> SetupArguments {
    SetupArguments::default()
}

pub(crate) fn on(device: Hardware) -> SetupArguments {
    SetupArguments { device: Some(device), ..SetupArguments::default() }
}

pub(crate) fn verifying(flags: SetupArguments) -> SetupArguments {
    SetupArguments { verify: true, ..flags }
}

pub(crate) fn states(told: &str) -> Result<Vec<Value>, serde_json::Error> {
    let lines = told.lines().map(from_str).collect::<Result<Vec<Value>, _>>()?;
    Ok(lines.iter().map(|line| json!([at(line, "/step"), at(line, "/state")])).collect())
}

pub(crate) fn last(told: &str) -> Result<Value, serde_json::Error> {
    from_str(told.lines().last().unwrap_or_default())
}

pub(crate) fn at_step(told: &str, step: &str) -> Result<Value, serde_json::Error> {
    let marked = format!("\"step\":\"{step}\"");
    from_str(told.lines().find(|line| line.contains(&marked)).unwrap_or_default())
}
