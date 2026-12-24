use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::worker::{Program, RemoteWorker, Worker};
use sift_encode::{Encoder, Ranker, Running, WorkerPatience};
use sift_model::libraries::ModelRoute;
use sift_model::package::{Package, Trust};
use sift_tls::trust::Trusted;

use crate::access::Granted;
use crate::certificate::{PemFile, vouching};
use crate::config::{Config, ModelChoice, WorkerAt};
use crate::fault::Fault;
use crate::home::Home;
use crate::model::{Anew, MODEL_LOADING, ModelSlot, Start, Stationed};
use crate::routes::{Routed, routed, supplied};
use crate::starter::Starter;

const WORKER_ANSWER: Duration = Duration::from_mins(10);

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

    fn start(&self, remote: Option<&RemoteWorker>) -> Result<Routed<Worker>, Fault> {
        let deadline = Deadline::within(self.home.clock.as_ref(), MODEL_LOADING);
        let package = Package::open(self.home.files.as_ref(), &self.folder, Trust::Contents, deadline)?;
        let patience = WorkerPatience { clock: Arc::clone(&self.home.clock), most: WORKER_ANSWER };
        if let (Some(remote), Some(at)) = (remote, &self.worker) {
            let trusted = at.trusted(&self.home)?;
            return Ok(Routed { worker: remote.joined(&package, &trusted, &patience)?, note: None });
        }
        let set = self.program.route;
        let named = self.program.runtime.clone();
        let runtime = named.map_or_else(|| supplied(&self.home, ModelRoute::Cpu), |folder| Ok(Some(folder)))?;
        routed(set, &|route| {
            let libraries = supplied(&self.home, route)?;
            if route != set && route != ModelRoute::Cpu && libraries.is_none() {
                return Ok(None);
            }
            let program = Program { route, runtime: runtime.clone(), libraries, ..self.program.clone() };
            Ok(Some(Worker::start(&program, &package, &self.folder, &patience)?))
        })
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
        let start: Start<M> = Arc::new(move || {
            let Routed { worker, note } = ready.start(remote.as_ref())?;
            Ok(Stationed { model: shared(worker), note })
        });
        ModelSlot::new(start, Arc::clone(&home.clock), Arc::clone(starter))
    };
    starting.map(slot)
}

pub(crate) struct ModelSlots {
    pub(crate) encoders: Option<Arc<ModelSlot<dyn Encoder>>>,
    pub(crate) rankers: Option<Arc<ModelSlot<dyn Ranker>>>,
}

#[derive(Clone, Copy)]
pub(crate) struct Earlier<'a> {
    pub(crate) config: &'a Config,
    pub(crate) models: &'a ModelSlots,
}

impl ModelSlots {
    pub(crate) fn build(
        home: &Home,
        program: &Program,
        starter: &Starter,
        config: &Config,
        before: Option<Earlier<'_>>,
    ) -> Self {
        let configured =
            Program { runtime: config.runtime.clone(), route: config.route.unwrap_or_default(), ..program.clone() };
        let starting = |site: &ModelSite<'_>| {
            site.model.package().map(|folder| Starting {
                home: home.clone(),
                program: configured.clone(),
                folder: folder.clone(),
                worker: site.remote(),
            })
        };
        let alike =
            before.filter(|Earlier { config: held, .. }| held.runtime == config.runtime && held.route == config.route);
        let (encoding, ranking) = (ModelSite::encoding(config), ModelSite::ranking(config));
        Self {
            encoders: alike.filter(|earlier| ModelSite::encoding(earlier.config) == encoding).map_or_else(
                || slot::<dyn Encoder>(home, starter, starting(&encoding), |worker| Arc::new(worker)),
                |earlier| earlier.models.encoders.clone(),
            ),
            rankers: alike.filter(|earlier| ModelSite::ranking(earlier.config) == ranking).map_or_else(
                || slot::<dyn Ranker>(home, starter, starting(&ranking), |worker| Arc::new(worker)),
                |earlier| earlier.models.rankers.clone(),
            ),
        }
    }

    pub(crate) fn renew(&self, anew: Anew) {
        if let Some(slot) = &self.encoders {
            slot.renew(anew);
        }
        if let Some(slot) = &self.rankers {
            slot.renew(anew);
        }
    }

    pub(crate) fn rest(&self, idle: Duration) {
        if let Some(slot) = &self.encoders {
            slot.rest(idle);
        }
        if let Some(slot) = &self.rankers {
            slot.rest(idle);
        }
    }

    pub(crate) fn news(&self, reach: &Granted) -> Vec<String> {
        if !matches!(reach, Granted::Everything) {
            return Vec::new();
        }
        let encoder = self.encoders.as_ref().and_then(|slot| slot.news()).map(|note| format!("the model is {note}"));
        let ranker = self.rankers.as_ref().and_then(|slot| slot.news()).map(|note| format!("the ranker is {note}"));
        encoder.into_iter().chain(ranker).collect()
    }
}
