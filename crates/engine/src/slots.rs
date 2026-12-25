use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Helpers;
use sift_core::time::Deadline;
use sift_encode::reader::PageWorker;
use sift_encode::worker::{Program, RemoteWorker, Worker};
use sift_encode::{Encoder, LOADING, PageReader, Ranker, Running, WorkerFault, WorkerPatience};
use sift_model::formula::Purpose;
use sift_model::libraries::ModelRoute;
use sift_model::package::{Package, Trust};
use sift_model::reading_folder::ReadingFolder;
use sift_tls::trust::Trusted;

use crate::access::Granted;
use crate::certificate::{PemFile, vouching};
use crate::config::{Config, ModelChoice, WorkerAt};
use crate::fault::Fault;
use crate::home::Home;
use crate::launcher::ReaderLauncher;
use crate::model::{Anew, MODEL_LOADING, ModelSlot, Start, Stationed, require_kind};
use crate::routes::{Routed, routed, supplied};
use crate::starter::Starter;

const WORKER_ANSWER: Duration = LOADING.saturating_add(Duration::from_mins(1));

pub(crate) struct Outfit<'a> {
    pub(crate) program: &'a Program,
    pub(crate) converter: &'a Path,
    pub(crate) starter: &'a Starter,
    pub(crate) launcher: &'a Arc<dyn ReaderLauncher>,
    pub(crate) helpers: &'a Arc<dyn Helpers>,
}

#[derive(Clone)]
struct RemoteAt {
    worker: WorkerAt,
    certificate: Option<PathBuf>,
}

#[derive(PartialEq, Eq)]
struct ModelSite<'a> {
    model: &'a ModelChoice,
    worker: Option<&'a WorkerAt>,
    certificate: Option<&'a PathBuf>,
}

impl<'a> ModelSite<'a> {
    const fn encoding(config: &'a Config) -> Self {
        let certificate = config.worker_certificate.as_ref();
        Self { model: &config.model, worker: config.worker.as_ref(), certificate }
    }

    const fn ranking(config: &'a Config) -> Self {
        let certificate = config.ranker_certificate.as_ref();
        Self { model: &config.ranker, worker: config.ranker_worker.as_ref(), certificate }
    }

    const fn reading(config: &'a Config) -> Self {
        let certificate = config.reader_certificate.as_ref();
        Self { model: &config.reader, worker: config.reader_worker.as_ref(), certificate }
    }

    fn remote(&self) -> Option<RemoteAt> {
        self.worker.map(|worker| RemoteAt { worker: worker.clone(), certificate: self.certificate.cloned() })
    }
}

impl RemoteAt {
    fn trusted(&self, home: &Home) -> Result<Trusted, Fault> {
        let Some(file) = &self.certificate else { return Trusted::platform().map_err(Fault::refused) };
        let role = format!("the certificate named for the model worker {}", self.worker.address);
        vouching(home, &PemFile { role: &role, file })
    }
}

struct Starting {
    home: Home,
    program: Program,
    folder: PathBuf,
    worker: Option<RemoteAt>,
}

impl Starting {
    fn remote(&self) -> Option<RemoteWorker> {
        self.worker.as_ref().map(|at| RemoteWorker::new(&at.worker.address, at.worker.token.as_str()))
    }

    fn package(&self) -> Result<Package, Fault> {
        let deadline = Deadline::within(self.home.clock.as_ref(), MODEL_LOADING);
        Ok(Package::open(self.home.files.as_ref(), &self.folder, Trust::Contents, deadline)?)
    }

    fn patience(&self) -> WorkerPatience {
        WorkerPatience { clock: Arc::clone(&self.home.clock), most: WORKER_ANSWER }
    }

    fn worker(&self, kind: Purpose, remote: Option<&RemoteWorker>) -> Result<Routed<Worker>, Fault> {
        let (package, patience) = (self.package()?, self.patience());
        require_kind(&package, kind)?;
        if let (Some(remote), Some(at)) = (remote, &self.worker) {
            let trusted = at.trusted(&self.home)?;
            return Ok(Routed { worker: remote.joined(&package, &trusted, &patience)?, note: None });
        }
        self.launched(&|program| Worker::start(program, &package, &self.folder, &patience))
    }

    fn reader(
        &self,
        launcher: &dyn ReaderLauncher,
        remote: Option<&RemoteWorker>,
    ) -> Result<Stationed<dyn PageReader>, Fault> {
        let (files, patience) = (self.home.files.as_ref(), self.patience());
        let deadline = Deadline::within(self.home.clock.as_ref(), MODEL_LOADING);
        let model = ReadingFolder::open(files, &self.folder, Trust::Name, deadline)?;
        if let (Some(remote), Some(at)) = (remote, &self.worker) {
            let worker = PageWorker::joined(remote, &model, &at.trusted(&self.home)?, &patience)?;
            return Ok(Stationed { model: Arc::new(worker), note: None });
        }
        let launch = |program: &Program| launcher.launch(program, &model, &patience);
        let Routed { worker, note } = self.launched(&launch)?;
        Ok(Stationed { model: worker, note })
    }

