use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::ops::ControlFlow;
use std::sync::{Arc, Mutex};

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::wide;
use sift_encode::{Encoder, Ranker, Submitted, Urgency, WorkerFault};
use sift_proto::calls::{AnswerWork, CallWork, CropAsked, ModelAnswer, ModelCall, OutlinedRegion};
use sift_proto::lengths::RowLengths;
use sift_proto::page::Picture;
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelFacts, ModelKind, ModelLoad, PictureWindow, VERSION, WorkerNews, WorkerOrder};

use crate::encoder::{FAKE_LONGEST, FAKE_WIDTH, Fake};
use crate::ranker::FakeRanker;
use crate::reader::{ReaderFake, derived_text, page_region, whole};

const SCRIPT_ROWS: u32 = 64;
const SCRIPT_SIZE: u64 = 1 << 20;
const SCRIPT_MICROS: u64 = 1;
const SCRIPT_BYTES: u64 = 1 << 30;
const SCRIPT_AHEAD: u32 = 2;

pub struct WorkerScript {
    pub encoder: Arc<Fake>,
    pub ranker: Option<Arc<FakeRanker>>,
    pub reader: Option<Arc<ReaderFake>>,
}

pub type OrdersHeard = Arc<Mutex<Vec<WorkerOrder>>>;

enum CallReply {
    Answered(AnswerWork),
    Refused(String),
    Over,
}

fn faulted(fault: WorkerFault) -> CallReply {
    match fault {
        WorkerFault::Ended(_) => CallReply::Over,
        WorkerFault::Refused(reason) | WorkerFault::Unreachable(reason) | WorkerFault::Unserved(reason) => {
            CallReply::Refused(reason)
        }
        fault @ (WorkerFault::Crowded | WorkerFault::NotNow(_) | WorkerFault::Lost(_)) => {
            CallReply::Refused(fault.to_string())
        }
    }
}

fn length_score(pair: &[u32]) -> f32 {
    f32::from(u16::try_from(pair.len()).unwrap_or(u16::MAX))
}

impl WorkerScript {
    #[must_use]
    pub fn new(encoder: Fake) -> Self {
        Self { encoder: Arc::new(encoder), ranker: None, reader: None }
    }

    fn encoded(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> CallReply {
        match self.encoder.submit(rows, urgency).and_then(Submitted::finish) {
            Ok(vectors) => CallReply::Answered(AnswerWork::Vectors { width: FAKE_WIDTH, values: vectors.concat() }),
            Err(fault) => faulted(fault),
        }
    }

    fn ranked(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> CallReply {
        let Some(ranker) = &self.ranker else {
            let values = pairs.iter().map(|pair| length_score(pair)).collect();
            return CallReply::Answered(AnswerWork::Scores { values });
        };
        match ranker.rank(pairs, urgency).and_then(Submitted::finish) {
            Ok(values) => CallReply::Answered(AnswerWork::Scores { values }),
            Err(fault) => faulted(fault),
        }
    }

    fn regions(&self, page: &Picture) -> Result<Vec<OutlinedRegion>, WorkerFault> {
        let derived = || Ok(vec![page_region(page, derived_text(page))]);
        self.reader.as_ref().map_or_else(derived, |reader| reader.outlined(page))
    }

    fn outlined(&self, pages: &[Picture]) -> CallReply {
        match pages.iter().map(|page| self.regions(page)).collect() {
            Ok(pages) => CallReply::Answered(AnswerWork::Outlined { pages }),
            Err(fault) => faulted(fault),
        }
    }

    fn written(&self, crop: &CropAsked) -> Option<CallReply> {
        let written = match &self.reader {
            Some(reader) => reader.written(crop)?,
            None => Ok(whole(&derived_text(&crop.picture))),
        };
        Some(match written {
            Ok(text) => CallReply::Answered(AnswerWork::Written { texts: vec![text] }),
            Err(fault) => faulted(fault),
        })
    }
}

fn facts(load: &ModelLoad) -> ModelFacts {
    let package = ContentHash::of(load.package.as_bytes());
    let seats = u64::from(load.size.max(1));
    let (width, most_rows, sizes) = match load.kind {
        ModelKind::Embedding => (FAKE_WIDTH, SCRIPT_ROWS, vec![SCRIPT_SIZE]),
        ModelKind::Ranking => (0, SCRIPT_ROWS, vec![SCRIPT_SIZE]),
        ModelKind::Lines | ModelKind::Layout => (0, 1, vec![1]),
        ModelKind::Reading | ModelKind::Describing => (0, load.size.max(1), vec![seats]),
    };
    let window = PictureWindow { calls: load.size.max(1).saturating_mul(SCRIPT_AHEAD), bytes: SCRIPT_BYTES };
    ModelFacts { package, width, lengths: RowLengths::every(FAKE_LONGEST), most_rows, sizes, window, apart: false }
}

enum PendingWork {
    Page(Vec<Picture>),
    Crop(CropAsked),
}

struct PendingPicture {
    call: u64,
    model: u32,
    asked: PendingWork,
}

struct PlayedWorker<'a> {
    script: &'a WorkerScript,
    to: &'a mut dyn Write,
    pending: Vec<PendingPicture>,
    loaded: BTreeMap<u32, ModelKind>,
}

impl PlayedWorker<'_> {
    fn tell(&mut self, news: &WorkerNews) -> io::Result<ControlFlow<()>> {
        send(&mut self.to, news)?;
        Ok(ControlFlow::Continue(()))
    }

