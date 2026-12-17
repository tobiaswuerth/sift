use std::collections::BTreeMap;

use crate::gather::{Candidate, GATHER};

type Scaled = Vec<((u32, u32), f64)>;

pub(crate) fn fused(legs: &[&[Candidate]]) -> Vec<Candidate> {
    let mut summed: BTreeMap<(u32, u32), f64> = BTreeMap::new();
    let scaled: Vec<(Scaled, f64)> = legs.iter().map(|leg| scaled(leg)).collect();
    for (leg, _) in &scaled {
        for (place, _) in leg {
            summed.entry(*place).or_insert(0.0);
        }
    }
    for (leg, least) in &scaled {
        let known: BTreeMap<(u32, u32), f64> = leg.iter().copied().collect();
        for (place, sum) in &mut summed {
            *sum += known.get(place).copied().unwrap_or(*least);
        }
    }
    let mut fused: Vec<Candidate> =
        summed.into_iter().map(|((part, row), score)| Candidate { score, part, row }).collect();
    fused.sort_by(|one, other| {
        other.score.total_cmp(&one.score).then(one.part.cmp(&other.part)).then(one.row.cmp(&other.row))
    });
    fused.truncate(GATHER);
    fused
}

fn scaled(leg: &[Candidate]) -> (Scaled, f64) {
    let count = f64::from(u32::try_from(leg.len()).unwrap_or(u32::MAX)).max(1.0);
    let mean = leg.iter().map(|candidate| candidate.score).sum::<f64>() / count;
    let spread = (leg.iter().map(|candidate| (candidate.score - mean).powi(2)).sum::<f64>() / count).sqrt();
    let spread = if spread > 0.0 { spread } else { 1.0 };
    let scaled: Scaled =
        leg.iter().map(|candidate| ((candidate.part, candidate.row), (candidate.score - mean) / spread)).collect();
    let least = scaled.iter().map(|(_, score)| *score).fold(0.0, f64::min);
    (scaled, least)
}
