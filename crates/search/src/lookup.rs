use std::collections::HashMap;
use std::sync::Arc;

use sift_core::filter::{Filter, filter};
use sift_core::num::far;
use sift_core::query::{Query, parsed};
use sift_core::time::Deadline;
use sift_index::collection::retried;
use sift_index::words::Surveyed;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;

use crate::absent::{Prepared, fitted, join, prepared, unquoted};
use crate::answer::{Answer, LATE, Learned, Refusal, Request, Scope, Timed, check};
use crate::assemble::filled;
use crate::fields::unknown;
use crate::fuse::{Leg, MEANING, WORDS, fused};
use crate::gather::{Asked, ByWords, Candidate, GATHER, Gathered, gathered};
use crate::lack::{Blamed, refused};
use crate::late::timely;
use crate::meaning::meant;
use crate::rank::ranked;
use crate::spans::{interleaved, spans};
use crate::unheld::unheld;

struct Attempt {
    answer: Answer,
    wounds: Vec<Failure>,
    survey: Surveyed,
}

pub struct Counted {
    pub answer: Answer,
    pub counts: Surveyed,
}

pub fn search(
    pool: &Pool,
    scopes: &[Scope],
    request: &Request,
    deadline: Deadline,
    learned: &Learned,
) -> Result<Answer, Refusal> {
    search_counted(pool, scopes, request, deadline, learned).map(|counted| counted.answer)
}

pub fn search_counted(
    pool: &Pool,
    scopes: &[Scope],
    request: &Request,
    deadline: Deadline,
    learned: &Learned,
) -> Result<Counted, Refusal> {
    tried(pool, scopes, request, deadline, learned)
        .map(|attempt| Counted { answer: attempt.answer, counts: attempt.survey })
}
fn tried(
    pool: &Pool,
    scopes: &[Scope],
    request: &Request,
    deadline: Deadline,
    learned: &Learned,
) -> Result<Attempt, Refusal> {
    let blamed = Blamed { scopes, deadline };
    let wounds = |attempt: &Result<Attempt, Refusal>| {
        attempt.as_ref().map_or_else(|_| refused(attempt), |attempt| attempt.wounds.clone())
    };
    let attempt = || attempted(pool, scopes, request, deadline, learned);
    retried(attempt, |made| blamed.forsaken(&wounds(made)))
}

fn attempted(
    pool: &Pool,
    scopes: &[Scope],
    request: &Request,
    deadline: Deadline,
    learned: &Learned,
) -> Result<Attempt, Refusal> {
    check(request)?;
    let first = scopes.first().ok_or_else(|| Refusal::Request("there is no collection to search".to_owned()))?;
    let clock = first.collection.clock();
    let started = clock.now();
    let phrasings: Vec<Query> = request.queries.iter().map(|query| parsed(query)).collect::<Result<_, _>>()?;
    let restriction = request.filter.as_deref().map(filter).transpose()?;
    let mut notes = restricted(scopes, restriction.as_ref(), deadline)?;
    notes.extend(field_notes(scopes, &request.fields, deadline)?);
    let asked = Asked::new(pool, scopes, clock, deadline, restriction);
    notes.extend(asked.damage());
    let Prepared { queries, absent: mut missing, looked } = prepared(&asked, phrasings, &mut notes);
    let parsed_at = clock.now();
    let words = worded(&asked, &queries);
    let quoted = unquoted(&asked, &queries, &words, &missing);
    join(&mut missing, quoted);
    let meaning = meant(&asked, &learned.meaning, &queries, &words.barred);
    let gathered_at = clock.now();
    let both = words.found.iter().zip(&meaning.found).map(|(by_words, by_meaning)| by_both(by_words, by_meaning));
    let ranking = ranked(&asked, &learned.ranking, &queries, both.collect());
    let ranked_at = clock.now();
    let spanned = timely(ranking.lists.iter().map(|candidates| spans(&asked, candidates)).collect())?;
    let order = interleaved(spanned.value);
    notes.extend(words.faults.into_iter().chain(meaning.note).chain(ranking.note));
    let absent = fitted(missing, request.size.div_euclid(2), &mut notes);
    let signals = Answer { absent, partial: Some(notes.join("; ")), ..Answer::default() };
    let mut answer = filled(&asked, &order, request.size.saturating_sub(signals.noted()), request)?;
    let whole = looked && spanned.whole && words.found.iter().chain(&meaning.found).all(|each| each.whole);
    let late = (answer.partial.is_some() || !whole).then(|| LATE.to_owned());
    notes.extend(late);
    answer.partial = (!notes.is_empty()).then(|| notes.join("; "));
    answer.absent = signals.absent;
    answer.fit(request.size);
    let steps = [
        Timed { step: "parse", took: parsed_at.since(started) },
        Timed { step: "gather", took: gathered_at.since(parsed_at) },
        Timed { step: "rank", took: ranked_at.since(gathered_at) },
        Timed { step: "assemble", took: clock.now().since(ranked_at) },
    ];
    let survey = asked.survey.surveyed();
    answer.steps = steps.into_iter().collect();
    Ok(Attempt { answer, wounds: asked.wounded(), survey })
}

fn restricted(scopes: &[Scope], restriction: Option<&Filter>, deadline: Deadline) -> Result<Vec<String>, Refusal> {
    let Some(each) = restriction else { return Ok(Vec::new()) };
    match unheld(scopes, each, deadline) {
        Ok(notes) => Ok(notes),
        Err(Refusal::Store(Failure::Late(_))) => Ok(Vec::new()),
        Err(refusal) => Err(refusal),
    }
}

fn field_notes(scopes: &[Scope], names: &[String], deadline: Deadline) -> Result<Vec<String>, Refusal> {
    match unknown(scopes, names, deadline) {
        Ok(Some(missing)) => Ok(vec![missing]),
        Ok(None) | Err(Refusal::Store(Failure::Late(_))) => Ok(Vec::new()),
        Err(refusal) => Err(refusal),
    }
}

fn by_both(by_words: &Gathered, by_meaning: &Gathered) -> Vec<Candidate> {
    if by_meaning.candidates.is_empty() {
        return by_words.candidates.clone();
    }
    let zeros = GATHER.min(far(by_words.open)).saturating_sub(by_words.candidates.len());
    let words_leg = Leg { candidates: &by_words.candidates, weight: WORDS, zeros };
    fused(&[words_leg, Leg { candidates: &by_meaning.candidates, weight: MEANING, zeros: 0 }])
}

fn worded(asked: &Asked<'_>, queries: &[Arc<Query>]) -> ByWords {
    let bare = |query: &Arc<Query>| query.wanted.is_empty() && query.unwanted.is_empty() && query.phrases.is_empty();
    if asked.filter.is_none() && queries.iter().all(bare) {
        let found = queries.iter().map(|_| Gathered::EMPTY).collect();
        return ByWords { found, faults: Vec::new(), barred: HashMap::default() };
    }
    gathered(asked, queries)
}
