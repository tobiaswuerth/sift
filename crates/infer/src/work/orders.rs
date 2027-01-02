use std::collections::BTreeMap;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::mpsc::SyncSender;
use std::time::Duration;
use std::{fmt, io};

use sift_core::page::DecoderTask;
use sift_core::time::Clock;
use sift_proto::calls::{AnswerWork, CallHead, CallWork, CropAsked, ModelAnswer, ModelCall};
use sift_proto::worker::{ModelLoad, VERSION, WorkerNews, WorkerOrder};

use crate::loaded::Loaded;
use crate::session::shapes_met::AsideTold;
use crate::work::aside::TurnAside;
use crate::work::held::{HeldModel, LoadLanded, MOST_MODELS_HELD, ModelOpened, ModelShelf, WorkFault};
use crate::work::news_out::NewsOut;
use crate::work::pictures::{MODEL_NOT_HELD, PictureDone, PictureFault, PictureHands, PictureJob, PictureRefused};
use crate::work::signs::WorkSigns;
use crate::work::turning::{TurnAnswer, TurnMade, crop, page, take, turn};
use crate::work::window::MOST_PICTURES_HELD;

const OTHER_VERSION: &str = "the agent speaks another version of the protocol: both come from one release of sift";
const PUT_OUT: &str = "the model was put out before the picture was read";
const LOADS_FULL: &str = "too many models wait to be loaded";

pub(crate) struct LoadDone {
    pub(crate) load: ModelLoad,
    pub(crate) opened: Result<ModelOpened, WorkFault>,
    pub(crate) micros: u64,
    pub(crate) told: AsideTold,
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

pub(crate) struct WorkerTools {
    pub(crate) out: Arc<NewsOut>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) signs: Arc<WorkSigns>,
    pub(crate) loads: SyncSender<ModelLoad>,
    pub(crate) pictures: PictureHands,
}

pub(crate) struct WorkerLoop {
    out: Arc<NewsOut>,
    clock: Arc<dyn Clock>,
    signs: Arc<WorkSigns>,
    loads: SyncSender<ModelLoad>,
    pictures: PictureHands,
    aside: Arc<TurnAside>,
    shelf: ModelShelf,
    opening: BTreeMap<u32, LoadsAhead>,
}

pub(crate) fn micros(span: Duration) -> u64 {
    u64::try_from(span.as_micros()).unwrap_or(u64::MAX)
}

fn rowed(shelf: &mut ModelShelf, model: u32) -> Result<&mut Loaded, WorkFault> {
    let Some(HeldModel::Rows(loaded)) = shelf.model(model) else {
        return Err(WorkFault::Odd(MODEL_NOT_HELD.to_owned()));
    };
    Ok(loaded)
}

fn put_out(worker: &mut WorkerLoop, model: u32, why: &dyn fmt::Display) -> io::Result<()> {
    worker.shelf.take(model);
    worker.pictures.leave(model);
    worker.tell(&WorkerNews::Failed { call: 0, model, reason: why.to_string() })
}

fn held_for(worker: &mut WorkerLoop, model: u32) -> usize {
    let desked = worker.shelf.model(model).map_or(0, |held| held.calls().len());
    desked.saturating_add(worker.pictures.held_for(model))
}

impl WorkerLoop {
    pub(crate) fn new(tools: WorkerTools) -> Self {
        let WorkerTools { out, clock, signs, loads, pictures } = tools;
        let aside = Arc::new(TurnAside::new(Arc::clone(&out), Arc::clone(&clock)));
        Self { out, clock, signs, loads, pictures, aside, shelf: ModelShelf::default(), opening: BTreeMap::new() }
    }

    fn tell(&self, news: &WorkerNews) -> io::Result<()> {
        self.out.tell(news)
    }

    fn refuse(&self, call: u64, reason: &dyn fmt::Display) -> io::Result<()> {
        self.tell(&WorkerNews::Refused { call, reason: reason.to_string() })
    }

    pub(crate) fn settle(&mut self, done: LoadDone) -> io::Result<()> {
        let LoadDone { load, opened, micros, told } = done;
        let model = load.model;
        let void = self.opening.get_mut(&model).is_some_and(LoadsAhead::land);
        self.opening.retain(|_, loads| loads.ahead > 0);
        if void {
            return Ok(());
        }
        let failed = |reason: String| WorkerNews::Failed { call: 0, model, reason };
        let news = match opened {
            Err(fault) => vec![failed(fault.to_string())],
            Ok(ModelOpened { shelved, facts, notes }) => {
                self.aside.attend(&load.form, &told);
                let landed = LoadLanded { model, facts, micros, notes };
                if self.shelf.put(model, shelved) { landed.news() } else { vec![failed(LOADS_FULL.to_owned())] }
            }
        };
        news.iter().try_for_each(|one| self.tell(one))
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
        let mut left = self.shelf.take(model).map_or_else(Vec::new, |shelved| shelved.held.calls());
        left.extend(self.pictures.leave(model));
        left.into_iter().try_for_each(|call| self.refuse(call, &PUT_OUT))?;
        self.tell(&WorkerNews::Unloaded { model })
    }

