use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Deadline, Moment};
use sift_index::collection::{Collection, prove_doubts, retried};
use sift_sched::chain::Chain;
use sift_sched::pool::{Lost, Pool, alongside, threads};
use sift_store::failure::Failure;

use crate::asked_again::Asks;
use crate::attach::forget_withheld;
use crate::draining::{Carried, Draining, feed_more, unlisted};
use crate::encode::encode;
use crate::gained::{Gained, told_at_the_end};
use crate::pass::{Stopped, ending};
use crate::plan::{Plan, ReaderGiven};
use crate::reading::{Finishing, ReadBeside, draw, read};
use crate::report::{Heard, ReadingEnd, ReadingsSoFar, Report};
use crate::run::{Run, ask_work};
use crate::source::Source;
use crate::stages::stages;
use crate::telling::{SyncListener, SyncTelling, WordsTold, report_of};
use crate::work::{Enlisted, Word, Work, settled};

const PROOF: Duration = Duration::from_mins(30);
const PASSAGES_LEFT: &str = "its passages cannot be encoded";
const PAGES_LEFT: &str = "its pages cannot be read";

struct Errand<'a> {
    pool: &'a Pool,
    collection: &'a Arc<Collection>,
    source: Arc<dyn Source>,
    plan: Plan,
    hear: &'a (dyn Fn(Heard) + Sync),
    started: Moment,
    gained: Mutex<Gained>,
}

struct Finish {
    ended: Result<Report, Failure>,
    lost: Option<Failure>,
}

pub fn sync(pool: &Pool, collection: &Arc<Collection>, source: Arc<dyn Source>, plan: Plan) -> Result<Report, Failure> {
    watched(pool, collection, source, plan, &|_| {})
}

pub fn watched(
    pool: &Pool,
    collection: &Arc<Collection>,
    source: Arc<dyn Source>,
    plan: Plan,
    hear: &(dyn Fn(Heard) + Sync),
) -> Result<Report, Failure> {
    let started = collection.clock().now();
    prove_doubts(collection, Deadline::within(collection.clock(), PROOF));
    let errand = Errand { pool, collection, source, plan, hear, started, gained: Mutex::default() };
    let lost = |attempt: &Finish| attempt.lost.as_ref().is_some_and(|lost| forsaken(collection, lost));
    retried(|| attempted(&errand), lost).ended
}

pub(crate) fn forsaken(collection: &Collection, lost: &Failure) -> bool {
    sift_index::collection::forsaken(collection, lost, Deadline::within(collection.clock(), PROOF))
}

fn attempted(errand: &Errand<'_>) -> Finish {
    let (source, collected) = (Arc::clone(&errand.source), Arc::clone(errand.collection));
    let earlier = locked(&errand.gained).changes;
    let run = match Run::new(source, collected, errand.plan.clone(), threads(errand.pool), earlier) {
        Ok(run) => Arc::new(run),
        Err(failure) => return Finish { lost: Some(failure.clone()), ended: Err(failure) },
    };
    let ended = carried_out(errand, &run);
    let mut gained = locked(&errand.gained);
    *gained = gained.with(&run);
    let ended = ended.map(|report| gained.told(&run, report));
    let failed = run.encoding.as_ref().and_then(|pass| pass.failed());
    let unread = if let Some(Stopped::Store(failure)) = failed { Some(failure) } else { None };
    let mut met = ended.as_ref().err().cloned().into_iter().chain(unread);
    Finish { lost: met.find(|failure| failure.unusable().is_some()), ended }
}

fn carried_out(errand: &Errand<'_>, run: &Arc<Run>) -> Result<Report, Failure> {
    let enlisted = Enlisted::with(errand.pool, stages(run));
    let chain = Arc::clone(&enlisted.chain);
    if let Some(pass) = &run.encoding {
        pass.arm();
        feed_more(run, &chain, Asks::First);
    }
    ask_work(run);
    chain.feed(0, Work::Word(Word::Folder(String::new())), 1);
    let telling = SyncListener { hear: errand.hear, started: errand.started, gained: &errand.gained };
    let heard = SyncTelling { run, chain: &chain, listener: &telling, told: WordsTold::NotYet };
    let main = drive(Draining::of(&chain, run, heard), &chain, run, errand);
    let left = enlisted.leave();
    let told = told_at_the_end(run);
    let forgotten = run.encoding.as_deref().map_or(Ok(()), forget_withheld);
    let ended = run.ended();
    let faultless = forgotten.and_then(|()| ended.fault.clone().map_or(Ok(()), Err));
    settled(main.and(faultless), left, &run.plan.source)?;
    let told = told?;
    if let Some(unlisted) = unlisted(&ended.failed) {
        let reason = unlisted.reason.clone();
        return Err(Failure::Refused { path: run.plan.source.clone().into(), reason });
    }
    Ok(report_of(run, &chain, &telling, &ended, told))
}

fn drive(draining: Draining<'_>, chain: &Arc<Chain<Work>>, run: &Arc<Run>, errand: &Errand<'_>) -> Result<(), Failure> {
    let Some(pass) = &run.encoding else { return carry_on(draining, chain, run, errand) };
    let main = |refused: Option<&Lost>| {
        let _ending = ending(pass);
        let unstarted = |lost: &Lost| {
            let path = PathBuf::from(&run.plan.source);
            Err(Failure::Refused { path, reason: format!("{PASSAGES_LEFT}: {lost}: sync again") })
        };
        refused.map_or_else(|| carry_on(draining, chain, run, errand), unstarted)
    };
    alongside(&working("encode", errand.collection), vec![|| encode(pass, chain, errand.hear)], main).main
}

type ReadingJob<'a> = Box<dyn FnOnce() + Send + 'a>;

fn carry_on(
    mut draining: Draining<'_>,
    chain: &Arc<Chain<Work>>,
    run: &Arc<Run>,
    errand: &Errand<'_>,
) -> Result<(), Failure> {
    let carried = draining.carry()?;
    let Some(reading) = run.reading.as_ref().filter(|_| carried == Carried::UntilPagesWait) else { return Ok(()) };
    let models = match &reading.plan.reading {
        ReaderGiven::Ready(models) => models,
        ReaderGiven::Unfit { why } => {
            reading.end(ReadingEnd::Failed(why.clone()));
            draining.begin_reading();
            return draining.carry().map(drop);
        }
    };
    (errand.hear)(Heard::Readings(ReadingsSoFar::Unwritten));
    let mut jobs: Vec<ReadingJob<'_>> =
        vec![Box::new(|| read(run, &ReadBeside { reading, models }, chain, errand.hear))];
    for _ in 0..reading.plan.drawers.count.max(1) {
        jobs.push(Box::new(|| draw(run, reading)));
    }
    let main = |refused: Option<&Lost>| {
        let _finishing = Finishing { reading };
        if let Some(lost) = refused {
            reading.end(ReadingEnd::Failed(format!("{PAGES_LEFT}: {lost}")));
        }
        draining.begin_reading();
        draining.carry().map(drop)
    };
    alongside(&working("read", errand.collection), jobs, main).main
}

pub(crate) fn working(task: &str, collection: &Collection) -> String {
    format!("sift-{task}-{}", collection.folder().file_name().unwrap_or_default().to_string_lossy())
}
