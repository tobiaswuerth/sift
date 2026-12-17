pub mod answer;
mod fuse;
mod gather;
mod meaning;
pub mod read;
mod spans;

use std::sync::Arc;

use sift_core::query::parsed;
use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_index::snapshot::Snapshot;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;

use crate::answer::{Answer, Hit, Refusal, Request};
use crate::fuse::fused;
use crate::gather::{Asked, gathered};
use crate::meaning::meant;
use crate::spans::{Span, spans};

const LATE: &str = "the deadline passed before the answer was whole";

pub fn search(
    pool: &Pool,
    collection: &Arc<Collection>,
    request: &Request,
    deadline: Deadline,
    encoder: Option<&Arc<dyn Encoder>>,
) -> Result<Answer, Refusal> {
    let clock = collection.clock();
    let started = clock.now();
    let query = Arc::new(parsed(&request.query)?);
    let snapshot = collection.snapshot();
    let asked = Asked { pool, collection, snapshot: &snapshot, deadline };
    let parsed = clock.now();
    let words = gathered(&asked, &query)?;
    let meant = meant(&asked, encoder, &request.query);
    let found = clock.now();
    let both = [words.candidates.as_slice(), meant.found.candidates.as_slice()];
    let candidates = if meant.found.candidates.is_empty() { words.candidates.clone() } else { fused(&both) };
    let mut answer = filled(&asked, &spans(&snapshot, &candidates), request.size)?;
    let late = answer.partial.is_some() || !words.whole || !meant.found.whole;
    let notes: Vec<String> = meant.note.into_iter().chain(late.then(|| LATE.to_owned())).collect();
    answer.partial = (!notes.is_empty()).then(|| notes.join("; "));
    let steps = [("parse", parsed.since(started)), ("gather", found.since(parsed))];
    answer.steps = steps.into_iter().chain([("assemble", clock.now().since(found))]).collect();
    Ok(answer)
}

fn filled(asked: &Asked<'_>, spans: &[Span<'_>], size: usize) -> Result<Answer, Failure> {
    let io = asked.collection.io(asked.deadline);
    let mut answer = Answer::default();
    let mut budget = size;
    let pointed = spans.iter().filter_map(|span| Some((span, pointer(asked.snapshot, span)?)));
    for (span, (at, copies)) in pointed {
        let texts = &span.part.opened.texts;
        let late = asked.deadline.passed(asked.collection.clock());
        let wanted = budget > at.len() && !late;
        let lines =
            if wanted { texts.lines(io, span.content, span.first_line, span.last_line) } else { Ok(Vec::new()) };
        let read = match lines {
            Err(Failure::Late(_)) => None,
            other => Some(other?),
        };
        if late || read.is_none() {
            answer.partial = Some(LATE.to_owned());
        }
        let text = read.unwrap_or_default().join("\n");
        let under = texts.under(span.content, span.first_line).join(" > ");
        let cost = at.len() + under.len() + text.len();
        if !text.is_empty() && cost <= budget {
            budget -= cost;
            answer.hits.push(Hit { at, under, text, copies });
        } else if at.len() <= budget {
            budget -= at.len();
            answer.left_out.push(at);
        } else {
            answer.more += 1;
        }
    }
    Ok(answer)
}

fn pointer(snapshot: &Snapshot, span: &Span<'_>) -> Option<(String, Vec<String>)> {
    let content = span.part.opened.texts.hash(span.content)?;
    let paths = snapshot.paths(&content);
    let (first, copies) = paths.split_first()?;
    let at = format!("{first}:{}-{}", span.first_line, span.last_line);
    Some((at, copies.iter().map(|path| (*path).to_owned()).collect()))
}
