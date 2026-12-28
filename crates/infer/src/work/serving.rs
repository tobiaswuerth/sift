use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::page::DecoderTask;
use sift_core::time::Clock;
use sift_model::checks::CheckRecords;
use sift_proto::calls::{AnswerWork, CallHead, CallWork, CropAsked, ModelAnswer, ModelCall};
use sift_proto::page::Picture;
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelLoad, SIGN_EVERY, VERSION, WorkerNews, WorkerOrder};
use sift_sched::pool::spawned;
use sift_store::files::Files;

use crate::loaded::Loaded;
use crate::session::Runtime;
use crate::work::held::{HeldModel, MOST_MODELS_HELD, ModelOpened, ModelOpening, ModelShelf, WorkFault};
use crate::work::outline::PageOutlines;
use crate::work::signs::WorkSigns;

pub const ORDERS_AHEAD: usize = 64;
const OTHER_VERSION: &str = "the agent speaks another version of the protocol: both come from one release of sift";
const MODEL_NOT_HELD: &str = "the worker does not hold that model";
const OTHER_WORK: &str = "the model does not do the work that was asked of it";
const ONE_CROP: &str = "a decoder takes one crop a call";
const CROP_UNFIT: &str = "the decoder does not take a crop of that size";
const PUT_OUT: &str = "the model was put out before the crop was read";
const LOADS_FULL: &str = "too many models wait to be loaded";

enum WorkerHeard {
    Order(WorkerOrder),
    Opened(Box<LoadDone>),
    Closed,
    Broken(io::Error),
}

struct LoadDone {
    load: ModelLoad,
    opened: Result<ModelOpened, WorkFault>,
    micros: u64,
}

pub struct NewsOut {
    to: Mutex<Box<dyn Write + Send>>,
}

impl NewsOut {
    #[must_use]
    pub fn new(to: Box<dyn Write + Send>) -> Self {
        Self { to: Mutex::new(to) }
    }

    pub fn tell(&self, news: &WorkerNews) -> io::Result<()> {
        send(&mut *locked(&self.to), news)
    }
}

pub struct WorkerMeans {
    pub runtime: Runtime,
    pub providers: PathBuf,
    pub files: Arc<dyn Files>,
    pub clock: Arc<dyn Clock>,
    pub checks: Option<Arc<CheckRecords>>,
    pub out: Arc<NewsOut>,
}

#[derive(Default)]
struct LoadsAhead {
    ahead: u32,
    void: u32,
}

impl LoadsAhead {
    const fn land(&mut self) -> bool {
        self.ahead = self.ahead.saturating_sub(1);
        let void = self.void > 0;
        self.void = self.void.saturating_sub(1);
        void
    }
}

struct WorkerLoop {
    means: WorkerMeans,
    signs: Arc<WorkSigns>,
    shelf: ModelShelf,
    opening: BTreeMap<u32, LoadsAhead>,
    loads: SyncSender<ModelLoad>,
}

struct PagesAsked<'a> {
    model: u32,
    pages: &'a [Picture],
    lines: Option<u32>,
}

fn outlined(shelf: &mut ModelShelf, asked: &PagesAsked<'_>) -> Result<AnswerWork, WorkFault> {
    let PagesAsked { model: layout, pages, lines } = *asked;
    let mut lining = lines.and_then(|model| shelf.take(model).map(|held| (model, held)));
    let read = match (shelf.model(layout), lining.as_mut()) {
        (Some(HeldModel::Layout { outliner, labels }), Some((_, HeldModel::Lines(reader)))) => {
            PageOutlines { outliner, lines: Some(reader), labels }.outlined(pages).map_err(WorkFault::Broke)
        }
        (Some(HeldModel::Layout { outliner, labels }), None) if lines.is_none() => {
            PageOutlines { outliner, lines: None, labels }.outlined(pages).map_err(WorkFault::Broke)
        }
        (Some(HeldModel::Layout { .. }) | None, _) => Err(WorkFault::Odd(MODEL_NOT_HELD.to_owned())),
        (Some(HeldModel::Rows(_) | HeldModel::Lines(_) | HeldModel::Decoder(_)), _) => {
            Err(WorkFault::Odd(OTHER_WORK.to_owned()))
        }
    };
    if let Some((model, held)) = lining {
        shelf.put(model, held);
    }
    Ok(AnswerWork::Outlined { pages: read? })
}

fn rowed(shelf: &mut ModelShelf, model: u32) -> Result<&mut Loaded, WorkFault> {
    let Some(HeldModel::Rows(loaded)) = shelf.model(model) else {
        return Err(WorkFault::Odd(MODEL_NOT_HELD.to_owned()));
    };
    Ok(loaded)
}

