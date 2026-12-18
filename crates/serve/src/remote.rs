use std::collections::HashSet;
use std::convert::identity;
use std::time::Duration;

use sift_core::query::MOST_TERMS;
use sift_sched::pool::alongside;
use sift_search::answer::{Answer, Hit, Lines};

use sift_search::read::Shape;

use crate::call::{Call, Reading};
use crate::home::Remote;
use crate::http::{Posted, Within, post};
use crate::json::{calls, replies};
use crate::reply::Described;

const SLACK: Duration = Duration::from_secs(2);

pub(crate) type Remotes = Vec<(String, Remote)>;

pub(crate) fn called(remote: &Remote, call: &Call, within: Within<'_>) -> Result<Vec<u8>, String> {
    let body = calls::encoded(call);
    match post(&remote.address, (&format!("/v1/{}", call.name()), &remote.token), &body, within) {
        Ok(answered) if answered.status == 200 => Ok(answered.body),
        Ok(answered) => Err(replies::fault(&answered.body)),
        Err(Posted::Unreachable(reason) | Posted::Gone(reason) | Posted::Failed(reason)) => Err(reason),
    }
}

/// The answer of a call run beside the others, or that it broke off.
pub(crate) fn settled<T>(called: Option<Result<T, String>>) -> Result<T, String> {
    called.ok_or("the call broke off".to_owned()).and_then(identity)
}

pub(crate) fn renamed(at: &str, from: &str, to: &str) -> Option<String> {
    at.strip_prefix(from)?.strip_prefix('/').map(|rest| format!("{to}/{rest}"))
}

pub(crate) fn answered(name: &str, remote: &Remote, called: Option<Result<Vec<u8>, String>>) -> Answer {
    let decoded = settled(called).and_then(|body| replies::answer(&body));
    let mut answer = match decoded {
        Ok(answer) => answer,
        Err(reason) => return Answer { partial: Some(format!("{name} was left out: {reason}")), ..Answer::default() },
    };
    let from = &remote.collection;
    let hits = std::mem::take(&mut answer.hits).into_iter();
    answer.hits = hits
        .filter_map(|hit| {
            let copies = hit.copies.iter().filter_map(|copy| renamed(copy, from, name)).collect();
            Some(Hit { at: renamed(&hit.at, from, name)?, copies, ..hit })
        })
        .collect();
    answer.left_out = answer.left_out.iter().filter_map(|at| renamed(at, from, name)).collect();
    answer.partial = answer.partial.map(|partial| format!("{name}: {partial}"));
    answer
}

pub(crate) fn merged(answers: Vec<Answer>, size: usize) -> Answer {
    // One answer within its size is kept whole, with its timings; any other is placed anew, so that a remote engine
    // that ignores the size cannot widen the answer.
    if let [one] = answers.as_slice()
        && one.cost() <= size
    {
        return answers.into_iter().next().unwrap_or_default();
    }
    let mut merged = Answer::default();
    let notes: Vec<String> = answers.iter().filter_map(|answer| answer.partial.clone()).collect();
    merged.partial = (!notes.is_empty()).then(|| notes.join("; "));
    merged.more = answers.iter().fold(0, |more, answer| more.saturating_add(answer.more));
    // A query holds at most MOST_TERMS words, so no answer names more absent ones; an engine that does is cut short.
    let absent = |answer: &Answer| -> HashSet<String> {
        answer.absent.iter().take(MOST_TERMS).map(|(word, _)| word.clone()).collect()
    };
    let others: Vec<HashSet<String>> = answers.iter().skip(1).map(absent).collect();
    let first = answers.first().map(|answer| answer.absent.iter().take(MOST_TERMS).cloned().collect::<Vec<_>>());
    merged.absent = first
        .unwrap_or_default()
        .into_iter()
        .filter(|(word, _)| others.iter().all(|other| other.contains(word)))
        .collect();
    // The notes are kept whole, as they say what the answer lacks; the hits and pointers fill what they leave.
    let mut budget = size.saturating_sub(merged.noted());
    let mut pointers = Vec::new();
    let mut queues = Vec::new();
    for answer in answers {
        pointers.push(answer.left_out.into_iter());
        queues.push(answer.hits.into_iter());
    }
    taken(&mut queues, |hit| merged.place(&mut budget, hit));
    let mut pointed: Vec<_> = pointers.into_iter().map(|pointers| pointers.map(pointed)).collect();
    taken(&mut pointed, |hit| merged.place(&mut budget, hit));
    merged
}

fn pointed(at: String) -> Hit {
    Hit { at, under: String::new(), text: String::new(), copies: Vec::new(), phrasings: vec![0] }
}

fn taken<T>(queues: &mut [impl Iterator<Item = T>], mut take: impl FnMut(T)) {
    let mut left = true;
    while left {
        left = false;
        for queue in queues.iter_mut() {
            if let Some(item) = queue.next() {
                take(item);
                left = true;
            }
        }
    }
}

/// Reads the document `rest` below the remote collection that this home names `name`.
pub(crate) fn read_remote(
    (name, remote): (&str, &Remote),
    rest: &str,
    (shape, size): (&Shape, usize),
    (span, clock): Within<'_>,
) -> Result<Lines, String> {
    let asked = format!("{}/{rest}", remote.collection);
    let call = Call::Read(Reading { pointers: vec![asked], size, shape: shape.clone() });
    let documents = replies::documents(&called(remote, &call, (span + SLACK, clock))?)?;
    if let Some((_, reason)) = documents.failed.into_iter().next() {
        return Err(reason);
    }
    let lines = documents.read.into_iter().next().ok_or("the remote engine read nothing")?;
    let at = renamed(&lines.at, &remote.collection, name).ok_or("the remote engine answered for another collection")?;
    let rest = lines.rest.and_then(|rest| renamed(&rest, &remote.collection, name));
    Ok(Lines { at, text: lines.text, rest })
}

pub(crate) fn remote_described(remotes: &Remotes, within: Within<'_>) -> Vec<Described> {
    let calls: Vec<_> = remotes.iter().map(|(_, remote)| move || called(remote, &Call::Collections, within)).collect();
    let (called, ()) = alongside(calls, || ());
    let mut listed = Vec::new();
    for ((name, remote), called) in remotes.iter().zip(called) {
        let decoded = settled(called).and_then(|body| replies::collections(&body));
        let found = decoded.map(|found| found.into_iter().find(|found| found.name == remote.collection));
        listed.push(match found {
            Ok(Some(found)) => Described {
                name: name.clone(),
                source: format!("{} at {}", remote.collection, remote.address),
                ..found
            },
            Ok(None) => unreachable(name, remote, "it holds no such collection"),
            Err(reason) => unreachable(name, remote, &reason),
        });
    }
    listed
}

fn unreachable(name: &str, remote: &Remote, reason: &str) -> Described {
    let source = format!("{} at {}: {reason}", remote.collection, remote.address);
    Described { name: name.to_owned(), source, ..Described::default() }
}
