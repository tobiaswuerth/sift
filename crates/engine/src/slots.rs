use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::worker::{Program, RemoteWorker, Worker};
use sift_encode::{Encoder, Ranker, Running, WorkerPatience};
use sift_model::libraries::ModelRoute;
use sift_model::package::{Package, Trust};

use crate::access::Granted;
use crate::config::{Config, ModelChoice, WorkerAt};
use crate::fault::Fault;
use crate::home::Home;
use crate::model::{Anew, MODEL_LOADING, ModelSlot, Start, Stationed};
use crate::routes::{Routed, routed, supplied};
use crate::starter::Starter;

const WORKER_ANSWER: Duration = Duration::from_mins(10);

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

    fn start(&self, remote: Option<&RemoteWorker>) -> Result<Routed<Worker>, Fault> {
        let deadline = Deadline::within(self.home.clock.as_ref(), MODEL_LOADING);
        let package = Package::open(self.home.files.as_ref(), &self.folder, Trust::Contents, deadline)?;
        let patience = WorkerPatience { clock: Arc::clone(&self.home.clock), most: WORKER_ANSWER };
        if let Some(remote) = remote {
            return Ok(Routed { worker: remote.joined(&package, &patience)?, note: None });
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
        let starting = |choice: &ModelChoice, worker: Option<&WorkerAt>| {
            choice.package().map(|folder| Starting {
                home: home.clone(),
                program: configured.clone(),
                folder: folder.clone(),
                worker: worker.cloned(),
            })
        };
        let alike =
            before.filter(|Earlier { config: held, .. }| held.runtime == config.runtime && held.route == config.route);
        let encoding =
            alike.filter(|Earlier { config: held, .. }| held.model == config.model && held.worker == config.worker);
        let ranking = alike.filter(|Earlier { config: held, .. }| {
            held.ranker == config.ranker && held.ranker_worker == config.ranker_worker
        });
        Self {
            encoders: encoding.map_or_else(
                || {
                    slot::<dyn Encoder>(home, starter, starting(&config.model, config.worker.as_ref()), |worker| {
                        Arc::new(worker)
                    })
                },
                |earlier| earlier.models.encoders.clone(),
            ),
            rankers: ranking.map_or_else(
                || {
                    slot::<dyn Ranker>(
                        home,
                        starter,
                        starting(&config.ranker, config.ranker_worker.as_ref()),
                        |worker| Arc::new(worker),
                    )
                },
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
