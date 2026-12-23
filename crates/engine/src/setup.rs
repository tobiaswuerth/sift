use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_convert::{Chooser, Converter, Converters};
use sift_core::help::Helpers;
use sift_core::time::{Deadline, Moment};
use sift_encode::worker::{Program, RemoteWorker, Worker};
use sift_encode::{Encoder, Ranker, Running, WorkerPatience};
use sift_index::collection::Collection;
use sift_model::package::{Package, Trust};
use sift_search::answer::{Learned, Offer, Scope};
use sift_store::lock::Lock;

use crate::access::Granted;
use crate::config::{Config, NO_COLLECTION, Origin, WorkerAt, unknown};
use crate::far::Distant;
use crate::fault::Fault;
use crate::home::{Home, Standing, stored_source};
use crate::jobs::{Lending, REMOVED, UNSET};
use crate::model::{MODEL_LOADING, ModelSlot, Start};
use crate::reply::{Described, Textless};
use crate::starter::Starter;
use crate::survey::{Looking, PageSurvey};
use crate::tuning::Tuning;

const UNENCODED: &str = "no passage is encoded yet: sync to encode them";
const WORKER_ANSWER: Duration = Duration::from_mins(10);

pub(crate) struct Local {
    pub(crate) collection: Arc<Collection>,
    survey: PageSurvey,
    _lock: Lock,
}

impl Local {
    pub(crate) fn textless(&self, looking: &Looking<'_>) -> Textless {
        self.survey.textless(&self.collection, looking)
    }
}

pub(crate) struct Broken {
    pub(crate) name: String,
    pub(crate) fault: Fault,
}

#[derive(Default)]
pub(crate) struct Scoped {
    pub(crate) scopes: Vec<Scope>,
    pub(crate) held: Vec<Arc<Local>>,
    pub(crate) distant: Vec<Distant>,
    pub(crate) broken: Vec<Broken>,
}

impl Scoped {
    pub(crate) fn filled(self) -> Result<Self, Fault> {
        if self.scopes.is_empty() && self.distant.is_empty() && self.broken.is_empty() {
            return Err(Fault::Misasked(NO_COLLECTION.to_owned()));
        }
        Ok(self)
    }
}

pub(crate) struct Outfit<'a> {
    pub(crate) program: &'a Program,
    pub(crate) converter: &'a Path,
    pub(crate) starter: &'a Starter,
    pub(crate) helpers: &'a Arc<dyn Helpers>,
}

pub(crate) struct Setup {
    pub(crate) config: Config,
    pub(crate) fault: Option<String>,
    pub(crate) local: BTreeMap<String, Result<Arc<Local>, Fault>>,
    pub(crate) encoders: Option<Arc<ModelSlot<dyn Encoder>>>,
    pub(crate) rankers: Option<Arc<ModelSlot<dyn Ranker>>>,
    pub(crate) converters: Arc<Converters>,
    pub(crate) tried: Moment,
}

struct Starting {
    home: Home,
    program: Program,
    folder: PathBuf,
    worker: Option<WorkerAt>,
}

impl Starting {
    fn remote(&self) -> Option<RemoteWorker> {
        self.worker.as_ref().map(|at| RemoteWorker::new(&at.address, at.token.as_str()))
    }

    fn start(&self, remote: Option<&RemoteWorker>) -> Result<Worker, Fault> {
        let deadline = Deadline::within(self.home.clock.as_ref(), MODEL_LOADING);
        let package = Package::open(self.home.files.as_ref(), &self.folder, Trust::Contents, deadline)?;
        let patience = WorkerPatience { clock: Arc::clone(&self.home.clock), most: WORKER_ANSWER };
        Ok(match remote {
            Some(remote) => remote.joined(&package, &patience)?,
            None => Worker::start(&self.program, &package, &self.folder, &patience)?,
        })
    }
}

fn paced(home: &Home, program: &Path, tuning: &Tuning, before: Option<&Setup>) -> Arc<Converters> {
    let kept = before.filter(|earlier| {
        let held = &earlier.config.tuning;
        held.file_patience == tuning.file_patience && held.convert_memory == tuning.convert_memory
    });
    kept.map_or_else(
        || Converters::spawned(program, Arc::clone(&home.clock), tuning.file_patience, tuning.convert_memory),
        |earlier| Arc::clone(&earlier.converters),
    )
}

impl Setup {
    pub(crate) fn build(home: &Home, outfit: &Outfit<'_>, opened: Standing, before: Option<&Self>) -> Self {
        let Standing { config, fault } = opened;
        let Outfit { program, converter, starter, helpers } = *outfit;
        let mut local = BTreeMap::new();
        for (name, _) in config.collections.iter().filter(|(_, origin)| origin.folder().is_some()) {
            let kept = before.and_then(|before| before.local.get(name)).filter(|held| held.is_ok());
            let held = kept.map_or_else(|| open(home, &home.store(name), helpers).map(Arc::new), Clone::clone);
            local.insert(name.clone(), held);
        }
        let configured = Program {
            path: program.path.clone(),
            runtime: config.runtime.clone(),
            device: config.device.unwrap_or_default(),
        };
        let starting = |folder: Option<&PathBuf>, worker: Option<&WorkerAt>| {
            let (home, worker_program, worker) = (home.clone(), configured.clone(), worker.cloned());
            folder.cloned().map(|folder| Starting { home, program: worker_program, folder, worker })
        };
        let same = before.filter(|earlier| {
            earlier.config.model == config.model
                && earlier.config.worker == config.worker
                && earlier.config.runtime == config.runtime
                && earlier.config.device == config.device
        });
        let encoders = match same {
            Some(earlier) => earlier.encoders.clone(),
            None => {
                slot::<dyn Encoder>(home, starter, starting(config.model.package(), config.worker.as_ref()), |worker| {
                    Arc::new(worker)
                })
            }
        };
        let unchanged = |earlier: &&Self| {
            earlier.config.ranker == config.ranker
                && earlier.config.ranker_worker == config.ranker_worker
                && earlier.config.runtime == config.runtime
                && earlier.config.device == config.device
        };
        let rankers = match before.filter(unchanged) {
            Some(earlier) => earlier.rankers.clone(),
            None => slot::<dyn Ranker>(
                home,
                starter,
                starting(config.ranker.package(), config.ranker_worker.as_ref()),
                |worker| Arc::new(worker),
            ),
        };
        let converters = paced(home, converter, &config.tuning, before);
        Self { config, fault, local, encoders, rankers, converters, tried: home.clock.now() }
    }

