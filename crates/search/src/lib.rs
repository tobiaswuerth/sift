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
use sift_core::query::{Query, parsed};
use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_index::snapshot::Snapshot;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;

use crate::answer::{Answer, Hit, Refusal, Request, Scope, checked};
use crate::expand::expanded;
use crate::fields::{fields, holds, named};
use crate::fuse::fused;
use crate::gather::{Asked, gathered};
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
    encoder: Result<&Arc<dyn Encoder>, &str>,
) -> Result<Answer, Refusal> {
    checked(request)?;
    let first = scopes.first().ok_or_else(|| Refusal::Request("there is no collection to search".to_owned()))?;
    let clock = first.collection.clock();
    let started = clock.now();
    let parsed_queries: Vec<Query> = request.queries.iter().map(|query| parsed(query)).collect::<Result<_, _>>()?;
    let filter = request.filter.as_deref().map(filter).transpose()?;
    let mut notes = filter.as_ref().map(|filter| unheld(scopes, filter)).transpose()?.unwrap_or_default();
    let asked = Asked::new(pool, scopes, clock, (deadline, filter));
    let mut absent: Vec<(String, Option<String>)> = Vec::new();
    let mut queries: Vec<Arc<Query>> = Vec::new();
    for mut query in parsed_queries {
        let found = expanded(&asked, &mut query);
        notes.extend(found.notes);
        absent.extend(
            found
                .absent
                .into_iter()
                .filter(|(word, _)| !absent.iter().any(|(held, _)| held == word))
                .collect::<Vec<_>>(),
        );
        queries.push(Arc::new(query));
    }
    let parsed = clock.now();
    let words = gathered(&asked, &queries);
    let meant = meant(&asked, encoder, &queries, &words.barred);
    let found = clock.now();
    let lists = words.found.iter().zip(&meant.found).map(|(words, meant)| {
        let candidates = if meant.candidates.is_empty() {
            words.candidates.clone()
        } else {
            fused(&[&words.candidates, &meant.candidates])
        };
        spans(&asked, &candidates)
    });
    let turned = interleaved(lists.collect());
    let mut answer = filled(&asked, &turned, request.size)?;
    let whole = words.found.iter().chain(&meant.found).all(|found| found.whole);
    let late = (answer.partial.is_some() || !whole).then(|| LATE.to_owned());
    notes.extend(words.faults.into_iter().chain(meant.note).chain(late));
    answer.partial = (!notes.is_empty()).then(|| notes.join("; "));
    answer.absent = absent;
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
