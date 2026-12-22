use std::time::Duration;

use sift_core::num::at;
use sift_proto::message::Model;

use crate::fault::WorkerFault;
use crate::role::{Encoder, Ranker, Submitted, Urgency};

const ROWLESS: &str = "the model worker takes no rows in a call: use the same sift on both ends";
const UNWHOLE_VECTORS: &str = "the model answered with vectors that are missing, of another width or not numbers: check the model folder, then \
     sync again";
const UNWHOLE_SCORES: &str =
    "the ranking model answered with scores that are missing or not numbers: check the model folder";

pub struct Encoding {
    parts: Vec<Submitted>,
    asked: usize,
    width: usize,
}

impl Encoding {
    #[must_use]
    pub fn arrived(&self, patience: Duration) -> bool {
        self.parts.iter().all(|part| part.arrived(patience))
    }

    pub fn finish(self) -> Result<Vec<Vec<f32>>, WorkerFault> {
        let mut vectors = Vec::new();
        for part in self.parts {
            vectors.extend(part.finish()?);
        }
        let complete = |vector: &Vec<f32>| vector.len() == self.width && vector.iter().all(|value| value.is_finite());
        if vectors.len() == self.asked && vectors.iter().all(complete) {
            Ok(vectors)
        } else {
            Err(WorkerFault::Refused(UNWHOLE_VECTORS.to_owned()))
        }
    }
}

struct Parted {
    parts: Vec<Vec<Vec<u32>>>,
    urgency: Urgency,
}

fn parted(model: &Model, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Parted, WorkerFault> {
    let most = at(model.most_rows);
    if most == 0 {
        return Err(WorkerFault::Refused(ROWLESS.to_owned()));
    }
    let mut rest = rows.into_iter().peekable();
    let mut parts = Vec::new();
    while rest.peek().is_some() {
        parts.push(rest.by_ref().take(most).collect());
    }
    Ok(Parted { urgency: urgency.shared(parts.len()), parts })
}

pub fn encoding(encoder: &dyn Encoder, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Encoding, WorkerFault> {
    let model = encoder.model();
    let (asked, width) = (rows.len(), at(model.width));
    let Parted { parts, urgency } = parted(model, rows, urgency)?;
    let parts = parts.into_iter().map(|part| encoder.submit(part, urgency)).collect::<Result<_, _>>()?;
    Ok(Encoding { parts, asked, width })
}

pub fn vectors(encoder: &dyn Encoder, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
    encoding(encoder, rows, urgency)?.finish()
}

pub fn scores(ranker: &dyn Ranker, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<f32>, WorkerFault> {
    let asked = pairs.len();
    let Parted { parts, urgency } = parted(ranker.model(), pairs, urgency)?;
    let mut scores = Vec::with_capacity(asked);
    for part in parts {
        scores.extend(ranker.rank(part, urgency)?);
    }
    if scores.len() == asked && scores.iter().all(|score| score.is_finite()) {
        Ok(scores)
    } else {
        Err(WorkerFault::Refused(UNWHOLE_SCORES.to_owned()))
    }
}
