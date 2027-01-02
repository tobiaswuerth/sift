use std::convert::Infallible;
use std::io::{self, Read};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvError, SyncSender, TryRecvError, sync_channel};

use sift_core::time::Clock;
use sift_model::checks::CheckRecords;
use sift_proto::stream::receive;
use sift_proto::worker::{ModelLoad, SIGN_EVERY, WorkerNews, WorkerOrder};
use sift_sched::pool::{cores, spawned};
use sift_start::await_end;
use sift_store::files::Files;

use crate::session::Runtime;
use crate::session::shapes_met::AsideTold;
use crate::work::answering::{CallDesk, micros};
use crate::work::held::MOST_MODELS_HELD;
use crate::work::keeping::ModelOpening;
pub use crate::work::news_out::NewsOut;
use crate::work::opening::open_model;
use crate::work::orders::{LoadDone, WorkerLoop, WorkerTools, end_model, hear_picture};
use crate::work::pictures::{PictureDone, PictureHands, PictureHearing, PictureMeans};
use crate::work::search_lane::{LaneBroke, LaneNews, LaneOpened, SearchLane, serve_searches};
use crate::work::signs::WorkSigns;

pub const ORDERS_AHEAD: usize = 64;

enum WorkerHeard {
    Order(WorkerOrder),
    Broke(Box<LaneBroke>),
    Opened(Box<LoadDone>),
    Pictured(Box<PictureDone>),
    Closed,
    Broken(io::Error),
}

pub struct WorkerMeans {
    pub runtime: Runtime,
    pub providers: PathBuf,
    pub files: Arc<dyn Files>,
    pub clock: Arc<dyn Clock>,
    pub checks: Option<Arc<CheckRecords>>,
    pub out: Arc<NewsOut>,
    pub pictures: PictureMeans,
}

fn passed(order: WorkerOrder, searches: &SearchLane) -> io::Result<Option<WorkerOrder>> {
    if let WorkerOrder::Call(call) = order {
        return Ok(searches.offer(call)?.map(WorkerOrder::Call));
    }
    Ok(Some(order))
}

fn hear(mut input: impl Read, searches: &SearchLane, heard: &SyncSender<WorkerHeard>) {
    loop {
        let received = receive::<WorkerOrder>(&mut input);
        let next = match received.and_then(|order| order.map(|order| passed(order, searches)).transpose()) {
            Ok(Some(Some(order))) => WorkerHeard::Order(order),
            Ok(Some(None)) => continue,
            Ok(None) => WorkerHeard::Closed,
            Err(error) => WorkerHeard::Broken(error),
        };
        let over = !matches!(&next, WorkerHeard::Order(order) if *order != WorkerOrder::Bye);
        if heard.send(next).is_err() || over {
            return;
        }
    }
}

fn load_on(means: &WorkerMeans, signs: &WorkSigns, loads: &Receiver<ModelLoad>, heard: &SyncSender<WorkerHeard>) {
    while let Ok(load) = loads.recv() {
        let began = means.clock.now();
        let told = AsideTold::default();
        let opening = ModelOpening {
            runtime: &means.runtime.telling(&told),
            providers: &means.providers,
            files: means.files.as_ref(),
            clock: means.clock.as_ref(),
            checks: means.checks.as_deref(),
            signs,
        };
        let opened = open_model(&opening, &load);
        let took = micros(means.clock.now().since(began));
        if heard.send(WorkerHeard::Opened(Box::new(LoadDone { load, opened, micros: took, told }))).is_err() {
            return;
        }
    }
}

struct SearchesServed {
    lane: SearchLane,
    over: Receiver<Infallible>,
}

