use std::error::Error;
use std::time::Duration;

use sift_core::held::Asker;
use sift_engine::access::Granted;
use sift_engine::call::{AnswerTime, Call, Syncing};
use sift_engine::engine::{Engine, call_with};
use sift_engine::fault::Fault;
use sift_engine::reply::{Described, Detail, Reply, SyncPhase, Synced};
use sift_testkit::clock::until;

use crate::rig::{listed, owned, status};

const MOMENT: Duration = Duration::from_nanos(1);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wait {
    Nothing,
    Words,
    Meaning,
    Pages,
}

fn answering(collections: &[&str], answer: AnswerTime) -> Call {
    Call::Sync(Syncing { collections: owned(collections), answer: Some(answer) })
}

pub(crate) fn syncing(collections: &[&str], wait: Wait) -> Call {
    answering(
        collections,
        if wait == Wait::Nothing { AnswerTime::Within(Duration::ZERO) } else { AnswerTime::OnceDone },
    )
}

fn synced(reply: Reply) -> Result<Vec<Synced>, Box<dyn Error>> {
    let Reply::Synced(synced) = reply else { return Err(format!("a sync was answered with {reply:?}").into()) };
    Ok(synced)
}

pub(crate) struct Asked<'a> {
    pub(crate) engine: &'a Engine,
    pub(crate) collections: &'a [&'a str],
    pub(crate) reach: Granted,
}

impl Asked<'_> {
    pub(crate) fn told_once(&self, holds: impl Fn() -> bool) -> Result<Vec<Synced>, Box<dyn Error>> {
        let call = answering(self.collections, AnswerTime::Within(MOMENT));
        let clock = &self.engine.home().clock;
        let move_on = || {
            if holds() {
                clock.rest(MOMENT);
            }
        };
        let reply = std::thread::scope(|scope| {
            let asked = scope.spawn(|| call_with(self.engine, &call, &self.reach, &Asker::default()));
            until(|| {
                move_on();
                asked.is_finished()
            });
            asked.join().unwrap_or_else(|_broke| Err(Fault::Failed("the asking thread broke off".to_owned())))
        })?;
        synced(reply)
    }
}

fn stands(engine: &Engine, collections: &[&str], phase: SyncPhase) -> bool {
    let named = |one: &Described| collections.is_empty() || collections.contains(&one.name.as_str());
    listed(engine).is_ok_and(|all| {
        let asked: Vec<Described> = all.into_iter().filter(named).collect();
        let there =
            |one: &Described| one.syncing.map_or(one.documents > 0, |now| now >= phase && now < SyncPhase::Merging);
        asked.iter().any(|one| one.syncing.is_some()) && asked.iter().all(there)
    })
}

pub(crate) fn sync(engine: &Engine, collections: &[&str], wait: Wait) -> Result<Vec<Synced>, Box<dyn Error>> {
    let asked = Asked { engine, collections, reach: Granted::Everything };
    match wait {
        Wait::Nothing | Wait::Pages => synced(engine.call(&syncing(collections, wait))?),
        Wait::Words => asked.told_once(|| stands(engine, collections, SyncPhase::Meaning)),
        Wait::Meaning => asked.told_once(|| stands(engine, collections, SyncPhase::Pages)),
    }
}

fn told_alone(engine: &Engine, name: &str, reach: Granted, holds: impl Fn() -> bool) -> Result<Synced, Box<dyn Error>> {
    Ok(Asked { engine, collections: &[name], reach }.told_once(holds)?.pop().ok_or("one collection was synced")?)
}

pub(crate) fn taking_up(engine: &Engine, name: &str, reach: Granted) -> Result<Synced, Box<dyn Error>> {
    let taken = |one: &Detail| {
        one.described.name == name && one.pages.told.taken_up && one.described.syncing == Some(SyncPhase::Pages)
    };
    told_alone(engine, name, reach, || status(engine).is_ok_and(|seen| seen.collections.iter().any(taken)))
}

pub(crate) fn taking_over(engine: &Engine, name: &str, documents: u64) -> Result<Synced, Box<dyn Error>> {
    let over = |one: &Described| {
        one.name == name
            && one.documents == documents
            && one.syncing.is_some_and(|now| now > SyncPhase::Words && now < SyncPhase::Merging)
    };
    told_alone(engine, name, Granted::Everything, || listed(engine).is_ok_and(|all| all.iter().any(over)))
}
