mod link;
pub mod worker;

use std::time::Duration;

use sift_proto::message::Model;

/// How a call is answered: a bulk batch is waited for as long as a worker may take; a search's query is answered
/// before queued bulk batches and waited for at most its limit, after which it is given up, not the worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    Bulk,
    Within(Duration),
}

pub trait Encoder: Send + Sync {
    fn model(&self) -> &Model;

    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, String>;

    fn encode(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, String>;

    /// Why the encoder answers no more calls, once it cannot: a worker whose link broke. It is then started anew.
    fn broken(&self) -> Option<String> {
        None
    }
}

pub fn vectors(encoder: &dyn Encoder, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, String> {
    let (asked, width) = (rows.len(), usize::try_from(encoder.model().width).unwrap_or(usize::MAX));
    let vectors = encoder.encode(rows, urgency)?;
    let whole = |vector: &Vec<f32>| vector.len() == width && vector.iter().all(|value| value.is_finite());
    if vectors.len() == asked && vectors.iter().all(whole) {
        Ok(vectors)
    } else {
        Err("the model answered with vectors that are missing, of another width or not numbers: check the model \
             folder, then sync again"
            .to_owned())
    }
}
