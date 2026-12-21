use crate::fault::WorkerFault;
use crate::role::{Encoder, Ranker, Urgency, whole};

pub fn vectors(encoder: &dyn Encoder, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
    let (asked, width) = (rows.len(), encoder.model().width);
    let vectors = encoder.encode(rows, urgency);
    whole(asked, width, vectors)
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
