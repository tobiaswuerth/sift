pub mod answer;
mod expand;
pub mod fields;
mod filters;
mod fuse;
mod gather;
mod meaning;
mod phrases;
pub mod read;
mod spans;

use std::sync::Arc;

use sift_core::filter::{Filter, filter};
use sift_core::num::far;
use sift_core::query::{MOST_TERMS, Query, parsed};
use sift_core::time::Deadline;
use sift_index::snapshot::Snapshot;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;

use crate::answer::{Answer, Encoding, Hit, Refusal, Request, Scope, checked};
use crate::expand::expanded;
use crate::fields::{fields, holds, named};
use crate::fuse::{Leg, MEANING, WORDS, fused};
use crate::gather::{Asked, GATHER, Words, gathered};
use crate::meaning::meant;
use crate::spans::{Turned, interleaved, spans};

pub const LATE: &str = "the deadline passed before the answer was whole";

/// The most copies a hit names beside its own path.
const MOST_COPIES: usize = 10;

pub fn search(
    pool: &Pool,
    scopes: &[Scope],
    request: &Request,
    deadline: Deadline,
    meaning: Encoding<'_>,
) -> Result<Answer, Refusal> {
    checked(request)?;
    let first = scopes.first().ok_or_else(|| Refusal::Request("there is no collection to search".to_owned()))?;
    let clock = first.collection.clock();
    let started = clock.now();
    let parsed_queries: Vec<Query> = request.queries.iter().map(|query| parsed(query)).collect::<Result<_, _>>()?;
    let filter = request.filter.as_deref().map(filter).transpose()?;
    let mut notes = filter.as_ref().map(|filter| unheld(scopes, filter)).transpose()?.unwrap_or_default();
    let asked = Asked::new(pool, scopes, clock, (deadline, filter));
    let (queries, mut absent) = prepared(&asked, parsed_queries, &mut notes);
    let parsed = clock.now();
    let words = gathered(&asked, &queries);
    let quoted = unquoted(&asked, &queries, (&words, &absent));
    joined(&mut absent, quoted);
    let meant = meant(&asked, meaning, &queries, &words.barred);
    let found = clock.now();
    let lists = words.found.iter().zip(&meant.found).map(|(words, meant)| {
        let candidates = if meant.candidates.is_empty() {
            words.candidates.clone()
        } else {
            let zeros = GATHER.min(far(words.open)).saturating_sub(words.candidates.len());
            let by_words = Leg { candidates: &words.candidates, weight: WORDS, zeros };
            fused(&[by_words, Leg { candidates: &meant.candidates, weight: MEANING, zeros: 0 }])
        };
        spans(&asked, &candidates)
    });
    let turned = interleaved(lists.collect());
    // The notes and the absent words count against the size: hits and pointers fill what they leave.
    notes.extend(words.faults.into_iter().chain(meant.note));
    let absent = fitted(absent, request.size / 2, &mut notes);
    let signals = Answer { absent, partial: Some(notes.join("; ")), ..Answer::default() };
    let mut answer = filled(&asked, &turned, request.size.saturating_sub(signals.noted()))?;
    let whole = words.found.iter().chain(&meant.found).all(|found| found.whole);
    let late = (answer.partial.is_some() || !whole).then(|| LATE.to_owned());
    notes.extend(late);
    answer.partial = (!notes.is_empty()).then(|| notes.join("; "));
    answer.absent = signals.absent;
    answer.fit(request.size);
    let steps = [("parse", parsed.since(started)), ("gather", found.since(parsed))];
    answer.steps = steps.into_iter().chain([("assemble", clock.now().since(found))]).collect();
    Ok(answer)
}

fn filled(asked: &Asked<'_>, turned: &[Turned<'_>], size: usize) -> Result<Answer, Failure> {
    let mut answer = Answer::default();
    let mut budget = size;
    for turned in turned {
        let (at, copies) = match pointer(asked, turned) {
            Ok(Some(pointed)) => pointed,
            Ok(None) => continue,
            Err(Failure::Late(_)) => {
                answer.partial = Some(LATE.to_owned());
                continue;
            }
            Err(failure) => return Err(failure),
        };
        let (span, collection) = (&turned.span, asked.held.get(sift_core::num::at(turned.span.scope)));
        let texts = &span.part.opened.texts;
        let late = asked.late();
        let io = collection.map(|held| held.collection.io(asked.deadline));
        let lines = match io.filter(|_| budget > at.len() && !late) {
            Some(io) => texts.lines(io, span.content, span.first_line, span.last_line),
            None => Ok(Vec::new()),
        };
        let read = match lines {
            Err(Failure::Late(_)) => None,
            other => Some(other?),
        };
        if late || read.is_none() {
            answer.partial = Some(LATE.to_owned());
        }
        let text = read.unwrap_or_default().join("\n");
        let under = texts.under(span.content, span.first_line).join(" > ");
        answer.place(&mut budget, Hit { at, under, text, copies, phrasings: turned.phrasings.clone() });
    }
    Ok(answer)
}