    fn launched<W>(&self, launch: &dyn Fn(&Program) -> Result<W, WorkerFault>) -> Result<Routed<W>, Fault> {
        let set = self.program.route;
        let named = self.program.runtime.clone();
        let runtime = named.map_or_else(|| supplied(&self.home, ModelRoute::Cpu), |folder| Ok(Some(folder)))?;
        routed(set, &|route| {
            let own = route == ModelRoute::Cpu && self.program.runtime.is_some();
            let libraries = if own { None } else { supplied(&self.home, route)? };
            if route != set && route != ModelRoute::Cpu && libraries.is_none() {
                return Ok(None);
            }
            Ok(Some(launch(&Program { route, runtime: runtime.clone(), libraries, ..self.program.clone() })?))
        })
    }
}

struct Bench<'a> {
    home: &'a Home,
    outfit: &'a Outfit<'a>,
    program: Program,
}

impl Bench<'_> {
    fn starting(&self, site: &ModelSite<'_>) -> Option<Starting> {
        site.model.package().map(|folder| Starting {
            home: self.home.clone(),
            program: self.program.clone(),
            folder: folder.clone(),
            worker: site.remote(),
        })
    }

    fn slot<M: Running + ?Sized + 'static>(&self, start: Start<M>) -> Arc<ModelSlot<M>> {
        ModelSlot::new(start, Arc::clone(&self.home.clock), Arc::clone(self.outfit.starter))
    }

    fn working<M: Running + ?Sized + 'static>(
        &self,
        ready: Starting,
        kind: Purpose,
        shared: fn(Worker) -> Arc<M>,
    ) -> Arc<ModelSlot<M>> {
        let remote = ready.remote();
        self.slot(Arc::new(move || {
            let Routed { worker, note } = ready.worker(kind, remote.as_ref())?;
            Ok(Stationed { model: shared(worker), note })
        }))
    }

    fn reading(&self, ready: Starting) -> Arc<ModelSlot<dyn PageReader>> {
        let (launcher, remote) = (Arc::clone(self.outfit.launcher), ready.remote());
        self.slot(Arc::new(move || ready.reader(launcher.as_ref(), remote.as_ref())))
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Tending {
    Renewing(Anew),
    Resting(Duration),
}

pub(crate) struct ModelSlots {
    pub(crate) encoders: Option<Arc<ModelSlot<dyn Encoder>>>,
    pub(crate) rankers: Option<Arc<ModelSlot<dyn Ranker>>>,
    pub(crate) readers: Option<Arc<ModelSlot<dyn PageReader>>>,
}

#[derive(Clone, Copy)]
pub(crate) struct Earlier<'a> {
    pub(crate) config: &'a Config,
    pub(crate) models: &'a ModelSlots,
}

impl ModelSlots {
    pub(crate) fn build(home: &Home, outfit: &Outfit<'_>, config: &Config, before: Option<Earlier<'_>>) -> Self {
        let route = config.route.unwrap_or_default();
        let (runtime, threads) = (config.runtime.clone(), config.threads);
        let program = Program { runtime, route, threads, ..outfit.program.clone() };
        let bench = Bench { home, outfit, program };
        let run_by = |held: &Config| (held.runtime.clone(), held.route, held.threads);
        let alike = before.filter(|earlier| run_by(earlier.config) == run_by(config));
        let (encoding, ranking) = (ModelSite::encoding(config), ModelSite::ranking(config));
        let reading = ModelSite::reading(config);
        Self {
            encoders: alike.filter(|earlier| ModelSite::encoding(earlier.config) == encoding).map_or_else(
                || {
                    bench
                        .starting(&encoding)
                        .map(|ready| bench.working::<dyn Encoder>(ready, Purpose::Embedding, |worker| Arc::new(worker)))
                },
                |earlier| earlier.models.encoders.clone(),
            ),
            rankers: alike.filter(|earlier| ModelSite::ranking(earlier.config) == ranking).map_or_else(
                || {
                    bench
                        .starting(&ranking)
                        .map(|ready| bench.working::<dyn Ranker>(ready, Purpose::Ranking, |worker| Arc::new(worker)))
                },
                |earlier| earlier.models.rankers.clone(),
            ),
            readers: alike.filter(|earlier| ModelSite::reading(earlier.config) == reading).map_or_else(
                || bench.starting(&reading).map(|ready| bench.reading(ready)),
                |earlier| earlier.models.readers.clone(),
            ),
        }
    }

    pub(crate) fn tend(&self, tending: Tending) {
        tend(self.encoders.as_ref(), tending);
        tend(self.rankers.as_ref(), tending);
        tend(self.readers.as_ref(), tending);
    }

    pub(crate) fn news(&self, reach: &Granted) -> Vec<String> {
        if !matches!(reach, Granted::Everything) {
            return Vec::new();
        }
        let encoder = self.encoders.as_ref().and_then(|slot| slot.news()).map(|note| format!("the model is {note}"));
        let ranker = self.rankers.as_ref().and_then(|slot| slot.news()).map(|note| format!("the ranker is {note}"));
        let reader = self.readers.as_ref().and_then(|slot| slot.news()).map(|note| format!("the reader is {note}"));
        encoder.into_iter().chain(ranker).chain(reader).collect()
    }
}

fn tend<M: Running + ?Sized + 'static>(slot: Option<&Arc<ModelSlot<M>>>, tending: Tending) {
    match (slot, tending) {
        (Some(slot), Tending::Renewing(anew)) => slot.renew(anew),
        (Some(slot), Tending::Resting(idle)) => slot.rest(idle),
        (None, _) => {}
    }
}
