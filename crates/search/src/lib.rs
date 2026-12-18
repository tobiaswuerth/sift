pub mod answer;
mod expand;
pub mod fields;
mod filters;
mod fuse;
mod gather;
mod meaning;
mod phrases;
mod rank;
pub mod read;
mod spans;

use std::sync::Arc;

use sift_core::filter::{Filter, filter};
use sift_core::num::far;
use sift_core::query::{MOST_TERMS, Query, parsed};
use sift_core::time::Deadline;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::answer::{Answer, Hit, Learned, Refusal, Request, Scope, check};
use crate::expand::expanded;
use crate::fields::{chosen, fields, holds, named};
use crate::fuse::{Leg, MEANING, WORDS, fused};
use crate::gather::{Asked, ByWords, Candidate, GATHER, Gathered, gathered};
use crate::meaning::meant;
use crate::rank::{SURVEY_DEPTH, USUAL_DEPTH, ranked};
use crate::spans::{Span, Turned, interleaved, spans};

pub const LATE: &str = "the deadline passed before the answer was whole";

const MOST_COPIES: usize = 10;

pub fn search(
    pool: &Pool,
    scopes: &[Scope],
    request: &Request,
    deadline: Deadline,
    learned: &Learned,
) -> Result<Answer, Refusal> {
    check(request)?;
    let first = scopes.first().ok_or_else(|| Refusal::Request("there is no collection to search".to_owned()))?;
    let clock = first.collection.clock();
    let started = clock.now();
    let parsed_queries: Vec<Query> = request.queries.iter().map(|query| parsed(query)).collect::<Result<_, _>>()?;
    let filter = request.filter.as_deref().map(filter).transpose()?;
    let mut notes = filter.as_ref().map(|filter| unheld(scopes, filter, deadline)).transpose()?.unwrap_or_default();
    let asked = Asked::new(pool, scopes, clock, deadline, filter);
    let (queries, mut absent, looked) = prepared(&asked, parsed_queries, &mut notes);
    let parsed = clock.now();
    let words = gathered(&asked, &queries);
    let quoted = unquoted(&asked, &queries, &words, &absent);
    join(&mut absent, quoted);
    let meant = meant(&asked, &learned.meaning, &queries, &words.barred);
    let found = clock.now();
    let both = words.found.iter().zip(&meant.found).map(|(words, meant)| by_both(words, meant));
    let depth = if request.compact { SURVEY_DEPTH } else { USUAL_DEPTH };
    let ranked = ranked(&asked, &learned.ranking, &queries, both.collect(), depth);
    let read = clock.now();
    let (spanned, placed) = timely(ranked.lists.iter().map(|candidates| spans(&asked, candidates)).collect())?;
    let turned = interleaved(spanned);
    notes.extend(words.faults.into_iter().chain(meant.note).chain(ranked.note));
    let absent = fitted(absent, request.size / 2, &mut notes);
    let signals = Answer { absent, partial: Some(notes.join("; ")), ..Answer::default() };
    let mut answer = filled(&asked, &turned, request.size.saturating_sub(signals.noted()), request)?;
    let whole = looked && placed && words.found.iter().chain(&meant.found).all(|found| found.whole);
    let late = (answer.partial.is_some() || !whole).then(|| LATE.to_owned());
    notes.extend(late);
    answer.partial = (!notes.is_empty()).then(|| notes.join("; "));
    answer.absent = signals.absent;
    answer.fit(request.size);
    let steps = [("parse", parsed.since(started)), ("gather", found.since(parsed)), ("rank", read.since(found))];
    answer.steps = steps.into_iter().chain([("assemble", clock.now().since(read))]).collect();
    Ok(answer)
}

fn by_both(words: &Gathered, meant: &Gathered) -> Vec<Candidate> {
    if meant.candidates.is_empty() {
        return words.candidates.clone();
    }
    let zeros = GATHER.min(far(words.open)).saturating_sub(words.candidates.len());
    let by_words = Leg { candidates: &words.candidates, weight: WORDS, zeros };
    fused(&[by_words, Leg { candidates: &meant.candidates, weight: MEANING, zeros: 0 }])
}

fn timely<T: Default>(read: Result<T, Failure>) -> Result<(T, bool), Failure> {
    match read {
        Ok(read) => Ok((read, true)),
        Err(Failure::Late(_)) => Ok((T::default(), false)),
        Err(failure) => Err(failure),
    }
}

