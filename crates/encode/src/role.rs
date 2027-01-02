use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::Asker;
use sift_proto::calls::{CropAsked, OutlinedRegion};
use sift_proto::lengths::RowLengths;
use sift_proto::page::Picture;
use sift_proto::reading::PageText;

use crate::fault::WorkerFault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    Bulk,
    Search,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextRole {
    Query,
    Passage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelTold {
    pub package: ContentHash,
    pub width: u32,
    pub longest: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallShape {
    pub size: u64,
    pub rows: u32,
    pub lengths: RowLengths,
}

impl CallShape {
    #[must_use]
    pub const fn of(size: u64, rows: u32) -> Self {
        Self { size, rows, lengths: RowLengths::every(u32::MAX) }
    }

    #[must_use]
    pub fn admits(self, rows: usize, longest: usize) -> bool {
        let area = rows.checked_mul(self.lengths.rung(longest)).and_then(|area| u64::try_from(area).ok());
        let within = area.is_some_and(|area| area <= self.size);
        rows == 1 || (within && u32::try_from(rows).is_ok_and(|count| count <= self.rows))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorkOwed {
    pub units: u64,
    pub worth: f64,
    pub head: f64,
    pub waited: Duration,
    pub by: u64,
}

pub type Bell = Arc<dyn Fn() + Send + Sync>;

pub(crate) const LOAD_LOOK: Duration = Duration::from_millis(100);
pub const LOADS_LONG: &str = "its model is still loading, so search again in a moment";
pub const ASKER_LEFT: &str = "whoever asked no longer waits for the answer";

pub(crate) trait Forthcoming<Answer>: Send {
    fn ring(&self, bell: &Bell);

    fn arrived(&self, patience: Duration) -> bool;

    fn finish(self: Box<Self>) -> Result<Answer, WorkerFault>;

    fn timely(self: Box<Self>, asker: &Asker) -> Result<Answer, WorkerFault>;
}

struct Immediate<F> {
    answer: F,
}

impl<Answer, F: FnOnce() -> Result<Answer, WorkerFault> + Send> Forthcoming<Answer> for Immediate<F> {
    fn ring(&self, bell: &Bell) {
        bell();
    }

    fn arrived(&self, _patience: Duration) -> bool {
        true
    }

    fn finish(self: Box<Self>) -> Result<Answer, WorkerFault> {
        (self.answer)()
    }

    fn timely(self: Box<Self>, _asker: &Asker) -> Result<Answer, WorkerFault> {
        self.finish()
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

    pub fn ring(&self, bell: &Bell) {
        self.answer.ring(bell);
    }

    #[must_use]
    pub fn arrived(&self, patience: Duration) -> bool {
        self.answer.arrived(patience)
    }

    pub fn timely(self, urgency: Urgency, asker: &Asker) -> Result<Answer, WorkerFault> {
        if urgency == Urgency::Search { self.answer.timely(asker) } else { self.answer.finish() }
    }

    pub fn finish(self) -> Result<Answer, WorkerFault> {
        self.answer.finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelStanding {
    pub shape: CallShape,
    pub searched: CallShape,
    pub roomy: bool,
}

pub trait ModelSeam: Send + Sync {
    fn told(&self) -> ModelTold;

    fn standing(&self) -> ModelStanding;

    fn owe(&self, _owed: WorkOwed) {}

    fn retire(&self) {}
}

pub trait Encoder: ModelSeam {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault>;

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault>;
}

pub trait Ranker: ModelSeam {
    fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault>;

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted<Vec<f32>>, WorkerFault>;
}

pub trait Outliner: ModelSeam {
    fn outline(&self, pages: Vec<Picture>) -> Result<Submitted<Vec<Vec<OutlinedRegion>>>, WorkerFault>;
}

pub trait Decoder: ModelSeam {
    fn write(&self, crop: CropAsked) -> Result<Submitted<PageText>, WorkerFault>;
}
