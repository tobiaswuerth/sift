use std::fmt;
use std::sync::Arc;

use sift_core::num::at;
use sift_core::query::Query;
use sift_encode::{Ranker, WorkerFault, scores};
use sift_sched::pool::{Job, Lost};
use sift_store::failure::Failure;

use crate::answer::{LATE, Offer};
use crate::gather::{Asked, Candidate, best_first};

const DEPTH: usize = 20;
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
    Broke(String),
}

impl Unranked {
    const fn store(&self) -> Option<&Failure> {
        if let Self::Store(failure) = self { Some(failure) } else { None }
    }
}

impl From<Lost> for Unranked {
    fn from(lost: Lost) -> Self {
        match lost {
            Lost::Late => Self::Late,
            Lost::Broke(why) => Self::Broke(why),
        }
    }
}

impl fmt::Display for Unranked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(fault) => fault.fmt(f),
            Self::Store(failure) => failure.fmt(f),
            Self::Late => f.write_str(LATE),
            Self::Broke(why) => write!(f, "the pairing broke off: {why}"),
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
) -> Ranked {
    if queries.iter().all(|query| query.wanted.is_empty()) {
        return Ranked { lists, note: None };
    }
    let ranker = match ranking {
        Offer::Off => return Ranked { lists, note: None },
        Offer::Unready(why) => return Ranked { lists, note: Some(format!("ranking was left out: {why}")) },
        Offer::Ready(ranker) => ranker,
    };
    match scored(asked, ranker, queries, &lists) {
        Ok(scores) => {
            let lists = lists.into_iter().zip(&scores).map(|(list, scores)| blended(list, scores)).collect();
            Ranked { lists, note: None }
        }
        Err(reason) => {
            asked.wound(reason.store());
            Ranked { lists, note: Some(format!("ranking was left out: {reason}")) }
        }
    }
}

fn scored(
    asked: &Asked<'_>,
    ranker: &Arc<dyn Ranker>,
    queries: &[Arc<Query>],
    lists: &[Vec<Candidate>],
) -> Result<Vec<Vec<f32>>, Unranked> {
    let depth = PAIRS.checked_div(lists.len()).unwrap_or(PAIRS).clamp(LEAST_DEPTH, DEPTH);
    let mut pairing: Vec<Job<Result<Vec<u32>, WorkerFault>>> = Vec::new();
    for (query, list) in queries.iter().zip(lists) {
        for candidate in list.iter().take(depth) {
            let Some(passage) = passage(asked, candidate)? else { return Ok(unscored(lists)) };
            let (ranker, query) = (Arc::clone(ranker), Arc::clone(query));
            pairing.push(Box::new(move || ranker.pair(&query.plain, &passage)));
        }
    }
    if pairing.is_empty() {
        return Ok(unscored(lists));
    }
    let mut pairs: Vec<Vec<u32>> = Vec::new();
    for paired in asked.pool.urgent(asked.deadline, pairing) {
        pairs.push(paired.map_err(Unranked::from)??);
    }
    let mut scores = scores(ranker.as_ref(), pairs, asked.urgency())?.into_iter();
    Ok(lists.iter().map(|list| scores.by_ref().take(list.len().min(depth)).collect()).collect())
}

fn unscored(lists: &[Vec<Candidate>]) -> Vec<Vec<f32>> {
    lists.iter().map(|_| Vec::new()).collect()
}

fn passage(asked: &Asked<'_>, candidate: &Candidate) -> Result<Option<String>, Failure> {
    let located = asked.part(candidate.scope, candidate.part).zip(asked.held.get(at(candidate.scope)));
    let Some((part, held)) = located else { return Ok(None) };
    let io = held.collection.io(asked.deadline);
    let Some(span) = part.opened.rows.span(io, candidate.row)? else { return Ok(None) };
    Ok(part.opened.passages(io, &[span])?.pop())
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
        candidate.score = WEIGHT.mul_add(read_as, by_fusion(candidate.score));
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
