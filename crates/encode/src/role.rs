use std::time::Duration;

use sift_core::num::thin;
use sift_core::page::PageTask;
use sift_proto::message::Model;
use sift_proto::page::Picture;
use sift_proto::reading::{PageAtWork, PageText, ReadingPlaces};

use crate::fault::WorkerFault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    Bulk,
    Within(Duration),
}

impl Urgency {
    #[must_use]
    pub fn shared(self, parts: usize) -> Self {
        match self {
            Self::Bulk => Self::Bulk,
            Self::Within(whole) => Self::Within(whole.checked_div(thin(parts)).unwrap_or(whole)),
        }
    }
}

pub(crate) type Queried = bool;

pub(crate) trait Forthcoming<Answer>: Send {
    fn arrived(&self, patience: Duration) -> bool;

    fn finish(self: Box<Self>) -> Result<Answer, WorkerFault>;
}

struct Immediate<F> {
    answer: F,
}

impl<Answer, F: FnOnce() -> Result<Answer, WorkerFault> + Send> Forthcoming<Answer> for Immediate<F> {
    fn arrived(&self, _patience: Duration) -> bool {
        true
    }

    fn finish(self: Box<Self>) -> Result<Answer, WorkerFault> {
        (self.answer)()
    }
}

pub trait Running: Send + Sync {
    fn model(&self) -> &Model;

    fn broken(&self) -> Option<WorkerFault> {
        None
    }
}

pub trait Encoder: Running {
    fn tokens(&self, text: &str, query: Queried) -> Result<Vec<u32>, WorkerFault>;

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault>;

    fn retire(&self, _reason: &str) {}

    fn encode(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
        self.submit(rows, urgency)?.finish()
    }
}

pub struct Submitted<Answer = Vec<Vec<f32>>> {
    answer: Box<dyn Forthcoming<Answer>>,
}

impl<Answer> Submitted<Answer> {
    pub fn new(answer: impl FnOnce() -> Result<Answer, WorkerFault> + Send + 'static) -> Self {
        Self { answer: Box::new(Immediate { answer }) }
    }

    pub(crate) fn forthcoming(answer: impl Forthcoming<Answer> + 'static) -> Self {
        Self { answer: Box::new(answer) }
    }

    #[must_use]
    pub fn arrived(&self, patience: Duration) -> bool {
        self.answer.arrived(patience)
    }

    pub fn finish(self) -> Result<Answer, WorkerFault> {
        self.answer.finish()
    }
}

pub trait Ranker: Running {
    fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault>;

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<f32>, WorkerFault>;
}

pub trait PageReader: Running {
    fn places(&self) -> ReadingPlaces;

    fn look(&self, task: PageTask, picture: Picture) -> Result<Submitted<PageText>, WorkerFault>;

    fn at_work(&self) -> Vec<PageAtWork>;
}