fn alone<T: Clone>(crops: &[T]) -> Option<T> {
    if let [crop] = crops { Some(crop.clone()) } else { None }
}

fn hear(mut input: impl Read, heard: &SyncSender<WorkerHeard>) {
    loop {
        let next = match receive::<WorkerOrder>(&mut input) {
            Ok(Some(WorkerOrder::Bye) | None) => WorkerHeard::Closed,
            Ok(Some(order)) => WorkerHeard::Order(order),
            Err(error) => WorkerHeard::Broken(error),
        };
        let over = !matches!(next, WorkerHeard::Order(_));
        if heard.send(next).is_err() || over {
            return;
        }
    }
}

fn micros(span: Duration) -> u64 {
    u64::try_from(span.as_micros()).unwrap_or(u64::MAX)
}

fn load_on(means: &WorkerMeans, signs: &WorkSigns, loads: &Receiver<ModelLoad>, heard: &SyncSender<WorkerHeard>) {
    while let Ok(load) = loads.recv() {
        let began = means.clock.now();
        let opening = ModelOpening {
            runtime: &means.runtime,
            providers: &means.providers,
            files: means.files.as_ref(),
            clock: means.clock.as_ref(),
            checks: means.checks.as_deref(),
            signs,
        };
        let opened = opening.opened(&load);
        let took = micros(means.clock.now().since(began));
        if heard.send(WorkerHeard::Opened(Box::new(LoadDone { load, opened, micros: took }))).is_err() {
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

impl WorkerLoop {
    fn tell(&self, news: &WorkerNews) -> io::Result<()> {
        self.means.out.tell(news)
    }

    fn refuse(&self, call: u64, reason: &str) -> io::Result<()> {
        self.tell(&WorkerNews::Refused { call, reason: reason.to_owned() })
    }

    fn settle(&mut self, done: LoadDone) -> io::Result<()> {
        let LoadDone { load, opened, micros } = done;
        let model = load.model;
        let void = self.opening.get_mut(&model).is_some_and(LoadsAhead::land);
        self.opening.retain(|_, loads| loads.ahead > 0);
        if void {
            return Ok(());
        }
        let failed = |reason: String| WorkerNews::Failed { call: 0, model, reason };
        match opened {
            Ok(ModelOpened { held, facts }) => {
                let news = if self.shelf.put(model, held) {
                    WorkerNews::Loaded { model, facts, micros }
                } else {
                    failed(LOADS_FULL.to_owned())
                };
                self.tell(&news)
            }
            Err(fault) => self.tell(&failed(fault.to_string())),
        }
    }

    fn load(&mut self, load: ModelLoad) -> io::Result<()> {
        let model = load.model;
        let room = self.opening.len() < MOST_MODELS_HELD || self.opening.contains_key(&model);
        if room && self.loads.try_send(load).is_ok() {
            let loads = self.opening.entry(model).or_default();
            loads.ahead = loads.ahead.saturating_add(1);
            return Ok(());
        }
        self.tell(&WorkerNews::Failed { call: 0, model, reason: LOADS_FULL.to_owned() })
    }

    fn unload(&mut self, model: u32) -> io::Result<()> {
        self.opening.entry(model).and_modify(|loads| loads.void = loads.ahead);
        if let Some(HeldModel::Decoder(left)) = self.shelf.take(model) {
            left.held().into_iter().try_for_each(|call| self.refuse(call, PUT_OUT))?;
        }
        self.tell(&WorkerNews::Unloaded { model })
    }

    fn admit(&mut self, head: CallHead, only: Option<CropAsked>) -> io::Result<()> {
        let CallHead { id, model, .. } = head;
        let Some(crop) = only else { return self.refuse(id, ONE_CROP) };
        let Some(HeldModel::Decoder(desk)) = self.shelf.model(model) else { return self.refuse(id, MODEL_NOT_HELD) };
        if !desk.takes(&crop) {
            return self.refuse(id, CROP_UNFIT);
        }
        let idle = !desk.waits();
        desk.admit(id, crop);
        if idle { self.tell(&WorkerNews::Waits { model }) } else { Ok(()) }
    }

    fn run(&mut self, call: &ModelCall) -> io::Result<()> {
        let head = call.head;
        match &call.work {
            CallWork::Encode { rows } => self.answer(head, |shelf| {
                let loaded = rowed(shelf, head.model)?;
                Ok(AnswerWork::Vectors { width: loaded.width(), values: loaded.embed(rows)? })
            }),
            CallWork::Rank { pairs } => {
                self.answer(head, |shelf| Ok(AnswerWork::Scores { values: rowed(shelf, head.model)?.score(pairs)? }))
            }
            CallWork::Outline { pages, lines } => {
                self.answer(head, |shelf| outlined(shelf, &PagesAsked { model: head.model, pages, lines: *lines }))
            }
            CallWork::Read { crops } => self.admit(head, alone(crops)),
            CallWork::Describe { crops } => {
                let pictured = |picture| CropAsked { task: DecoderTask::Picture, picture };
                self.admit(head, alone(crops).map(pictured))
            }
        }
    }

    fn answer(
        &mut self,
        head: CallHead,
        work: impl FnOnce(&mut ModelShelf) -> Result<AnswerWork, WorkFault>,
    ) -> io::Result<()> {
        let CallHead { id, model, .. } = head;
        self.signs.advance(id, 0);
        let began = self.means.clock.now();
        let answered = work(&mut self.shelf);
        let took = micros(self.means.clock.now().since(began));
        self.signs.end(id);
        match answered {
            Ok(done) => self.tell(&WorkerNews::Answer(ModelAnswer { id, micros: took, work: done })),
            Err(WorkFault::Odd(reason)) => self.refuse(id, &reason),
            Err(WorkFault::Broke(mistaken)) if mistaken.harmless() => self.refuse(id, &mistaken.to_string()),
            Err(fault) => {
                self.shelf.take(model);
                self.tell(&WorkerNews::Failed { call: id, model, reason: fault.to_string() })
            }
        }
    }

    fn turn(&mut self, model: u32) -> io::Result<()> {
        let Some(HeldModel::Decoder(desk)) = self.shelf.model(model) else {
            return self.tell(&WorkerNews::Failed { call: 0, model, reason: MODEL_NOT_HELD.to_owned() });
        };
        let began = self.means.clock.now();
        let held = desk.held();
        for call in &held {
            self.signs.advance(*call, 0);
        }
        let read = desk.turn();
        let waits = desk.waits();
        for call in held {
            self.signs.end(call);
        }
        let took = micros(self.means.clock.now().since(began));
        match read {
            Ok(read) => {
                for done in read {
                    let work = AnswerWork::Written { texts: vec![done.text] };
                    self.tell(&WorkerNews::Answer(ModelAnswer { id: done.call, micros: took, work }))?;
                }
                self.tell(&WorkerNews::Turned { model, micros: took, waits })
            }
            Err(fault) => {
                self.shelf.take(model);
                self.tell(&WorkerNews::Failed { call: 0, model, reason: fault.to_string() })
            }
        }
    }

    fn obey(&mut self, order: WorkerOrder) -> io::Result<()> {
        match order {
            WorkerOrder::Hello { version } if version == VERSION => {
                self.tell(&WorkerNews::Greeted { version: VERSION })
            }
            WorkerOrder::Hello { .. } => {
                self.tell(&WorkerNews::Failed { call: 0, model: 0, reason: OTHER_VERSION.to_owned() })
            }
            WorkerOrder::Load(load) => self.load(load),
            WorkerOrder::Unload { model } => self.unload(model),
            WorkerOrder::Call(call) => self.run(&call),
            WorkerOrder::Turn { model } => self.turn(model),
            WorkerOrder::Grant { .. } | WorkerOrder::Bye => Ok(()),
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
    };
    let (load_signs, sign_signs) = (Arc::clone(&signs), Arc::clone(&signs));
    let opening = spawned("sift-model-loads", move || load_on(&loader, &load_signs, &loading, &hearing))?;
    let (out, clock, stopped) = (Arc::clone(&means.out), Arc::clone(&means.clock), Arc::clone(&over));
    let signing = spawned("sift-model-signs", move || sign_on(&sign_signs, &out, clock.as_ref(), &stopped))?;
    let mut worker = WorkerLoop { means, signs, shelf: ModelShelf::default(), opening: BTreeMap::new(), loads };
    let served = loop {
        match heard.recv() {
            Ok(WorkerHeard::Order(order)) => {
                if let Err(error) = worker.obey(order) {
                    break Err(error);
                }
            }
            Ok(WorkerHeard::Opened(done)) => {
                if let Err(error) = worker.settle(*done) {
                    break Err(error);
                }
            }
            Ok(WorkerHeard::Closed) | Err(RecvError) => break Ok(()),
            Ok(WorkerHeard::Broken(error)) => break Err(error),
        }
    };
    over.store(true, Ordering::SeqCst);
    drop(worker);
    drop((reading, opening, signing));
    served
}
