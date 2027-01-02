use std::io::{self, Read};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvError, SyncSender, sync_channel};

use sift_core::time::Clock;
use sift_model::checks::CheckRecords;
use sift_proto::stream::receive;
use sift_proto::worker::{ModelLoad, SIGN_EVERY, WorkerNews, WorkerOrder};
use sift_sched::pool::{cores, spawned};
use sift_store::files::Files;

use crate::session::Runtime;
use crate::session::shapes_met::AsideTold;
use crate::work::held::{MOST_MODELS_HELD, ModelOpening};
pub use crate::work::news_out::NewsOut;
use crate::work::orders::{LoadDone, WorkerLoop, WorkerTools, hear_picture, micros};
use crate::work::pictures::{PictureDone, PictureHands, PictureHearing, PictureMeans};
use crate::work::signs::WorkSigns;

pub const ORDERS_AHEAD: usize = 64;

enum WorkerHeard {
    Order(WorkerOrder),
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

fn hear(mut input: impl Read, heard: &SyncSender<WorkerHeard>) {
    loop {
        let next = match receive::<WorkerOrder>(&mut input) {
            Ok(Some(order)) => WorkerHeard::Order(order),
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
        let opened = opening.opened(&load);
        let took = micros(means.clock.now().since(began));
        if heard.send(WorkerHeard::Opened(Box::new(LoadDone { load, opened, micros: took, told }))).is_err() {
            return;
        }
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
    let orders = hearing.clone();
    let reading = spawned("sift-model-orders", move || hear(input, &orders))?;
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
    let mut worker = WorkerLoop::new(WorkerTools { out: means.out, clock: means.clock, signs, loads, pictures });
    let served = loop {
        let obeyed = match heard.recv() {
            Ok(WorkerHeard::Order(order)) => worker.obey(order),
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
    drop((reading, opening, signing));
    served
}