fn filled(asked: &Asked<'_>, turned: &[Turned<'_>], size: usize, request: &Request) -> Result<Answer, Failure> {
    let mut answer = Answer::default();
    let (mut budget, bare) = (size, request.compact);
    for turned in turned {
        let (pointed, in_time) = timely(pointer(asked, turned))?;
        let Some((at, copies)) = pointed else {
            answer.partial = answer.partial.or_else(|| (!in_time).then(|| LATE.to_owned()));
            continue;
        };
        let span = &turned.span;
        let Some(held) = asked.held.get(sift_core::num::at(span.scope)) else { continue };
        let (texts, io) = (&span.part.opened.texts, held.collection.io(asked.deadline));
        let shown = budget > at.len() && !asked.late() && !bare;
        let lines = if shown { texts.lines(io, span.content, span.first_line, span.last_line) } else { Ok(Vec::new()) };
        let ((lines, read), (under, headed)) =
            (timely(lines)?, timely(texts.under(io, span.content, span.first_line))?);
        let (fields, named) = timely(shown_fields(span, io, &request.fields))?;
        if asked.late() || !read || !headed || !named {
            answer.partial = Some(LATE.to_owned());
        }
        let (text, under) = (lines.join("\n"), under.join(" > "));
        answer.place(&mut budget, Hit { at, under, text, copies, phrasings: turned.phrasings.clone(), fields }, bare);
    }
    Ok(answer)
}

fn shown_fields(span: &Span<'_>, io: Io<'_>, names: &[String]) -> Result<Vec<(String, String)>, Failure> {
    let texts = &span.part.opened.texts;
    let content = if names.is_empty() { None } else { texts.content(io, span.content)? };
    Ok(content.map(|content| texts.fields(io, &content)).transpose()?.map_or_else(Vec::new, |held| chosen(held, names)))
}

fn unheld(scopes: &[Scope], filter: &Filter, deadline: Deadline) -> Result<Vec<String>, Refusal> {
    let mut notes = Vec::new();
    for key in named(filter) {
        let mut lacking = Vec::new();
        for scope in scopes {
            if !holds(scope.collection.io(deadline), &scope.collection.snapshot(), &key)? {
                lacking.push(scope.name.as_str());
            }
        }
        if lacking.len() == scopes.len() {
            let mut known = Vec::new();
            for scope in scopes {
                let held = fields(scope.collection.io(deadline), &scope.collection.snapshot())?;
                known.extend(held.into_iter().map(|field| field.name));
            }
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
    let io = held.collection.io(asked.deadline);
    let Some(content) = span.part.opened.texts.content(io, span.content)? else { return Ok(None) };
    let paths = held.snapshot.catalog().holders(io, &content.hash, MOST_COPIES + 1)?;
    let Some((first, copies)) = paths.split_first() else { return Ok(None) };
    let name = &held.name;
    let at = format!("{name}/{first}:{}-{}", span.first_line, span.last_line);
    Ok(Some((at, copies.iter().map(|path| format!("{name}/{path}")).collect())))
}

type Absent = Vec<(String, Option<String>)>;

fn unquoted(asked: &Asked<'_>, queries: &[Arc<Query>], words: &ByWords, named: &Absent) -> Absent {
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

fn prepared(asked: &Asked<'_>, parsed: Vec<Query>, notes: &mut Vec<String>) -> (Vec<Arc<Query>>, Absent, bool) {
    if parsed.iter().any(|query| query.cut) {
        notes.push(format!(
            "a phrasing of more than {MOST_TERMS} words was searched by words for its first {MOST_TERMS}; a model, where \
             set, read it whole"
        ));
    }
    let (mut absent, mut queries, mut looked) = (Vec::new(), Vec::new(), true);
    for mut query in parsed {
        match expanded(asked, &mut query) {
            Ok(found) => {
                notes.extend(found.notes);
                join(&mut absent, found.absent);
            }
            Err(Failure::Late(_)) => looked = false,
            Err(failure) => notes.push(format!("words were looked up in part: {failure}")),
        }
        queries.push(Arc::new(query));
    }
    (queries, absent, looked)
}

fn join(absent: &mut Absent, more: Absent) {
    for word in more {
        if !absent.iter().any(|(held, _)| *held == word.0) {
            absent.push(word);
        }
    }
}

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