    fn admit(
        &mut self,
        head: CallHead,
        asked: impl FnOnce(&mut ModelShelf) -> Result<PictureJob, PictureRefused>,
    ) -> io::Result<()> {
        let full = held_for(self, head.model) >= MOST_PICTURES_HELD;
        match if full { Err(PictureRefused::Full) } else { asked(&mut self.shelf) } {
            Ok(job) => self.pictures.begin(head.model, job),
            Err(refused) => self.refuse(head.id, &refused),
        }
    }

    fn answer(
        &mut self,
        head: CallHead,
        work: impl FnOnce(&mut ModelShelf) -> Result<AnswerWork, WorkFault>,
    ) -> io::Result<()> {
        let CallHead { id, model, .. } = head;
        self.signs.advance(id, 0);
        self.aside.begin(model);
        let began = self.clock.now();
        let answered = work(&mut self.shelf);
        let took = micros(self.clock.now().since(began).saturating_sub(self.aside.end()?));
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
        let began = self.clock.now();
        let held = self.shelf.model(model).map_or_else(Vec::new, |held| held.calls());
        for call in &held {
            self.signs.advance(*call, 0);
        }
        self.aside.begin(model);
        let turned = turn(&mut self.shelf, model);
        for call in held {
            self.signs.end(call);
        }
        let took = micros(self.clock.now().since(began).saturating_sub(self.aside.end()?));
        match turned {
            Some(Ok(made)) => end_turn(self, model, took, made),
            Some(Err(fault)) => put_out(self, model, &fault),
            None => self.tell(&WorkerNews::Failed { call: 0, model, reason: MODEL_NOT_HELD.to_owned() }),
        }
    }

    pub(crate) fn obey(&mut self, order: WorkerOrder) -> io::Result<ControlFlow<()>> {
        let obeyed = match order {
            WorkerOrder::Hello { version } if version == VERSION => {
                self.tell(&WorkerNews::Greeted { version: VERSION })
            }
            WorkerOrder::Hello { .. } => {
                self.tell(&WorkerNews::Failed { call: 0, model: 0, reason: OTHER_VERSION.to_owned() })
            }
            WorkerOrder::Load(load) => self.load(load),
            WorkerOrder::Unload { model } => self.unload(model),
            WorkerOrder::Call(call) => run(self, call),
            WorkerOrder::Turn { model } => self.turn(model),
            WorkerOrder::Bye => return Ok(ControlFlow::Break(())),
        };
        obeyed.map(ControlFlow::Continue)
    }
}

pub(crate) fn hear_picture(worker: &mut WorkerLoop, done: PictureDone) -> io::Result<()> {
    let PictureDone { call, made } = done;
    let Some(model) = worker.pictures.land(call)? else { return Ok(()) };
    let Some(held) = worker.shelf.model(model) else { return Ok(()) };
    let idle = !held.waits();
    let taken = made.and_then(|made| take(held, call, made).map_err(PictureFault::Refused));
    let end = |()| if idle { worker.tell(&WorkerNews::Waits { model }) } else { Ok(()) };
    taken.map_or_else(|fault| worker.refuse(call, &fault), end)
}

fn run(worker: &mut WorkerLoop, call: ModelCall) -> io::Result<()> {
    let ModelCall { head, work } = call;
    match work {
        CallWork::Encode { rows } => worker.answer(head, |shelf| {
            let loaded = rowed(shelf, head.model)?;
            Ok(AnswerWork::Vectors { width: loaded.width(), values: loaded.embed(&rows)? })
        }),
        CallWork::Rank { pairs } => {
            worker.answer(head, |shelf| Ok(AnswerWork::Scores { values: rowed(shelf, head.model)?.score(&pairs)? }))
        }
        CallWork::Outline { pages, lines } => worker.admit(head, |shelf| page(shelf, head, pages, lines)),
        CallWork::Read { crops } => worker.admit(head, |shelf| crop(shelf, head, crops)),
        CallWork::Describe { crops } => {
            let described = |picture| CropAsked { task: DecoderTask::Picture, picture };
            worker.admit(head, |shelf| crop(shelf, head, crops.into_iter().map(described).collect()))
        }
    }
}

fn end_turn(worker: &mut WorkerLoop, model: u32, micros: u64, made: TurnMade) -> io::Result<()> {
    let TurnMade { answers, mut jobs, lineless } = made;
    for TurnAnswer { call, micros: before, work } in answers {
        worker.tell(&WorkerNews::Answer(ModelAnswer { id: call, micros: before.saturating_add(micros), work }))?;
    }
    for job in &mut jobs {
        job.charge(micros);
    }
    lineless.into_iter().try_for_each(|call| worker.refuse(call, &MODEL_NOT_HELD))?;
    jobs.into_iter().try_for_each(|job| worker.pictures.begin(model, PictureJob::Page(job)))?;
    let Some(waits) = worker.shelf.model(model).map(|held| held.waits()) else { return Ok(()) };
    worker.tell(&WorkerNews::Turned { model, micros, waits })
}