    pub(crate) fn converter(&self) -> Arc<dyn Converter> {
        let unread: BTreeSet<String> = self.config.tuning.unread_kinds().into_iter().map(str::to_owned).collect();
        let held = Arc::clone(&self.converters);
        Arc::new(Chooser::new(held, unread))
    }

    pub(crate) fn lending(&self, name: &str) -> Lending {
        if !self.config.collections.contains_key(name) {
            return Lending::Gone(REMOVED);
        }
        self.encoders.clone().map_or(Lending::Gone(UNSET), Lending::Slot)
    }

    pub(crate) fn sound(&self) -> Result<(), Fault> {
        self.fault.as_ref().map_or(Ok(()), |fault| Err(Fault::Failed(fault.clone())))
    }

    pub(crate) fn held(&self, home: &Home) -> Result<Vec<Described>, Fault> {
        let mut held = Vec::new();
        for name in home.stores()? {
            if !self.config.collections.contains_key(&name) {
                held.push(held_store(home, &name)?);
            }
        }
        Ok(held)
    }

    pub(crate) fn learned(&self, scopes: &[Scope], reach: &Granted) -> Learned {
        let encoded = |scope: &Scope| scope.collection.snapshot().parts().iter().any(|part| !part.vectors.is_empty());
        let meaning = match &self.encoders {
            None => Offer::Off,
            Some(slot) if scopes.iter().any(encoded) => slot.offer(reach),
            Some(_) => Offer::Unready(UNENCODED.to_owned()),
        };
        Learned { meaning, ranking: self.rankers.as_ref().map_or(Offer::Off, |slot| slot.offer(reach)) }
    }

    pub(crate) fn scoped(&self, names: &[String], reach: &Granted) -> Result<Scoped, Fault> {
        let known: Vec<&str> =
            self.config.collections.keys().filter(|name| reach.admits(name)).map(String::as_str).collect();
        if let Some(name) = names.iter().find(|name| !known.contains(&name.as_str())) {
            return Err(unknown(name, &known));
        }
        let mut scoped = Scoped::default();
        let chosen = |name: &&String| (names.is_empty() || names.contains(name)) && reach.admits(name);
        for (name, local) in self.local.iter().filter(|(name, _)| chosen(name)) {
            match local {
                Ok(local) => {
                    scoped.scopes.push(Scope { name: name.clone(), collection: Arc::clone(&local.collection) });
                    scoped.held.push(Arc::clone(local));
                }
                Err(fault) => scoped.broken.push(Broken { name: name.clone(), fault: fault.clone() }),
            }
        }
        for (name, origin) in self.config.collections.iter().filter(|(name, _)| chosen(name)) {
            if let Origin::Remote(remote) = origin {
                scoped.distant.push(Distant { name: name.clone(), remote: remote.clone() });
            }
        }
        Ok(scoped)
    }

    pub(crate) fn folder(&self, name: &str) -> PathBuf {
        self.config.collections.get(name).and_then(Origin::folder).map_or_default(Path::to_path_buf)
    }

    pub(crate) fn source(&self, name: &str) -> String {
        self.folder(name).to_string_lossy().into_owned()
    }

    pub(crate) fn faulty(&self, broken: &Broken) -> Described {
        Described {
            name: broken.name.clone(),
            source: self.source(&broken.name),
            fault: Some(broken.fault.to_string()),
            ..Described::default()
        }
    }
}

fn slot<M: Running + ?Sized + 'static>(
    home: &Home,
    starter: &Starter,
    starting: Option<Starting>,
    shared: fn(Worker) -> Arc<M>,
) -> Option<Arc<ModelSlot<M>>> {
    let slot = |ready: Starting| {
        let remote = ready.remote();
        let start: Start<M> = Arc::new(move || ready.start(remote.as_ref()).map(shared));
        ModelSlot::new(start, Arc::clone(&home.clock), Arc::clone(starter))
    };
    starting.map(slot)
}

fn open(home: &Home, store: &Path, helpers: &Arc<dyn Helpers>) -> Result<Local, Fault> {
    let lock = Lock::hold(store)?;
    let collection = Collection::open(Arc::clone(&home.files), Arc::clone(&home.clock), store, Arc::clone(helpers))?;
    Ok(Local { collection: Arc::new(collection), survey: PageSurvey::default(), _lock: lock })
}

fn held_store(home: &Home, name: &str) -> Result<Described, Fault> {
    let source = stored_source(home, name)?.unwrap_or_default();
    let again = if source.is_empty() {
        format!("add it again under its name and source with `sift add {name} FOLDER`")
    } else {
        format!("add it again under its name and source with `sift add {name} {source}`")
    };
    let folder = home.store(name);
    let fault = format!("held, named by no collection: {again}, or delete the folder {}", folder.display());
    Ok(Described { name: name.to_owned(), source, fault: Some(fault), ..Described::default() })
}
