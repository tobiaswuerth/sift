use std::time::Duration;

use sift_model::formula::{EMBEDDING_ROWS, RANKING_ROWS};
use sift_proto::message::Model;

use crate::fault::WorkerFault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    Bulk,
    Within(Duration),
}

pub(crate) type Queried = bool;

pub trait Running: Send + Sync {
    fn model(&self) -> &Model;

    fn most_rows(&self) -> usize {
        let rows = if self.model().ranks { RANKING_ROWS } else { EMBEDDING_ROWS };
        usize::try_from(rows).unwrap_or(usize::MAX)
    }

    fn broken(&self) -> Option<WorkerFault> {
        None
    }
}

pub trait Encoder: Running {
    fn tokens(&self, text: &str, query: Queried) -> Result<Vec<u32>, WorkerFault>;

    fn encode(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
        self.submit(rows, urgency)?.finish(self)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        Ok(Submitted::rows(rows, urgency))
    }
}

pub struct Submitted {
    work: Submission,
}

enum Submission {
    Rows { rows: Vec<Vec<u32>>, urgency: Urgency },
    Asked(Box<dyn FnOnce() -> Result<Vec<Vec<f32>>, WorkerFault> + Send>),
}

impl Submitted {
    pub(crate) const fn rows(rows: Vec<Vec<u32>>, urgency: Urgency) -> Self {
        Self { work: Submission::Rows { rows, urgency } }
    }

    pub(crate) fn asked(finish: impl FnOnce() -> Result<Vec<Vec<f32>>, WorkerFault> + Send + 'static) -> Self {
        Self { work: Submission::Asked(Box::new(finish)) }
    }

    pub fn finish<E: Encoder + ?Sized>(self, encoder: &E) -> Result<Vec<Vec<f32>>, WorkerFault> {
        match self.work {
            Submission::Rows { rows, urgency } => {
                let asked = rows.len();
                let width = encoder.model().width;
                let found = encoder.encode(rows, urgency);
                whole(asked, width, found)
            }
            Submission::Asked(finish) => finish(),
        }
    }
}

pub(crate) fn whole(
    asked: usize,
    width: u32,
    vectors: Result<Vec<Vec<f32>>, WorkerFault>,
) -> Result<Vec<Vec<f32>>, WorkerFault> {
    let vectors = vectors?;
    let width = usize::try_from(width).unwrap_or(usize::MAX);
    let complete = |vector: &Vec<f32>| vector.len() == width && vector.iter().all(|value| value.is_finite());
    if vectors.len() == asked && vectors.iter().all(complete) {
        Ok(vectors)
    } else {
        Err(WorkerFault::Refused(
            "the model answered with vectors that are missing, of another width or not numbers: check the model \
             folder, then sync again"
                .to_owned(),
        ))
    }
}

pub trait Ranker: Running {
    fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault>;

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<f32>, WorkerFault>;
}
