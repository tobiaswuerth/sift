use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use sift_core::filter::{Filter, filter};
use sift_core::num::{far, wide};
use sift_core::query::{Query, parsed};
use sift_core::time::Moment;
use sift_index::collection::retried;
use sift_index::words::Surveyed;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;

use crate::absent::{Prepared, fitted, prepared, unquoted};
use crate::answer::{Answer, Hit, Learned, Missing, Request, STEPS, Scope, Timed};
use crate::asked::{Asked, AskedWithin};
use crate::assemble::{Assembling, filled};
use crate::fuse::{Leg, MEANING, WORDS, fused};
use crate::gather::{ByWords, Candidate, GATHER, Gathered, gathered};
use crate::known::Known;
use crate::lack::Blamed;
use crate::meaning::meant;
use crate::rank::ranked;
use crate::refusal::{Refusal, check};
use crate::spans::{Turned, interleaved, spans};
use crate::unserved::both_left_out;

#[derive(Clone)]
struct Attempt {
    answer: Answer,
    survey: Surveyed,
    whole: bool,
    ran: LegsRun,
}

#[derive(Clone, Copy)]
struct LegsRun {
    meaning: bool,
    ranking: bool,
}

impl LegsRun {
    const fn beyond(self, other: Self) -> bool {
        (self.meaning && !other.meaning) || (self.ranking && !other.ranking)
    }
}

impl Attempt {
    const fn named(&self) -> usize {
        self.answer.hits.len().saturating_add(self.answer.left_out.len())
    }

    fn found(&self) -> u64 {
        self.answer.more.saturating_add(wide(self.named()))
    }
}

struct Essay {
    made: Result<Attempt, Refusal>,
    wounds: Vec<Failure>,
}

pub struct Counted {
    pub answer: Answer,
    pub counts: Surveyed,
}

struct SearchCall<'a> {
    pool: &'a Pool,
    scopes: &'a [Scope],
    request: &'a Request,
    learned: &'a Learned,
    alone: bool,
}

pub fn search(pool: &Pool, scopes: &[Scope], request: &Request, learned: &Learned) -> Result<Answer, Refusal> {
    search_counted(pool, scopes, request, learned).map(|counted| counted.answer)
}

pub fn search_beside(pool: &Pool, scopes: &[Scope], request: &Request, learned: &Learned) -> Result<Answer, Refusal> {
    tried(&SearchCall { pool, scopes, request, learned, alone: false }).map(|attempt| attempt.answer)
}

pub fn search_counted(pool: &Pool, scopes: &[Scope], request: &Request, learned: &Learned) -> Result<Counted, Refusal> {
    tried(&SearchCall { pool, scopes, request, learned, alone: true })
        .map(|attempt| Counted { answer: attempt.answer, counts: attempt.survey })
}

fn tried(question: &SearchCall<'_>) -> Result<Attempt, Refusal> {
    let blamed = Blamed { scopes: question.scopes };
    let earlier: RefCell<Option<Attempt>> = RefCell::new(None);
    let attempt = || {
        let Essay { made, wounds } = attempted(question);
        let made = match earlier.take() {
            Some(earlier) if made.as_ref().map_or(true, |made| loses(&earlier, made)) => Ok(earlier),
            _ => made,
        };
        Essay { made, wounds }
    };
    let lost = |tried: &Essay| {
        let lost = blamed.forsaken(&tried.wounds);
        if let (true, Ok(made)) = (lost, &tried.made) {
            earlier.replace(Some(made.clone()));
        }
        lost
    };
    retried(attempt, lost).made
}

fn loses(earlier: &Attempt, made: &Attempt) -> bool {
    let shown: HashSet<&str> = made.answer.hits.iter().map(|hit| hit.at.as_str()).collect();
    let lost = |hit: &Hit| !shown.contains(hit.at.as_str());
    let alike = !made.ran.beyond(earlier.ran);
    let fewer = made.named() < earlier.named() || (alike && made.found() < earlier.found());
    earlier.ran.beyond(made.ran) || (!made.whole && (fewer || earlier.answer.hits.iter().any(lost)))
}

fn judged(asked: &Asked<'_>, question: &SearchCall<'_>) -> Result<Vec<String>, Refusal> {
    let missed = |scope: u32, failure: &Failure| asked.note_unread(scope, failure);
    let known = Known { held: &asked.held, alone: question.alone, missed: &missed };
    let mut notes = asked.filter.as_deref().map_or(Ok(Vec::new()), |filter| known.unheld(filter))?;
    notes.extend(known.unknown(&question.request.fields));
    notes.extend(asked.standing());
    Ok(notes)
}

struct Understood {
    phrasings: Vec<Query>,
    restriction: Option<Filter>,
}

fn understood(request: &Request) -> Result<Understood, Refusal> {
    check(request)?;
    let phrasings = request.queries.iter().map(|query| parsed(query)).collect::<Result<_, _>>()?;
    Ok(Understood { phrasings, restriction: request.filter.as_deref().map(filter).transpose()? })
}

