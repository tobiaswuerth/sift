mod fault;
mod link;
pub mod worker;

use std::time::Duration;

use sift_proto::message::Model;

pub use crate::fault::WorkerFault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    Bulk,
    Within(Duration),
}

pub trait Running: Send + Sync {
    fn model(&self) -> &Model;

    fn broken(&self) -> Option<WorkerFault> {
        None
    }
}

pub trait Encoder: Running {
    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, WorkerFault>;

    fn encode(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault>;
}

pub trait Ranker: Running {
    fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault>;

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<f32>, WorkerFault>;
}

pub fn vectors(encoder: &dyn Encoder, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
    let (asked, width) = (rows.len(), usize::try_from(encoder.model().width).unwrap_or(usize::MAX));
    let vectors = encoder.encode(rows, urgency)?;
    let whole = |vector: &Vec<f32>| vector.len() == width && vector.iter().all(|value| value.is_finite());
    if vectors.len() == asked && vectors.iter().all(whole) {
        Ok(vectors)
    } else {
        Err(WorkerFault::Refused(
            "the model answered with vectors that are missing, of another width or not numbers: check the model \
             folder, then sync again"
                .to_owned(),
        ))
    }
}

pub fn scores(ranker: &dyn Ranker, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<f32>, WorkerFault> {
    let asked = pairs.len();
    let scores = ranker.rank(pairs, urgency)?;
    if scores.len() == asked && scores.iter().all(|score| score.is_finite()) {
        Ok(scores)
    } else {
        Err(WorkerFault::Refused(
            "the ranking model answered with scores that are missing or not numbers: check the model folder".to_owned(),
        ))
    }
}
