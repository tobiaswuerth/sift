use std::fmt;
use std::sync::Arc;

use sift_core::num::at;
use sift_core::query::Query;
use sift_encode::{Ranker, Urgency, WorkerFault, scores};
use sift_sched::pool::Job;
use sift_store::failure::Failure;

use crate::LATE;
use crate::answer::Offer;
use crate::gather::{Asked, Candidate, best_first};

pub(crate) const USUAL_DEPTH: usize = 20;
pub(crate) const SURVEY_DEPTH: usize = 50;
const LEAST_DEPTH: usize = 5;
const PAIRS: usize = 100;
const WEIGHT: f64 = 1.0;

pub(crate) struct Ranked {
    pub(crate) lists: Vec<Vec<Candidate>>,
    pub(crate) note: Option<String>,
}

enum Unranked {
    Model(WorkerFault),
    Store(Failure),
    Late,
    Gone,
}

impl fmt::Display for Unranked {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(fault) => fault.fmt(shown),
            Self::Store(failure) => failure.fmt(shown),
            Self::Late => shown.write_str(LATE),
            Self::Gone => shown.write_str("a passage to rank is no longer held"),
        }
    }
}

impl From<WorkerFault> for Unranked {
    fn from(fault: WorkerFault) -> Self {
        Self::Model(fault)
    }
}

impl From<Failure> for Unranked {
    fn from(failure: Failure) -> Self {
        Self::Store(failure)
    }
}

pub(crate) fn ranked(
    asked: &Asked<'_>,
    ranking: &Offer<dyn Ranker>,
    queries: &[Arc<Query>],
    lists: Vec<Vec<Candidate>>,
    most: usize,
) -> Ranked {
    let ranker = match ranking {
        Offer::Off => return Ranked { lists, note: None },
        Offer::Unready(why) => return Ranked { lists, note: Some(format!("ranking was left out: {why}")) },
        Offer::Ready(ranker) => ranker,
    };
    match scored(asked, ranker, queries, &lists, most) {
        Ok(scores) => {
            let lists = lists.into_iter().zip(&scores).map(|(list, scores)| blended(list, scores)).collect();
            Ranked { lists, note: None }
        }
        Err(reason) => Ranked { lists, note: Some(format!("ranking was left out: {reason}")) },
    }
}

fn scored(
    asked: &Asked<'_>,
    ranker: &Arc<dyn Ranker>,
    queries: &[Arc<Query>],
    lists: &[Vec<Candidate>],
    most: usize,
) -> Result<Vec<Vec<f32>>, Unranked> {
    let depth = (PAIRS / lists.len().max(1)).clamp(LEAST_DEPTH, most);
    let mut pairing: Vec<Job<Result<Vec<u32>, WorkerFault>>> = Vec::new();
    for (query, list) in queries.iter().zip(lists) {
        for candidate in list.iter().take(depth) {
            let (ranker, query, passage) = (Arc::clone(ranker), Arc::clone(query), passage(asked, candidate)?);
            pairing.push(Box::new(move || ranker.pair(&query.plain, &passage)));
        }
    }
    if pairing.is_empty() {
        return Ok(lists.iter().map(|_| Vec::new()).collect());
    }
    let mut pairs: Vec<Vec<u32>> = Vec::new();
    for paired in asked.pool.urgent(asked.deadline, pairing) {
        pairs.push(paired.ok_or(Unranked::Late)??);
    }
    let within = Urgency::Within(asked.deadline.left(asked.clock) / 2);
    let mut scores = scores(ranker.as_ref(), pairs, within)?.into_iter();
    Ok(lists.iter().map(|list| scores.by_ref().take(list.len().min(depth)).collect()).collect())
}

fn passage(asked: &Asked<'_>, candidate: &Candidate) -> Result<String, Unranked> {
    let part = asked.part(candidate.scope, candidate.part).ok_or(Unranked::Gone)?;
    let held = asked.held.get(at(candidate.scope)).ok_or(Unranked::Gone)?;
    let io = held.collection.io(asked.deadline);
    let place = part.opened.rows.place(io, candidate.row)?.ok_or(Unranked::Gone)?;
    part.opened.passages(io, &[place])?.pop().ok_or(Unranked::Gone)
}

fn blended(mut list: Vec<Candidate>, scores: &[f32]) -> Vec<Candidate> {
    let read = scores.len().min(list.len());
    if read < 2 {
        return list;
    }
    let fused: Vec<f64> = list.iter().take(read).map(|candidate| candidate.score).collect();
    let model: Vec<f64> = scores.iter().take(read).map(|score| f64::from(*score)).collect();
    let (by_fusion, by_model) = (scale(&fused), scale(&model));
    let least = model.iter().map(|score| by_model(*score)).fold(f64::INFINITY, f64::min);
    for (number, candidate) in list.iter_mut().enumerate() {
        let read_as = model.get(number).map_or(least, |score| by_model(*score));
        candidate.score = by_fusion(candidate.score) + WEIGHT * read_as;
    }
    best_first(&mut list);
    list
}

fn scale(values: &[f64]) -> impl Fn(f64) -> f64 {
    let count = f64::from(u32::try_from(values.len()).unwrap_or(u32::MAX)).max(1.0);
    let mean = values.iter().sum::<f64>() / count;
    let spread = (values.iter().map(|value| (value - mean).powi(2)).sum::<f64>() / count).sqrt();
    let spread = if spread > 0.0 { spread } else { 1.0 };
    move |score| (score - mean) / spread
}
