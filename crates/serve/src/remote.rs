use std::time::Duration;

use sift_search::answer::{Answer, Hit};

use crate::call::Call;
use crate::home::Remote;
use crate::http::{Posted, post};
use crate::json::{calls, replies};

pub(crate) fn called(remote: &Remote, call: &Call, wait: Duration) -> Result<Vec<u8>, String> {
    let body = calls::encoded(call);
    match post(&remote.address, &format!("/v1/{}", call.name()), &remote.token, &body, wait) {
        Ok(answered) if answered.status == 200 => Ok(answered.body),
        Ok(answered) => Err(replies::fault(&answered.body)),
        Err(Posted::Unreachable(reason) | Posted::Failed(reason)) => Err(reason),
    }
}

pub(crate) fn renamed(at: &str, from: &str, to: &str) -> Option<String> {
    at.strip_prefix(from)?.strip_prefix('/').map(|rest| format!("{to}/{rest}"))
}

pub(crate) fn answered(name: &str, remote: &Remote, called: Option<Result<Vec<u8>, String>>) -> Answer {
    let decoded =
        called.unwrap_or_else(|| Err("the call broke off".to_owned())).and_then(|body| replies::answer(&body));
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
    if answers.len() == 1 {
        return answers.into_iter().next().unwrap_or_default();
    }
    let mut merged = Answer::default();
    let mut budget = size;
    let notes: Vec<String> = answers.iter().filter_map(|answer| answer.partial.clone()).collect();
    merged.partial = (!notes.is_empty()).then(|| notes.join("; "));
    merged.more = answers.iter().map(|answer| answer.more).sum();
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