impl SearchesServed {
    fn begun(desk: CallDesk, heard: SyncSender<WorkerHeard>) -> io::Result<Self> {
        let (LaneOpened { lane, waiting }, (ending, over)) = (SearchLane::opened(), sync_channel(1));
        let answering = move || {
            let told = |news| match news {
                LaneNews::Broke(broke) => WorkerHeard::Broke(Box::new(broke)),
                LaneNews::Untold(error) => WorkerHeard::Broken(error),
            };
            serve_searches(&waiting, &desk, &|news| heard.send(told(news)).is_ok());
            drop((heard, desk, ending));
        };
        spawned("sift-model-searches", answering).map(|_running| Self { lane, over })
    }

    fn end(&self, clock: &dyn Clock) {
        self.lane.close();
        await_end(clock, &mut || self.over.try_recv() == Err(TryRecvError::Empty));
    }
}

fn sign_on(signs: &WorkSigns, out: &NewsOut, clock: &dyn Clock, over: &AtomicBool) {
    while !over.load(Ordering::SeqCst) {
        clock.rest(SIGN_EVERY);
        let told = signs.sign().map_or(Ok(()), |sign| out.tell(&WorkerNews::Sign(sign)));
        if told.is_err() {
            return;
        }
    }
}

pub fn serve(input: impl Read + Send + 'static, means: WorkerMeans) -> io::Result<()> {
    let (hearing, heard) = sync_channel(ORDERS_AHEAD);
    let (loads, loading) = sync_channel(MOST_MODELS_HELD);
    let (signs, over) = (Arc::new(WorkSigns::default()), Arc::new(AtomicBool::new(false)));
    let desk = CallDesk { out: Arc::clone(&means.out), clock: Arc::clone(&means.clock), signs: Arc::clone(&signs) };
    let searching = SearchesServed::begun(desk.clone(), hearing.clone())?;
    let (orders, offering, searches) = (hearing.clone(), searching.lane.clone(), searching.lane.clone());
    let reading = spawned("sift-model-orders", move || hear(input, &offering, &orders))?;
    let loader = WorkerMeans {
        runtime: means.runtime.clone(),
        providers: means.providers.clone(),
        files: Arc::clone(&means.files),
        clock: Arc::clone(&means.clock),
        checks: means.checks.clone(),
        out: Arc::clone(&means.out),
        pictures: means.pictures.clone(),
    };
    let making = hearing.clone();
    let hearing_made: PictureHearing = Arc::new(move |done| drop(making.send(WorkerHeard::Pictured(Box::new(done)))));
    let (load_signs, sign_signs) = (Arc::clone(&signs), Arc::clone(&signs));
    let opening = spawned("sift-model-loads", move || load_on(&loader, &load_signs, &loading, &hearing))?;
    let (out, clock, stopped) = (Arc::clone(&means.out), Arc::clone(&means.clock), Arc::clone(&over));
    let signing = spawned("sift-model-signs", move || sign_on(&sign_signs, &out, clock.as_ref(), &stopped))?;
    let pictures = PictureHands::new(cores(), means.pictures, hearing_made);
    let mut worker = WorkerLoop::new(WorkerTools { desk, loads, searches, pictures });
    let served = loop {
        let obeyed = match heard.recv() {
            Ok(WorkerHeard::Order(order)) => worker.obey(order),
            Ok(WorkerHeard::Broke(broke)) => end_model(&mut worker, *broke).map(ControlFlow::Continue),
            Ok(WorkerHeard::Opened(done)) => worker.settle(*done).map(ControlFlow::Continue),
            Ok(WorkerHeard::Pictured(done)) => hear_picture(&mut worker, *done).map(ControlFlow::Continue),
            Ok(WorkerHeard::Closed) | Err(RecvError) => Ok(ControlFlow::Break(())),
            Ok(WorkerHeard::Broken(error)) => Err(error),
        };
        match obeyed {
            Ok(ControlFlow::Continue(())) => {}
            Ok(ControlFlow::Break(())) => break Ok(()),
            Err(error) => break Err(error),
        }
    };
    over.store(true, Ordering::SeqCst);
    drop(worker);
    drop((reading, opening, signing, heard));
    searching.end(means.clock.as_ref());
    served
}
