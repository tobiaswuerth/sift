use std::time::Duration;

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

    fn broken(&self) -> Option<WorkerFault> {
        None
    }
}

pub trait Encoder: Running {
    fn tokens(&self, text: &str, query: Queried) -> Result<Vec<u32>, WorkerFault>;

    fn encode(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault>;
}

pub trait Ranker: Running {
    fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault>;

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<f32>, WorkerFault>;
}
