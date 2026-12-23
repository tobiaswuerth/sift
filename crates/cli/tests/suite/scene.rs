use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, from_str, json};
use sift_cli::arguments::SetupArguments;
use sift_cli::named::Offering;
use sift_cli::setup::{Console, Surroundings, setup};
use sift_engine::call::Call;
use sift_engine::config::{Config, ModelChoice, Origin};
use sift_engine::fault::Fault;
use sift_engine::reply::{ModelStatus, Models, Reply, Synced};
use sift_fetch::progress::Silent;
use sift_model::formula::Purpose;
use sift_model::gpu::Gpu;
use sift_model::libraries::ModelRoute;
use sift_testkit::tiny::TinyModel;
use tempfile::TempDir;

use crate::named::{Counter, OFFERED_NAME, Serving};
use crate::rig::{at, text};
use crate::wheels::{TABLES, served};

pub(crate) const LICENCE: &str = "MIT";
pub(crate) const NO_GPU: &str = "no NVIDIA GPU answers here: nvidia-smi lists none";

pub(crate) type Answering = fn(Vec<String>) -> Result<Reply, Fault>;
pub(crate) type Loading = fn(Duration) -> Result<Reply, Fault>;

pub(crate) struct Scene {
    pub(crate) counter: Counter,
    pub(crate) folder: TempDir,
    pub(crate) serving: Serving,
    pub(crate) gpu: Result<Gpu, Fault>,
    pub(crate) answering: Answering,
    pub(crate) loading: Loading,
    pub(crate) invoked: &'static str,
}

pub(crate) struct Seen {
    pub(crate) ready: Result<bool, Fault>,
    pub(crate) said: String,
    pub(crate) told: String,
    pub(crate) synced: Vec<Vec<String>>,
    pub(crate) loads: Vec<Duration>,
}

fn well(names: Vec<String>) -> Reply {
    let reports = names.into_iter().map(|name| Synced { name, added: 1, ..Synced::default() });
    Reply::Synced(reports.collect())
}

fn running() -> ModelStatus {
    ModelStatus::Ready { device: "cpu".to_owned(), note: None }
}

impl Scene {
    pub(crate) fn begin() -> Result<Self, Box<dyn std::error::Error>> {
        Self::offering(TinyModel::Qwen3, Purpose::Embedding)
    }

    pub(crate) fn offering(model: TinyModel, kind: Purpose) -> Result<Self, Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        fs::create_dir(folder.path().join("Harbor Notes"))?;
        Ok(Self {
            counter: Counter::holding(model, kind)?,
            folder,
            serving: served,
            gpu: Err(Fault::Failed(NO_GPU.to_owned())),
            answering: |names| Ok(well(names)),
            loading: |_| Ok(Reply::Loaded(Models { model: running(), ranker: running() })),
            invoked: "sift",
        })
    }

    pub(crate) fn notes(&self) -> PathBuf {
        self.folder.path().join("Harbor Notes")
    }

    pub(crate) fn script(&self, answers: &str) -> String {
        answers.replace("NOTES", &text(&self.notes()))
    }

    pub(crate) fn run(&self, flags: &SetupArguments, answers: Option<&str>) -> Seen {
        let mut input = Cursor::new(self.script(answers.unwrap_or_default()));
        let (mut said, mut told) = (Vec::new(), Vec::new());
        let (mut synced, mut loads) = (Vec::new(), Vec::new());
        let dial = || Ok(self.counter.dialled(self.serving));
        let asking = &mut |call: &Call| {
            if let Call::Sync(syncing) = call {
                synced.push(syncing.collections.clone());
            } else if let Call::Load(patience) = call {
                loads.push(*patience);
            }
            self.asked(call)
        };
        let ready = setup(
            &mut Surroundings {
                home: &self.counter.home,
                offering: Offering {
                    entries: self.counter.entries(),
                    libraries: TABLES,
                    dial: &dial,
                    onlooker: &mut Silent,
                },
                probe: &|| self.gpu.clone(),
                console: Console {
                    input: &mut input,
                    said: &mut said,
                    told: &mut told,
                    attended: answers.is_some(),
                    invoked: self.invoked,
                },
                asking,
            },
            flags,
        );
        let (said, told) = (self.shown(&said), self.shown(&told));
        Seen { ready, said, told, synced, loads }
    }

    pub(crate) fn asked(&self, call: &Call) -> Result<Reply, Fault> {
        if let Call::Load(patience) = call {
            (self.loading)(*patience)
        } else if let Call::Sync(syncing) = call {
            (self.answering)(syncing.collections.clone())
        } else {
            Err(Fault::Failed(format!("setup asked for {}", call.name())))
        }
    }

    fn shown(&self, bytes: &[u8]) -> String {
        let written = text(&self.notes());
        let quoted = json!(written).to_string();
        String::from_utf8_lossy(bytes).replace(quoted.trim_matches('"'), "NOTES").replace(&written, "NOTES")
    }

    pub(crate) fn kept(&self) -> Config {
        Config {
            collections: [("harbor-notes".to_owned(), Origin::Folder(self.notes()))].into(),
            route: Some(ModelRoute::Cpu),
            ..Config::default()
        }
    }

    pub(crate) fn whole(&self) -> Config {
        Config { model: ModelChoice::Package(self.counter.resting_place()), ..self.kept() }
    }
}

pub(crate) fn wished(model: &str) -> SetupArguments {
    SetupArguments { model: Some(PathBuf::from(model)), ..SetupArguments::default() }
}

pub(crate) fn accepted(model: &str) -> SetupArguments {
    SetupArguments { accept: vec![LICENCE.to_owned()], ..wished(model) }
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

pub(crate) fn first_flags(scene: &Scene) -> SetupArguments {
    let folder = format!("harbor-notes={}", text(&scene.notes()));
    SetupArguments { collections: vec![folder], defaults: true, ..accepted(OFFERED_NAME) }
}
