use std::io::{self, PipeReader, PipeWriter};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_infer::session::Runtime;
use sift_infer::work::pictures::PictureMeans;
use sift_infer::work::serving::{NewsOut, WorkerMeans, serve};
use sift_infer::work::signs::WorkSigns;
use sift_model::formula::RECIPE_FILE;
use sift_proto::calls::CallWork;
use sift_proto::stream::{receive, send};
use sift_proto::worker::{CallAt, LoadAt, MOST_SIGNED, ModelKind, WorkerNews, WorkerOrder, WorkerSign};
use sift_store::disk::Disk;
use sift_store::files::Files;
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;
use sift_testkit::memory::{Memory, stalled_read};
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::rig::{model, model_folder};
use crate::session::runtime;
use crate::talk::{HELD, called, graph_form, loading};

pub(crate) const WAIT: Duration = Duration::from_secs(8);
pub(crate) const WORKER_THREAD: &str = "worker-under-test";
pub(crate) const LOADER_THREAD: &str = "sift-model-loads";
const PROVIDERS: &str = "providers";

fn still() -> Arc<dyn Clock> {
    Arc::new(Still::default())
}

struct Armed {
    thread: &'static str,
    looks: u32,
}

pub(crate) struct Paced {
    still: Still,
    ticks: Mutex<Receiver<()>>,
    armed: Mutex<Option<Armed>>,
    reached: Sender<()>,
    pub(crate) release: Latch,
}

impl Clock for Paced {
    fn now(&self) -> Moment {
        let here = std::thread::current();
        let mut armed = locked(&self.armed);
        let held = armed.as_mut().filter(|armed| here.name() == Some(armed.thread)).is_some_and(|armed| {
            armed.looks = armed.looks.saturating_sub(1);
            armed.looks == 0
        });
        if held {
            *armed = None;
            drop(armed);
            assert_eq!(self.reached.send(()), Ok(()));
            assert!(!self.release.closed_after(WAIT), "never released");
        }
        self.still.now()
    }

    fn rest(&self, _span: Duration) {
        if std::thread::current().name() == Some(WORKER_THREAD) {
            self.release.release();
            return std::thread::yield_now();
        }
        if locked(&self.ticks).recv().is_err() {
            std::thread::yield_now();
        }
    }
}

pub(crate) struct Paced0 {
    pub(crate) clock: Arc<Paced>,
    pub(crate) ticks: Sender<()>,
    pub(crate) reached: Receiver<()>,
    pub(crate) to: PipeWriter,
    from: PipeReader,
    served: JoinHandle<io::Result<()>>,
}

pub(crate) struct WorkerEnd {
    pub(crate) told: Vec<WorkerNews>,
    pub(crate) served: io::Result<()>,
}

pub(crate) struct UnheardEnd {
    pub(crate) reached: Receiver<()>,
    pub(crate) served: io::Result<()>,
}

impl Paced0 {
    pub(crate) fn begun() -> Result<Self, Box<dyn std::error::Error>> {
        Self::over(runtime()?.clone(), PathBuf::from(PROVIDERS))
    }

    pub(crate) fn over(runtime: Runtime, providers: PathBuf) -> Result<Self, Box<dyn std::error::Error>> {
        Self::on(runtime, providers, Arc::new(Disk::from(still())))
    }

    fn on(runtime: Runtime, providers: PathBuf, files: Arc<dyn Files>) -> Result<Self, Box<dyn std::error::Error>> {
        let (ticks, ticked) = channel();
        let (reached, told) = channel();
        let clock = Arc::new(Paced {
            still: Still::default(),
            ticks: Mutex::new(ticked),
            armed: Mutex::new(None),
            reached,
            release: Latch::default(),
        });
        let (input, to) = io::pipe()?;
        let (from, output) = io::pipe()?;
        let shared: Arc<dyn Clock> = Arc::<Paced>::clone(&clock);
        let means = WorkerMeans {
            runtime,
            providers,
            files,
            clock: shared,
            checks: None,
            out: Arc::new(NewsOut::new(Box::new(output))),
            pictures: PictureMeans::threads(),
        };
        let served = std::thread::Builder::new().name(WORKER_THREAD.to_owned()).spawn(move || serve(input, means))?;
        Ok(Self { clock, ticks, reached: told, to, from, served })
    }

    pub(crate) fn hold(&self, thread: &'static str, looks: u32) {
        *locked(&self.clock.armed) = Some(Armed { thread, looks });
    }

    pub(crate) fn hear(&mut self) -> Result<WorkerNews, Box<dyn std::error::Error>> {
        Ok(receive(&mut self.from)?.ok_or("no news")?)
    }