/// Refuses a filter that names a field no searched collection holds, listing the fields they hold; names each
/// collection that lacks a field the others hold.
fn unheld(scopes: &[Scope], filter: &Filter) -> Result<Vec<String>, Refusal> {
    let snapshots: Vec<(&str, Arc<Snapshot>)> =
        scopes.iter().map(|scope| (scope.name.as_str(), scope.collection.snapshot())).collect();
    let mut notes = Vec::new();
    for key in named(filter) {
        let lacking: Vec<&str> =
            snapshots.iter().filter(|(_, snapshot)| !holds(snapshot, &key)).map(|(name, _)| *name).collect();
        if lacking.len() == snapshots.len() {
            let mut known: Vec<String> =
                snapshots.iter().flat_map(|(_, snapshot)| fields(snapshot)).map(|field| field.name).collect();
            known.sort_unstable();
            known.dedup();
            let known = if known.is_empty() { "none".to_owned() } else { known.join(", ") };
            let said = format!("no searched collection holds the field `{key}` the filter names; they hold: {known}");
            return Err(Refusal::Request(said));
        }
        notes.extend(lacking.into_iter().map(|name| format!("{name} holds no field `{key}`")));
    }
    Ok(notes)
}

fn pointer(asked: &Asked<'_>, turned: &Turned<'_>) -> Result<Option<(String, Vec<String>)>, Failure> {
    let span = &turned.span;
    let Some(held) = asked.held.get(sift_core::num::at(span.scope)) else { return Ok(None) };
    let Some(content) = span.part.opened.texts.hash(span.content) else { return Ok(None) };
    let paths = held.snapshot.catalog().holders(held.collection.io(asked.deadline), &content, MOST_COPIES + 1)?;
    let Some((first, copies)) = paths.split_first() else { return Ok(None) };
    let name = &held.name;
    let at = format!("{name}/{first}:{}-{}", span.first_line, span.last_line);
    Ok(Some((at, copies.iter().map(|path| format!("{name}/{path}")).collect())))
}

/// Words, prefixes and quoted texts no passage holds, each with the nearest indexed word where one is near.
type Absent = Vec<(String, Option<String>)>;

/// The quoted text of each phrasing that found nothing which no passage holds: the answer names it, as it names absent
/// words, so that the caller can loosen it. Only a whole search tells that nothing holds it; one holding a word
/// already named absent is told by that word.
fn unquoted(asked: &Asked<'_>, queries: &[Arc<Query>], (words, named): (&Words, &Absent)) -> Absent {
    let mut absent = Vec::new();
    let named = |word: &String| named.iter().any(|(held, _)| held == word);
    for (query, _) in queries.iter().zip(&words.found).filter(|(_, found)| found.whole && found.candidates.is_empty()) {
        let phrases = query.phrases.iter().filter(|phrase| !phrase.iter().any(named));
        for quoted in phrases.map(|phrase| format!("\"{}\"", phrase.join(" "))) {
            let held = parsed(&quoted).map(|probe| gathered(asked, &[Arc::new(probe)]));
            let none = held.is_ok_and(|held| held.found.iter().all(|found| found.whole && found.candidates.is_empty()));
            if none {
                absent.push((quoted, None));
            }
        }
    }
    absent
}

/// The phrasings with their prefixes expanded, the notes they give, and the words no passage holds.
fn prepared(asked: &Asked<'_>, parsed: Vec<Query>, notes: &mut Vec<String>) -> (Vec<Arc<Query>>, Absent) {
    if parsed.iter().any(|query| query.cut) {
        notes.push(format!(
            "a phrasing of more than {MOST_TERMS} words was searched by words for its first {MOST_TERMS}; a model, where \
             set, read it whole"
        ));
    }
    let mut absent = Vec::new();
    let mut queries = Vec::new();
    for mut query in parsed {
        let found = expanded(asked, &mut query);
        notes.extend(found.notes);
        joined(&mut absent, found.absent);
        queries.push(Arc::new(query));
    }
    (queries, absent)
}

/// Adds what is absent, each once.
fn joined(absent: &mut Absent, more: Absent) {
    for word in more {
        if !absent.iter().any(|(held, _)| *held == word.0) {
            absent.push(word);
        }
    }
}

/// The absent words that fit in `room`, first named first; how many more there are is told in a note.
fn fitted(absent: Absent, room: usize, notes: &mut Vec<String>) -> Absent {
    let mut left = room;
    let mut kept = Vec::new();
    let mut more = 0_usize;
    for (word, nearest) in absent {
        let cost = word.len() + nearest.as_ref().map_or(0, String::len);
        if more == 0 && cost <= left {
            left -= cost;
            kept.push((word, nearest));
        } else {
            more += 1;
        }
    }
    if more > 0 {
        notes.push(format!("{more} more absent words are not named, for lack of size"));
    }
    kept
}
