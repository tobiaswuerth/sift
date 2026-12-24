use std::collections::HashSet;
use std::time::Duration;

use sift_core::fields::HeldFields;
use sift_sched::pool::{Lost, alongside};
use sift_search::answer::{Answer, Form, Hit, Lines};
use sift_search::cut::cut_noted;
use sift_search::fields::{STILL_COUNTED, chosen};
use sift_search::fitted;
use sift_search::read::Excerpt;

use crate::access::Granted;
use crate::call::{Call, Reading};
use crate::config::Remote;
use crate::fault::Fault;
use crate::reply::{Described, Reply, Synced};
use crate::veil::{noted_afar, said_afar};

pub trait Far: Send + Sync {
    fn call(&self, remote: &Remote, call: &Call, patience: Duration) -> Result<Reply, Fault>;
}

pub(crate) type Called = Result<Result<Reply, Fault>, Lost>;

pub(crate) struct Distant {
    pub(crate) name: String,
    pub(crate) remote: Remote,
}

fn settled(called: Called) -> Result<Reply, Fault> {
    called.unwrap_or_else(|lost| Err(Fault::Unreachable(format!("the call to the remote engine was lost: {lost}"))))
}

fn other() -> Fault {
    Fault::Unreachable("the remote engine answered another call than the one asked".to_owned())
}

const ADDRESSES: usize = 2;
const MOST_ADDRESS: usize = 128 << 10;
const TOO_LONG: &str = "the remote engine answered more than it was asked";

impl Distant {
    fn local(&self, at: &str) -> Option<String> {
        at.strip_prefix(&self.remote.collection)?.strip_prefix('/').map(|rest| format!("{}/{rest}", self.name))
    }

    pub(crate) fn within<'a>(&self, pointer: &'a str) -> Option<&'a str> {
        pointer.strip_prefix(&self.name)?.strip_prefix('/')
    }

    pub(crate) fn answered(&self, called: Called, reach: &Granted) -> Answer {
        let mut answer = match settled(called) {
            Ok(Reply::Answer(answer)) => answer,
            Ok(_) => return left_out(&self.name, &said_afar(reach, &other())),
            Err(fault) => return left_out(&self.name, &said_afar(reach, &fault)),
        };
        let hits = std::mem::take(&mut answer.hits).into_iter();
        answer.hits = hits
            .filter_map(|hit| {
                let copies = hit.copies.iter().filter_map(|copy| self.local(copy)).collect();
                Some(Hit { at: self.local(&hit.at)?, copies, ..hit })
            })
            .collect();
        answer.left_out = answer.left_out.iter().filter_map(|at| self.local(at)).collect();
        answer.partial = answer.partial.map(|partial| noted_afar(reach, &self.name, &partial));
        answer
    }

    pub(crate) fn read(
        &self,
        far: &dyn Far,
        within: &str,
        wanted: Excerpt<'_>,
        patience: Duration,
    ) -> Result<Lines, Fault> {
        let asked = format!("{}/{within}", self.remote.collection);
        let longer = self.name.len().saturating_sub(self.remote.collection.len()).saturating_mul(ADDRESSES);
        let size = wanted.size.saturating_sub(longer).max(1);
        let (shape, fields) = (wanted.shape.clone(), wanted.fields.to_vec());
        let call = Call::Read(Reading { pointers: vec![asked], size, shape, fields });
        let reply = far.call(&self.remote, &call, patience).map_err(|fault| Fault::Unreachable(fault.to_string()))?;
        let Reply::Documents(documents) = reply else { return Err(other()) };
        if let Some(missed) = documents.failed.into_iter().next() {
            return Err(Fault::Unreachable(missed.reason));
        }
        let nothing = || Fault::Unreachable("the remote engine read nothing".to_owned());
        let lines = documents.read.into_iter().next().ok_or_else(nothing)?;
        let at = self.local(&lines.at).ok_or_else(other)?;
        let rest = lines.rest.as_deref().map(|rest| self.local(rest).ok_or_else(other)).transpose()?;
        let addressed = at.len().max(rest.as_ref().map_or(0, String::len));
        if lines.text.len() > wanted.size || addressed > MOST_ADDRESS {
            return Err(Fault::Unreachable(TOO_LONG.to_owned()));
        }
        let mut held = HeldFields::default();
        for field in chosen(lines.fields, wanted.fields) {
            held.hold(&field.name, &field.value);
        }
        let note = lines.note.as_deref().map(|note| cut_noted(note).to_owned());
        Ok(Lines { at, text: lines.text, rest, note, fields: held.into_values() })
    }

    pub(crate) fn synced(&self, called: Called) -> Synced {
        let found = match settled(called) {
            Ok(Reply::Synced(synced)) => Ok(synced.into_iter().find(|synced| synced.name == self.remote.collection)),
            Ok(_) => Err(other()),
            Err(fault) => Err(fault),
        };
        match found {
            Ok(Some(found)) => Synced { name: self.name.clone(), ..found },
            Ok(None) => Synced::failed(&self.name, "the remote engine did not report it"),
            Err(fault) => Synced::failed(&self.name, fault),
        }
    }

    fn described(&self, called: Called) -> Described {
        let place = format!("{} at {}", self.remote.collection, self.remote.address);
        let unreachable = |reason: &dyn std::fmt::Display| Described {
            name: self.name.clone(),
            source: place.clone(),
            fault: Some(reason.to_string()),
            ..Described::default()
        };
        match settled(called) {
            Ok(Reply::Collections(listed)) => {
                let found = listed.into_iter().find(|found| found.name == self.remote.collection);
                found.map_or_else(
                    || unreachable(&"it holds no such collection"),
                    |found| Described {
                        name: self.name.clone(),
                        source: place.clone(),
                        note: found.note.as_ref().map(|_| STILL_COUNTED.to_owned()),
                        ..found
                    },
                )
            }
            Ok(_) => unreachable(&other()),
            Err(fault) => unreachable(&fault),
        }
    }
}