    pub(crate) fn told_until_its_end(self) -> Result<Vec<WorkerNews>, Box<dyn std::error::Error>> {
        let Self { ticks, to, served, mut from, .. } = self;
        drop(to);
        served.join().map_err(|_broke| "the worker broke off")??;
        drop(ticks);
        let mut told = Vec::new();
        while let Some(news) = receive(&mut from)? {
            told.push(news);
        }
        Ok(told)
    }

    pub(crate) fn heard_until_it_ends_by_itself(self) -> Result<WorkerEnd, Box<dyn std::error::Error>> {
        let Self { ticks, to, served, mut from, .. } = self;
        let hearing = std::thread::spawn(move || {
            let heard = || receive::<WorkerNews>(&mut from).ok().flatten();
            std::iter::from_fn(heard).collect::<Vec<_>>()
        });
        until(|| served.is_finished());
        let served = served.join().map_err(|_broke| "the worker broke off")?;
        drop((ticks, to));
        Ok(WorkerEnd { told: hearing.join().map_err(|_broke| "the hearing broke off")?, served })
    }

    pub(crate) fn unheard_until_it_ends_by_itself(self) -> Result<UnheardEnd, Box<dyn std::error::Error>> {
        let Self { clock, ticks, to, served, from, reached } = self;
        drop(from);
        clock.release.release();
        until(|| served.is_finished());
        drop((ticks, to));
        Ok(UnheardEnd { reached, served: served.join().map_err(|_broke| "the worker broke off")? })
    }

    pub(crate) fn ended(self) -> Tested {
        self.told_until_its_end().map(drop)
    }
}

#[test]
fn a_load_in_progress_is_signed_with_its_step_of_three() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let mut worker = Paced0::begun()?;
    worker.hold(LOADER_THREAD, 2);
    send(&mut worker.to, &loading(4, ModelKind::Embedding, &model_folder(&folder, &package), graph_form(), 0))?;
    worker.reached.recv_timeout(WAIT)?;
    worker.ticks.send(())?;
    let loading_at = vec![LoadAt { model: 4, step: 1, steps: 3, prepares: false }];
    assert_eq!(worker.hear()?, WorkerNews::Sign(WorkerSign { loading: loading_at, running: Vec::new() }));
    worker.clock.release.release();
    assert!(matches!(worker.hear()?, WorkerNews::Loaded { model: 4, .. }));
    worker.ended()
}

#[test]
fn a_call_that_runs_is_signed_with_what_it_has_done() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let mut worker = Paced0::begun()?;
    send(&mut worker.to, &loading(HELD, ModelKind::Embedding, &model_folder(&folder, &package), graph_form(), 0))?;
    assert!(matches!(worker.hear()?, WorkerNews::Loaded { .. }));
    worker.hold(WORKER_THREAD, 1);
    send(&mut worker.to, &called(11, HELD, CallWork::Encode { rows: vec![vec![1, 2]] }))?;
    worker.reached.recv_timeout(WAIT)?;
    worker.ticks.send(())?;
    let running = vec![CallAt { id: 11, done: 0 }];
    assert_eq!(worker.hear()?, WorkerNews::Sign(WorkerSign { loading: Vec::new(), running }));
    worker.clock.release.release();
    assert!(matches!(worker.hear()?, WorkerNews::Answer(answer) if answer.id == 11));
    send(&mut worker.to, &WorkerOrder::Bye)?;
    worker.ended()
}

#[test]
fn news_that_cannot_be_written_ends_the_worker_with_the_error() -> Tested {
    let (input, mut to) = io::pipe()?;
    let (from, output) = io::pipe()?;
    drop(from);
    let means = WorkerMeans {
        runtime: runtime()?.clone(),
        providers: PathBuf::from("providers"),
        files: Arc::new(Disk::from(still())),
        clock: Arc::new(Still::default()),
        checks: None,
        out: Arc::new(NewsOut::new(Box::new(output))),
        pictures: PictureMeans::threads(),
    };
    let served = std::thread::spawn(move || serve(input, means));
    send(&mut to, &crate::talk::hello())?;
    let ended = served.join().map_err(|_broke| "the worker broke off")?;
    assert_eq!(ended.map_err(|error| error.kind()), Err(io::ErrorKind::BrokenPipe));
    Ok(())
}

