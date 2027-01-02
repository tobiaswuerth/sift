use std::time::Duration;

use sift_core::held::Asker;
use sift_core::num::unit;
use sift_model::formula::Purpose;
use sift_model::rung::usual;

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
    asker: Asker,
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
            vectors.extend(part.timely(self.urgency, &self.asker)?);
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
    let standing = encoder.standing();
    let shape = if urgency == Urgency::Search { standing.searched } else { standing.shape };
    let parts = parted(rows, shape, told.longest)?;
    let parts = parts.into_iter().map(|part| encoder.submit(part, urgency)).collect::<Result<_, _>>()?;
    Ok(Encoding { parts, urgency, asked, width, asker: Asker::default() })
}

pub fn undivided(encoder: &dyn Encoder, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Encoding, WorkerFault> {
    let told = encoder.told();
    fit(&rows, told.longest)?;
    let (asked, width) = (rows.len(), usize::try_from(told.width).unwrap_or(usize::MAX));
    Ok(Encoding { parts: vec![encoder.submit(rows, urgency)?], urgency, asked, width, asker: Asker::default() })
}

pub fn vectors(
    encoder: &dyn Encoder,
    rows: Vec<Vec<u32>>,
    urgency: Urgency,
    asker: &Asker,
) -> Result<Vec<Vec<f32>>, WorkerFault> {
    let sent = encoding(encoder, rows, urgency)?;
    Encoding { asker: asker.clone(), ..sent }.finish()
}

pub(crate) const fn ranked_rows(shape: CallShape) -> u32 {
    if shape.lengths.stepped() { shape.rows } else { usual(Purpose::Ranking) }
}

pub fn scores(
    ranker: &dyn Ranker,
    pairs: Vec<Vec<u32>>,
    urgency: Urgency,
    asker: &Asker,
) -> Result<Vec<f32>, WorkerFault> {
    let mut numbered: Vec<(usize, Vec<u32>)> = pairs.into_iter().enumerate().collect();
    numbered.sort_by(|(_, one), (_, other)| one.len().cmp(&other.len()).then_with(|| one.cmp(other)));
    let (places, shortest_first): (Vec<usize>, Vec<Vec<u32>>) = numbered.into_iter().unzip();
    let shape = CallShape::of(u64::MAX, ranked_rows(ranker.standing().searched));
    let parts = parted(shortest_first, shape, ranker.told().longest)?;
    let sent = parts.into_iter().map(|part| ranker.rank(part, urgency)).collect::<Result<Vec<_>, _>>()?;
    let mut answers = Vec::with_capacity(places.len());
    for part in sent {
        answers.extend(part.timely(urgency, asker)?);
    }
    if answers.len() != places.len() || answers.iter().any(|score| !score.is_finite()) {
        return Err(WorkerFault::Refused(UNWHOLE_SCORES.to_owned()));
    }
    let mut scored: Vec<(usize, f32)> = places.into_iter().zip(answers).collect();
    scored.sort_by_key(|(place, _)| *place);
    Ok(scored.into_iter().map(|(_, score)| score).collect())
}
