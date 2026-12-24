use std::fmt;
use std::sync::Arc;

use sift_core::num::at;
use sift_core::query::Query;
use sift_encode::{Ranker, WorkerFault, scores};
use sift_sched::pool::{Job, Lost};
use sift_store::failure::Failure;

use crate::answer::{LATE, Offer, UNRANKED_IN_TIME};
use crate::asked::{Asked, Tardy, in_time};
use crate::gather::{Candidate, best_first};

const DEPTH: usize = 20;
const PAIRS: usize = 100;
const WEIGHT: f64 = 1.0;
const UNRANKED: &str = "the hits were not ranked by the model, as it did not answer: search again, and look at `sift status` if this stays";

pub(crate) struct Ranked {
    pub(crate) lists: Vec<Vec<Candidate>>,
    pub(crate) note: Option<String>,
    pub(crate) ran: bool,
}

enum Unranked {
    Model,
    Slow,
    Unread,
    Late,
    Broke,
}

impl From<Lost> for Unranked {
    fn from(lost: Lost) -> Self {
        match lost {
            Lost::Late => Self::Late,
            Lost::Broke(_) => Self::Broke,
        }
    }
}

impl fmt::Display for Unranked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let why = match self {
            Self::Model => return f.write_str(UNRANKED),
            Self::Slow => return f.write_str(UNRANKED_IN_TIME),
            Self::Unread => "a passage could not be read",
            Self::Late => LATE,
            Self::Broke => "the pairing broke off",
        };
        write!(f, "ranking was left out: {why}")
    }
}

impl From<WorkerFault> for Unranked {
    fn from(fault: WorkerFault) -> Self {
        if matches!(fault, WorkerFault::Late(_)) { Self::Slow } else { Self::Model }
    }
}

impl From<Tardy> for Unranked {
    fn from(_: Tardy) -> Self {
        Self::Late
    }
}

pub(crate) fn ranked(
    asked: &Asked<'_>,
    ranking: &Offer<dyn Ranker>,
    queries: &[Arc<Query>],
    lists: Vec<Vec<Candidate>>,
) -> Ranked {
    if lists.iter().all(Vec::is_empty) {
        return Ranked { lists, note: None, ran: false };
    }
    let ranker = match ranking {
        Offer::Off | Offer::Unencoded => return Ranked { lists, note: None, ran: false },
        Offer::Unready(why) => return Ranked { lists, note: Some(format!("ranking was left out: {why}")), ran: false },
        Offer::Ready(ranker) => ranker,
    };
    match scored(asked, ranker, queries, &lists) {
        Ok(scores) => {
            let lists = lists.into_iter().zip(&scores).map(|(list, scores)| blended(list, scores)).collect();
            Ranked { lists, note: None, ran: true }
        }
        Err(reason) => Ranked { lists, note: Some(reason.to_string()), ran: false },
    }
}

fn scored(
    asked: &Asked<'_>,
    ranker: &Arc<dyn Ranker>,
    queries: &[Arc<Query>],
    lists: &[Vec<Candidate>],
) -> Result<Vec<Vec<f32>>, Unranked> {
    let depth = PAIRS.checked_div(lists.len()).unwrap_or(PAIRS).min(DEPTH);
    let mut pairing: Vec<Job<Result<Vec<u32>, WorkerFault>>> = Vec::new();
    for (query, list) in queries.iter().zip(lists) {
        for candidate in list.iter().take(depth) {
            let read = asked.readable(candidate.scope, passage(asked, candidate))?;
            let passage = read.flatten().ok_or(Unranked::Unread)?;
            let (ranker, query) = (Arc::clone(ranker), Arc::clone(query));
            pairing.push(Box::new(move || ranker.pair(&query.plain, &passage)));
        }
    }
    let mut pairs: Vec<Vec<u32>> = Vec::new();
    for paired in asked.pool.urgent(asked.deadline, pairing) {
        pairs.push(paired.map_err(Unranked::from)??);
    }
    in_time(asked)?;
    let mut scores = scores(ranker.as_ref(), pairs, asked.urgency())?.into_iter();
    Ok(lists.iter().map(|list| scores.by_ref().take(list.len().min(depth)).collect()).collect())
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
