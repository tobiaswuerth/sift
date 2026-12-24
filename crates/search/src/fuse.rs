use std::collections::BTreeMap;

use sift_core::score::Scale;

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
    let scores: Vec<f64> = leg.candidates.iter().map(|candidate| candidate.score).collect();
    let scale = Scale::of(&scores, leg.zeros);
    let weighed = |score: f64| leg.weight * scale.scaled(score);
    let placed: Vec<Placed> = leg
        .candidates
        .iter()
        .map(|candidate| Placed { place: candidate.at(), score: weighed(candidate.score) })
        .collect();
    let least = placed.iter().map(|placed| placed.score).fold(0.0, f64::min);
    Scaled { least: if leg.zeros > 0 { least.min(weighed(0.0)) } else { least }, placed }
}