pub fn vet(request: &Request) -> Result<(), Refusal> {
    understood(request).map(drop)
}

struct Preparation<'a> {
    asked: Asked<'a>,
    phrasings: Vec<Query>,
    started: Moment,
}

fn opened<'a>(question: &SearchCall<'a>) -> Result<Preparation<'a>, Refusal> {
    let SearchCall { pool, scopes, request, .. } = *question;
    let Understood { phrasings, restriction } = understood(request)?;
    let first = scopes.first().ok_or_else(|| Refusal::Request("there is no collection to search".to_owned()))?;
    let clock = first.collection.clock();
    let started = clock.now();
    let within = AskedWithin { phrase_checks: request.phrase_checks, reasons: request.reasons };
    Ok(Preparation { asked: Asked::new(pool, scopes, clock, &within, restriction), phrasings, started })
}

fn attempted(question: &SearchCall<'_>) -> Essay {
    match opened(question) {
        Err(refusal) => Essay { made: Err(refusal), wounds: Vec::new() },
        Ok(Preparation { asked, phrasings, started }) => {
            let made = answered(&asked, question, phrasings, started);
            Essay { made, wounds: asked.wounded() }
        }
    }
}

fn answered(
    asked: &Asked<'_>,
    question: &SearchCall<'_>,
    phrasings: Vec<Query>,
    started: Moment,
) -> Result<Attempt, Refusal> {
    let SearchCall { request, learned, .. } = *question;
    let clock = asked.clock;
    let mut notes = judged(asked, question)?;
    let Prepared { queries, absent: mut missing } = prepared(asked, phrasings, &mut notes);
    let parsed_at = clock.now();
    let words = worded(asked, &queries);
    missing.extend(unquoted(asked, &queries, &words, &missing));
    let worded_at = clock.now();
    let meaning = meant(asked, &learned.meaning, &queries, &words);
    let gathered_at = clock.now();
    let both = words.found.iter().zip(&meaning.found).map(|(by_words, by_meaning)| by_both(by_words, by_meaning));
    let ranking = ranked(asked, &learned.ranking, &queries, both.collect());
    let ranked_at = clock.now();
    let order = ordered(asked, &ranking.lists);
    notes.extend(words.capped.then(|| capped(request.phrase_checks)));
    notes.extend(both_left_out(meaning.note, ranking.note));
    let absent = fitted(missing, request.size.div_euclid(2), &mut notes);
    let filling = Assembling { asked, queries: &queries, request };
    let mut answer = closed(&filling, &order, Rounding { notes, absent });
    let marks = [started, parsed_at, worded_at, meaning.encoded, gathered_at, ranked_at, clock.now()];
    answer.steps = timed(&marks);
    let ran = LegsRun { meaning: meaning.ran, ranking: ranking.ran };
    Ok(Attempt { answer, survey: asked.survey.surveyed(), whole: asked.unread().is_empty(), ran })
}

struct Rounding {
    notes: Vec<String>,
    absent: Vec<Missing>,
}

fn closed(filling: &Assembling<'_>, turned: &[Turned<'_>], rounding: Rounding) -> Answer {
    let Assembling { asked, request, .. } = *filling;
    let Rounding { notes, absent } = rounding;
    let signals = Answer { absent, partial: joined(&notes, asked.unread()), ..Answer::default() };
    let mut answer = filled(filling, turned, request.size.saturating_sub(signals.noted()));
    answer.partial = joined(&notes, asked.unread());
    answer.absent = signals.absent;
    answer.fit(request.size);
    answer
}

fn joined(notes: &[String], more: impl IntoIterator<Item = String>) -> Option<String> {
    let mut met = HashSet::new();
    let once: Vec<String> = notes.iter().cloned().chain(more).filter(|note| met.insert(note.clone())).collect();
    (!once.is_empty()).then(|| once.join("; "))
}

fn ordered<'a>(asked: &'a Asked<'_>, lists: &[Vec<Candidate>]) -> Vec<Turned<'a>> {
    interleaved(lists.iter().map(|candidates| spans(asked, candidates)).collect())
}

fn capped(most: u32) -> String {
    let most = thousands(most);
    format!(
        "more than {most} passages of a segment hold the words of a quoted phrase: only the {most} best by those words were checked for it"
    )
}

fn thousands(number: u32) -> String {
    let rest = number % 1_000;
    if number < 1_000 { rest.to_string() } else { format!("{},{rest:03}", thousands(number.div_euclid(1_000))) }
}

fn timed(marks: &[Moment]) -> Vec<Timed> {
    let spans = marks.windows(2).map(|pair| pair.last().zip(pair.first()).map(|(late, early)| late.since(*early)));
    STEPS.iter().zip(spans).map(|(step, took)| Timed { step, took: took.unwrap_or_default() }).collect()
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
        return ByWords { found, capped: false, barred: HashMap::default() };
    }
    gathered(asked, queries, asked.filter.as_ref())
}
