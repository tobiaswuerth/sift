use std::collections::BTreeMap;

use crate::gather::{Candidate, GATHER, RowAt, best_first};

type Scaled = Vec<(RowAt, f64)>;

pub(crate) const WORDS: f64 = 1.0;
pub(crate) const MEANING: f64 = 2.0;

pub(crate) struct Leg<'a> {
    pub(crate) candidates: &'a [Candidate],
    pub(crate) weight: f64,
    pub(crate) zeros: usize,
}

pub(crate) fn fused(legs: &[Leg<'_>]) -> Vec<Candidate> {
    let mut summed: BTreeMap<RowAt, f64> = BTreeMap::new();
    let scaled: Vec<(Scaled, f64)> = legs.iter().map(scaled).collect();
    for (leg, _) in &scaled {
        for (place, _) in leg {
            summed.entry(*place).or_insert(0.0);
        }
    }
    for (leg, least) in &scaled {
        let known: BTreeMap<RowAt, f64> = leg.iter().copied().collect();
        for (place, sum) in &mut summed {
            *sum += known.get(place).copied().unwrap_or(*least);
        }
    }
    let mut fused: Vec<Candidate> =
        summed.into_iter().map(|(RowAt { scope, part, row }, score)| Candidate { score, scope, part, row }).collect();
    best_first(&mut fused);
    fused.truncate(GATHER);
    fused
}

fn scaled(leg: &Leg<'_>) -> (Scaled, f64) {
    let counted = |count: usize| f64::from(u32::try_from(count).unwrap_or(u32::MAX));
    let (count, zeros) = (counted(leg.candidates.len() + leg.zeros).max(1.0), counted(leg.zeros));
    let mean = leg.candidates.iter().map(|candidate| candidate.score).sum::<f64>() / count;
    let apart = leg.candidates.iter().map(|candidate| (candidate.score - mean).powi(2)).sum::<f64>();
    let spread = ((apart + zeros * mean.powi(2)) / count).sqrt();
    let spread = if spread > 0.0 { spread } else { 1.0 };
    let scale = |score: f64| leg.weight * (score - mean) / spread;
    let scaled: Scaled = leg.candidates.iter().map(|candidate| (candidate.at(), scale(candidate.score))).collect();
    let least = scaled.iter().map(|(_, score)| *score).fold(0.0, f64::min);
    (scaled, if leg.zeros > 0 { least.min(scale(0.0)) } else { least })
}
