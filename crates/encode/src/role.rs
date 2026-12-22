use std::time::Duration;

use sift_core::num::thin;
use sift_proto::message::Model;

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

type Finishing = Box<dyn FnOnce() -> Result<Vec<Vec<f32>>, WorkerFault> + Send>;

pub trait Running: Send + Sync {
    fn model(&self) -> &Model;

    fn broken(&self) -> Option<WorkerFault> {
        None
    }
}

pub trait Encoder: Running {
    fn tokens(&self, text: &str, query: Queried) -> Result<Vec<u32>, WorkerFault>;

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault>;

    fn encode(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
        self.submit(rows, urgency)?.finish()
    }
}

pub struct Submitted {
    answer: Finishing,
}

impl Submitted {
    pub fn new(answer: impl FnOnce() -> Result<Vec<Vec<f32>>, WorkerFault> + Send + 'static) -> Self {
        Self { answer: Box::new(answer) }
    }

    pub fn finish(self) -> Result<Vec<Vec<f32>>, WorkerFault> {
        (self.answer)()
    }
}

pub trait Ranker: Running {
    fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault>;

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<f32>, WorkerFault>;
}