#[test]
fn a_sign_lists_what_loads_and_runs_and_nothing_once_both_are_over() {
    let signs = WorkSigns::default();
    assert_eq!(signs.sign(), None);
    signs.step(LoadAt { model: 2, step: 1, steps: 3, prepares: false });
    signs.step(LoadAt { model: 2, step: 2, steps: 3, prepares: false });
    signs.advance(7, 4);
    let loading = vec![LoadAt { model: 2, step: 2, steps: 3, prepares: false }];
    let running = vec![CallAt { id: 7, done: 4 }];
    assert_eq!(signs.sign(), Some(WorkerSign { loading: loading.clone(), running }));
    signs.end(7);
    assert_eq!(signs.sign(), Some(WorkerSign { loading, running: Vec::new() }));
    signs.settle(2);
    assert_eq!(signs.sign(), None);
}

#[test]
fn a_load_that_prepares_is_signed_so_at_each_later_step_until_it_is_over() {
    let signs = WorkSigns::default();
    let signed = || signs.sign().map(|sign| sign.loading);
    signs.step(LoadAt { model: 4, step: 1, steps: 3, prepares: false });
    signs.prepare(4);
    assert_eq!(signed(), Some(vec![LoadAt { model: 4, step: 0, steps: 0, prepares: true }]));
    signs.step(LoadAt { model: 4, step: 3, steps: 3, prepares: false });
    assert_eq!(signed(), Some(vec![LoadAt { model: 4, step: 3, steps: 3, prepares: true }]));
    signs.settle(4);
    signs.step(LoadAt { model: 4, step: 1, steps: 3, prepares: false });
    assert_eq!(signed(), Some(vec![LoadAt { model: 4, step: 1, steps: 3, prepares: false }]));
}

#[test]
fn a_sign_holds_no_more_than_its_bound_of_loads_and_calls_and_moves_the_ones_it_holds() -> Tested {
    let signs = WorkSigns::default();
    let most = u32::try_from(MOST_SIGNED)?;
    for each in 0..=most {
        signs.step(LoadAt { model: each, step: 1, steps: 3, prepares: false });
        signs.advance(u64::from(each), 0);
    }
    signs.step(LoadAt { model: 0, step: 3, steps: 3, prepares: false });
    signs.advance(0, 9);
    let sign = signs.sign().ok_or("a sign")?;
    let length = usize::try_from(most)?;
    assert_eq!((sign.loading.len(), sign.running.len()), (length, length));
    assert_eq!(
        (sign.loading.first().map(|load| load.step), sign.running.first().map(|call| call.done)),
        (Some(3), Some(9))
    );
    assert!(sign.loading.iter().all(|load| load.model != most));
    Ok(())
}

#[test]
fn a_load_that_lands_when_its_news_cannot_be_written_ends_the_worker_with_the_error() -> Tested {
    let worker = Paced0::begun()?;
    worker.hold(LOADER_THREAD, 1);
    let Paced0 { clock, ticks, reached, mut to, from, served } = worker;
    let nowhere = std::path::Path::new("no such package");
    send(&mut to, &loading(HELD, ModelKind::Lines, nowhere, graph_form(), 0))?;
    reached.recv_timeout(WAIT)?;
    drop(from);
    clock.release.release();
    let ended = served.join().map_err(|_broke| "the worker broke off")?;
    assert_eq!(ended.map_err(|error| error.kind()), Err(io::ErrorKind::BrokenPipe));
    drop(ticks);
    Ok(())
}

#[test]
fn a_worker_that_ends_while_a_model_is_opened_opens_none_that_waits_behind_it() -> Tested {
    let files = Memory::from(still());
    let name = ContentHash::of(b"a package").to_string();
    let folders = ["first", "second"].map(|one| Path::new(one).join(&name));
    for folder in &folders {
        files.write(&folder.join(RECIPE_FILE), b"no recipe")?;
    }
    let read = ["first", "second"].map(|one| stalled_read(&files.faults, one));
    for one in &read {
        one.end();
    }
    let worker = Paced0::on(runtime()?.clone(), PathBuf::from(PROVIDERS), Arc::new(files))?;
    worker.hold(LOADER_THREAD, 1);
    let Paced0 { clock, ticks, reached, mut to, served, .. } = worker;
    for (model, folder) in (HELD..).zip(&folders) {
        send(&mut to, &loading(model, ModelKind::Embedding, folder, graph_form(), 0))?;
    }
    reached.recv_timeout(WAIT)?;
    drop(to);
    served.join().map_err(|_broke| "the worker broke off")??;
    drop(ticks);
    clock.release.release();
    drop(clock);
    assert_eq!(reached.recv_timeout(WAIT), Err(RecvTimeoutError::Disconnected), "a thread of the worker stays");
    assert_eq!(read.map(|one| one.met()), [true, false]);
    Ok(())
}
