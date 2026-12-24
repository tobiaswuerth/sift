use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use sift_core::filter::filter;
use sift_core::num::far;
use sift_core::query::{Query, parsed};
use sift_core::time::{Deadline, Moment};
use sift_index::collection::retried;
use sift_index::words::Surveyed;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;

use crate::absent::{Prepared, fitted, prepared, unquoted};
use crate::answer::{Answer, LATE, Learned, Refusal, Request, STEPS, Scope, Timed, check};
use crate::asked::{Asked, AskedWithin};
use crate::assemble::{Assembling, filled};
use crate::fuse::{Leg, MEANING, WORDS, fused};
use crate::gather::{ByWords, Candidate, GATHER, Gathered, gathered};
use crate::known::Known;
use crate::lack::Blamed;
use crate::meaning::meant;
use crate::rank::ranked;
use crate::spans::{Spanned, Turned, interleaved, spans};

#[derive(Clone)]
struct Attempt {
    answer: Answer,
    wounds: Vec<Failure>,
    survey: Surveyed,
    whole: bool,
}

impl Attempt {
    const fn named(&self) -> usize {
        self.answer.hits.len().saturating_add(self.answer.left_out.len())
    }
}

pub struct Counted {
    pub answer: Answer,
    pub counts: Surveyed,
}

struct SearchCall<'a> {
    pool: &'a Pool,
    scopes: &'a [Scope],
    request: &'a Request,
    deadline: Deadline,
    learned: &'a Learned,
    alone: bool,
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

pub fn search_beside(
    pool: &Pool,
    scopes: &[Scope],
    request: &Request,
    deadline: Deadline,
    learned: &Learned,
) -> Result<Answer, Refusal> {
    tried(&SearchCall { pool, scopes, request, deadline, learned, alone: false }).map(|attempt| attempt.answer)
}

pub fn search_counted(
    pool: &Pool,
    scopes: &[Scope],
    request: &Request,
    deadline: Deadline,
    learned: &Learned,
) -> Result<Counted, Refusal> {
    tried(&SearchCall { pool, scopes, request, deadline, learned, alone: true })
        .map(|attempt| Counted { answer: attempt.answer, counts: attempt.survey })
}

fn tried(question: &SearchCall<'_>) -> Result<Attempt, Refusal> {
    let blamed = Blamed { scopes: question.scopes, deadline: question.deadline };
    let earlier: RefCell<Option<Attempt>> = RefCell::new(None);
    let attempt = || attempted(question).map(|made| fuller(earlier.take(), made));
    retried(attempt, |made| {
        made.as_ref().is_ok_and(|made| {
            let lost = blamed.forsaken(&made.wounds);
            if lost {
                earlier.replace(Some(made.clone()));
            }
            lost
        })
    })
}

fn fuller(earlier: Option<Attempt>, made: Attempt) -> Attempt {
    match earlier {
        Some(earlier) if !made.whole && made.named() < earlier.named() => Attempt { wounds: Vec::new(), ..earlier },
        _ => made,
    }
}

fn judged(asked: &Asked<'_>, question: &SearchCall<'_>) -> Result<Vec<String>, Refusal> {
    let missed = |scope: u32, failure: &Failure| {
        if !matches!(failure, Failure::Late(_)) {
            asked.note_unread(scope, Some(failure));
        }
    };
    let known = Known { held: &asked.held, deadline: asked.deadline, alone: question.alone, missed: &missed };
    let mut notes = asked.filter.as_deref().map_or(Ok(Vec::new()), |filter| known.unheld(filter))?;
    notes.extend(known.unknown(&question.request.fields));
    notes.extend(asked.damage());
    Ok(notes)
}

fn attempted(question: &SearchCall<'_>) -> Result<Attempt, Refusal> {
    let SearchCall { pool, scopes, request, deadline, learned, .. } = *question;
    check(request)?;
    let first = scopes.first().ok_or_else(|| Refusal::Request("there is no collection to search".to_owned()))?;
    let clock = first.collection.clock();
    let started = clock.now();
    let phrasings: Vec<Query> = request.queries.iter().map(|query| parsed(query)).collect::<Result<_, _>>()?;
    let restriction = request.filter.as_deref().map(filter).transpose()?;
    let within = AskedWithin { deadline, phrase_checks: request.phrase_checks };
    let asked = Asked::new(pool, scopes, clock, &within, restriction);
    let mut notes = judged(&asked, question)?;
    let Prepared { queries, absent: mut missing, looked } = prepared(&asked, phrasings, &mut notes);
    let parsed_at = clock.now();
    let words = worded(&asked, &queries);
    let quoted = unquoted(&asked, &queries, &words, &missing);
    missing.extend(quoted.absent);
    let worded_at = clock.now();
    let meaning = meant(&asked, &learned.meaning, &queries, &words);
    let gathered_at = clock.now();
    let both = words.found.iter().zip(&meaning.found).map(|(by_words, by_meaning)| by_both(by_words, by_meaning));
    let ranking = ranked(&asked, &learned.ranking, &queries, both.collect());
    let ranked_at = clock.now();
    let order = ordered(&asked, &ranking.lists);
    notes.extend(
        words.capped.then(|| capped(request.phrase_checks)).into_iter().chain(meaning.note).chain(ranking.note),
    );
    let absent = fitted(missing, request.size.div_euclid(2), &mut notes);
    let signals = Answer { absent, partial: joined(&notes, asked.unread()), ..Answer::default() };
    let filling = Assembling { asked: &asked, queries: &queries, request };
    let mut answer = filled(&filling, &order.turned, request.size.saturating_sub(signals.noted()));
    let all = words.found.iter().chain(&meaning.found).all(|each| each.whole);
    let whole = looked && quoted.looked && order.whole && all && answer.partial.is_none();
    let late = (!whole).then(|| LATE.to_owned());
    answer.partial = joined(&notes, asked.unread().into_iter().chain(late));
    answer.absent = signals.absent;
    answer.fit(request.size);
    let marks = [started, parsed_at, worded_at, meaning.encoded, gathered_at, ranked_at, clock.now()];
    let survey = asked.survey.surveyed();
    answer.steps = timed(&marks);
    Ok(Attempt { answer, wounds: asked.wounded(), survey, whole })
}

fn joined(notes: &[String], more: impl IntoIterator<Item = String>) -> Option<String> {
    let mut met = HashSet::new();
    let once: Vec<String> = notes.iter().cloned().chain(more).filter(|note| met.insert(note.clone())).collect();
    (!once.is_empty()).then(|| once.join("; "))
}

struct Arranged<'a> {
    turned: Vec<Turned<'a>>,
    whole: bool,
}

fn ordered<'a>(asked: &'a Asked<'_>, lists: &[Vec<Candidate>]) -> Arranged<'a> {
    let spanned: Vec<Spanned<'a>> = lists.iter().map(|candidates| spans(asked, candidates)).collect();
    let whole = spanned.iter().all(|each| each.whole);
    Arranged { turned: interleaved(spanned.into_iter().map(|each| each.matched).collect()), whole }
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
