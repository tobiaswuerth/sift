use std::time::Duration;

use sift_core::num::unit;

use crate::fault::WorkerFault;
use crate::role::{CallShape, Encoder, Ranker, Submitted, Urgency};

const UNFIT_ROW: &str =
    "a text became no token or more tokens than the model takes: use the same model folder on both ends";
const UNWHOLE_VECTORS: &str = "the model answered with vectors that are missing, of another width, not numbers or not of length one: check \
     the model folder, then sync again";
const UNWHOLE_SCORES: &str =
    "the ranking model answered with scores that are missing or not numbers: check the model folder";

pub struct Encoding {
    parts: Vec<Submitted>,
    urgency: Urgency,
    asked: usize,
    width: usize,
}

impl Encoding {
    #[must_use]
    pub fn arrived(&self, patience: Duration) -> bool {
        self.parts.iter().all(|part| part.arrived(patience))
    }

    pub fn finish(self) -> Result<Vec<Vec<f32>>, WorkerFault> {
        self.judged()?.into_iter().collect::<Option<_>>().ok_or_else(unwhole)
    }

    pub fn judged(self) -> Result<Vec<Option<Vec<f32>>>, WorkerFault> {
        let mut vectors = Vec::new();
        for part in self.parts {
            vectors.extend(part.timely(self.urgency)?);
        }
        if vectors.len() != self.asked || vectors.iter().any(|vector| vector.len() != self.width) {
            return Err(unwhole());
        }
        Ok(vectors.into_iter().map(|vector| Some(vector).filter(|vector| unit(vector))).collect())
    }
}

#[must_use]
pub fn unwhole() -> WorkerFault {
    WorkerFault::Refused(UNWHOLE_VECTORS.to_owned())
}

fn fit(rows: &[Vec<u32>], longest: u32) -> Result<(), WorkerFault> {
    let most = usize::try_from(longest).unwrap_or(usize::MAX);
    let unfit = rows.iter().any(|row| row.is_empty() || row.len() > most);
    if unfit { Err(WorkerFault::Refused(UNFIT_ROW.to_owned())) } else { Ok(()) }
}

pub fn parted(rows: Vec<Vec<u32>>, shape: CallShape, longest: u32) -> Result<Vec<Vec<Vec<u32>>>, WorkerFault> {
    fit(&rows, longest)?;
    let mut parts: Vec<Vec<Vec<u32>>> = Vec::new();
    let mut reach = 0;
    for row in rows {
        let grown = reach.max(row.len());
        if let Some(part) = parts.last_mut().filter(|part| shape.admits(part.len().saturating_add(1), grown)) {
            part.push(row);
            reach = grown;
        } else {
            reach = row.len();
            parts.push(vec![row]);
        }
    }
    Ok(parts)
}

pub fn encoding(encoder: &dyn Encoder, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Encoding, WorkerFault> {
    let told = encoder.told();
    let (asked, width) = (rows.len(), usize::try_from(told.width).unwrap_or(usize::MAX));
    let parts = parted(rows, encoder.standing().shape, told.longest)?;
    let parts = parts.into_iter().map(|part| encoder.submit(part, urgency)).collect::<Result<_, _>>()?;
    Ok(Encoding { parts, urgency, asked, width })
}

pub fn undivided(encoder: &dyn Encoder, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Encoding, WorkerFault> {
    let told = encoder.told();
    fit(&rows, told.longest)?;
    let (asked, width) = (rows.len(), usize::try_from(told.width).unwrap_or(usize::MAX));
    Ok(Encoding { parts: vec![encoder.submit(rows, urgency)?], urgency, asked, width })
}

pub fn vectors(encoder: &dyn Encoder, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
    encoding(encoder, rows, urgency)?.finish()
}

pub fn scores(ranker: &dyn Ranker, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<f32>, WorkerFault> {
    let asked = pairs.len();
    let parts = parted(pairs, ranker.standing().shape, ranker.told().longest)?;
    let sent = parts.into_iter().map(|part| ranker.rank(part, urgency)).collect::<Result<Vec<_>, _>>()?;
    let mut scores = Vec::with_capacity(asked);
    for part in sent {
        scores.extend(part.timely(urgency)?);
    }
    if scores.len() == asked && scores.iter().all(|score| score.is_finite()) {
        Ok(scores)
    } else {
        Err(WorkerFault::Refused(UNWHOLE_SCORES.to_owned()))
    }
}