    fn reply(&mut self, call: u64, reply: CallReply) -> io::Result<ControlFlow<()>> {
        match reply {
            CallReply::Answered(work) => {
                self.tell(&WorkerNews::Answer(ModelAnswer { id: call, micros: SCRIPT_MICROS, work }))
            }
            CallReply::Refused(reason) => self.tell(&WorkerNews::Refused { call, reason }),
            CallReply::Over => Ok(ControlFlow::Break(())),
        }
    }

    fn admit(&mut self, call: u64, model: u32, asked: Vec<PendingWork>) -> io::Result<ControlFlow<()>> {
        let idle = !self.pending.iter().any(|held| held.model == model);
        self.pending.extend(asked.into_iter().map(|asked| PendingPicture { call, model, asked }));
        if idle { self.tell(&WorkerNews::Waits { model }) } else { Ok(ControlFlow::Continue(())) }
    }

    fn call(&mut self, call: ModelCall) -> io::Result<ControlFlow<()>> {
        let urgency = if call.head.search { Urgency::Search } else { Urgency::Bulk };
        let (id, model) = (call.head.id, call.head.model);
        if !self.loaded.contains_key(&model) {
            return self.tell(&WorkerNews::Refused { call: id, reason: "no such model is loaded".to_owned() });
        }
        let reply = match call.work {
            CallWork::Encode { rows } => self.script.encoded(rows, urgency),
            CallWork::Rank { pairs } => self.script.ranked(pairs, urgency),
            CallWork::Outline { pages, .. } => return self.admit(id, model, vec![PendingWork::Page(pages)]),
            CallWork::Read { crops } => {
                return self.admit(id, model, crops.into_iter().map(PendingWork::Crop).collect());
            }
            CallWork::Describe { crops } => {
                let task = sift_core::page::DecoderTask::Picture;
                let crops = crops.into_iter().map(|picture| PendingWork::Crop(CropAsked { task, picture }));
                return self.admit(id, model, crops.collect());
            }
        };
        self.reply(id, reply)
    }

    fn turn(&mut self, model: u32) -> io::Result<ControlFlow<()>> {
        let mut kept = Vec::new();
        for held in std::mem::take(&mut self.pending) {
            let reply = match &held.asked {
                _ if held.model != model => None,
                PendingWork::Page(pages) => Some(self.script.outlined(pages)),
                PendingWork::Crop(crop) => self.script.written(crop),
            };
            let Some(reply) = reply else {
                kept.push(held);
                continue;
            };
            if self.reply(held.call, reply)?.is_break() {
                return Ok(ControlFlow::Break(()));
            }
        }
        self.pending = kept;
        let waits = self.pending.iter().any(|held| held.model == model);
        self.tell(&WorkerNews::Turned { model, micros: SCRIPT_MICROS, waits })
    }

    fn obey(&mut self, order: WorkerOrder) -> io::Result<ControlFlow<()>> {
        match order {
            WorkerOrder::Hello { .. } => self.tell(&WorkerNews::Greeted { version: VERSION }),
            WorkerOrder::Load(load) => {
                self.loaded.insert(load.model, load.kind);
                let micros = wide(load.package.len());
                self.tell(&WorkerNews::Loaded { model: load.model, facts: facts(&load), micros })
            }
            WorkerOrder::Unload { model } => {
                self.loaded.remove(&model);
                self.tell(&WorkerNews::Unloaded { model })
            }
            WorkerOrder::Call(call) => self.call(call),
            WorkerOrder::Turn { model } => self.turn(model),
            WorkerOrder::Bye => Ok(ControlFlow::Break(())),
        }
    }
}

pub fn converse(script: &WorkerScript, heard: &OrdersHeard, from: &mut dyn Read, to: &mut dyn Write) -> io::Result<()> {
    let mut worker = PlayedWorker { script, to, pending: Vec::new(), loaded: BTreeMap::new() };
    while let Some(order) = receive::<WorkerOrder>(from)? {
        locked(heard).push(order.clone());
        if worker.obey(order)?.is_break() {
            break;
        }
    }
    Ok(())
}