fn left_out(name: &str, why: &str) -> Answer {
    Answer { partial: Some(format!("{name} was left out: {why}")), ..Answer::default() }
}

pub(crate) fn described(far: &dyn Far, distant: &[Distant], patience: Duration) -> Vec<Described> {
    let calls: Vec<_> =
        distant.iter().map(|distant| move || far.call(&distant.remote, &Call::Collections, patience)).collect();
    let called = alongside(calls, || ()).jobs;
    distant.iter().zip(called).map(|(distant, called)| distant.described(called)).collect()
}

pub(crate) fn merged(answers: Vec<Answer>, size: usize, form: Form) -> Answer {
    if let [one] = answers.as_slice()
        && one.cost() <= size
    {
        return answers.into_iter().next().unwrap_or_default();
    }
    let mut merged = Answer::default();
    let mut notes: Vec<String> = answers.iter().filter_map(|answer| answer.partial.clone()).collect();
    merged.more = answers.iter().fold(0, |more, answer| more.saturating_add(answer.more));
    let absent =
        |answer: &Answer| -> HashSet<String> { answer.absent.iter().map(|missing| missing.word.clone()).collect() };
    let others: Vec<HashSet<String>> = answers.iter().skip(1).map(absent).collect();
    let first = answers.first().into_iter().flat_map(|answer| &answer.absent);
    let nowhere = first.filter(|missing| others.iter().all(|other| other.contains(&missing.word)));
    merged.absent = fitted(nowhere.cloned().collect(), size.div_euclid(2), &mut notes);
    merged.partial = (!notes.is_empty()).then(|| notes.join("; "));
    let mut budget = size.saturating_sub(merged.noted());
    let mut pointers = Vec::new();
    let mut queues = Vec::new();
    for answer in answers {
        pointers.push(answer.left_out.into_iter());
        queues.push(answer.hits.into_iter());
    }
    in_turns(&mut queues, |hit| merged.place(&mut budget, hit, form));
    let mut pointed: Vec<_> = pointers.into_iter().map(|pointers| pointers.map(pointed)).collect();
    in_turns(&mut pointed, |hit| merged.place(&mut budget, hit, Form::Whole));
    merged
}

fn pointed(at: String) -> Hit {
    Hit {
        at,
        under: String::new(),
        text: String::new(),
        copies: Vec::new(),
        phrasings: vec![0],
        fields: Vec::new(),
        marked: false,
        cut: false,
        focus: None,
    }
}

fn in_turns<T>(queues: &mut [impl Iterator<Item = T>], mut take: impl FnMut(T)) {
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
