use std::collections::BTreeMap;

use crate::gather::{Candidate, GATHER, RowAt, best_first};

pub(crate) const WORDS: f64 = 1.0;
pub(crate) const MEANING: f64 = 2.0;

pub(crate) struct Leg<'a> {
    pub(crate) candidates: &'a [Candidate],
    pub(crate) weight: f64,
    pub(crate) zeros: usize,
}

struct Placed {
    place: RowAt,
    score: f64,
}

struct Scaled {
    placed: Vec<Placed>,
    least: f64,
}

pub(crate) fn fused(legs: &[Leg<'_>]) -> Vec<Candidate> {
    let mut summed: BTreeMap<RowAt, f64> = BTreeMap::new();
    let scaled: Vec<Scaled> = legs.iter().map(scaled).collect();
    for leg in &scaled {
        for placed in &leg.placed {
            summed.entry(placed.place).or_insert(0.0);
        }
    }
    for leg in &scaled {
        let known: BTreeMap<RowAt, f64> = leg.placed.iter().map(|placed| (placed.place, placed.score)).collect();
        for (place, sum) in &mut summed {
            *sum += known.get(place).copied().unwrap_or(leg.least);
        }
    }
    let mut fused: Vec<Candidate> =
        summed.into_iter().map(|(RowAt { scope, part, row }, score)| Candidate { score, scope, part, row }).collect();
    best_first(&mut fused);
    fused.truncate(GATHER);
    fused
}

fn scaled(leg: &Leg<'_>) -> Scaled {
    let counted = |count: usize| f64::from(u32::try_from(count).unwrap_or(u32::MAX));
    let (count, zeros) = (counted(leg.candidates.len().saturating_add(leg.zeros)).max(1.0), counted(leg.zeros));
    let mean = leg.candidates.iter().map(|candidate| candidate.score).sum::<f64>() / count;
    let apart = leg.candidates.iter().map(|candidate| (candidate.score - mean).powi(2)).sum::<f64>();
    let spread = (zeros.mul_add(mean.powi(2), apart) / count).sqrt();
    let spread = if spread > 0.0 { spread } else { 1.0 };
    let scale = |score: f64| leg.weight * (score - mean) / spread;
    let placed: Vec<Placed> = leg
        .candidates
        .iter()
        .map(|candidate| Placed { place: candidate.at(), score: scale(candidate.score) })
        .collect();
    let least = placed.iter().map(|placed| placed.score).fold(0.0, f64::min);
    Scaled { least: if leg.zeros > 0 { least.min(scale(0.0)) } else { least }, placed }
}
