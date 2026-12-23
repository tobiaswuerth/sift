use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::time::{Deadline, Moment};
use sift_index::collection::{Collection, retried};
use sift_sched::chain::Chain;
use sift_sched::pool::{Alongside, Pool, alongside};
use sift_store::failure::Failure;

use crate::attach::{attach, forget_withheld, name_withheld};
use crate::encode::encode;
use crate::feed::{AHEAD, Due, feed_due, owing};
use crate::merge::{Fold, Limits, PRESSURE_FAN, due, joins, room};
use crate::pass::{Pass, Stopped, ending, held, numberless, recalled, release, restarts};
use crate::plan::{MOST_FOLDS, MOST_LIVE, Plan};
use crate::publish::{Changes, Round, publish};
use crate::report::{Heard, Loss, MOST_NAMED, Report, Skipped};
use crate::run::{Ended, Failed, Run, ask_work, quiet, viewed};
use crate::seal::crowd;
use crate::source::Source;
use crate::stages::{INDEX, MERGE, stages};
use crate::work::{Enlisted, Word, Work, settled};

const PROOF: Duration = Duration::from_secs(60);

struct Errand<'a> {
    pool: &'a Pool,
    collection: &'a Arc<Collection>,
    source: Arc<dyn Source>,
    plan: Plan,
    hear: &'a (dyn Fn(Heard) + Sync),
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
    let errand = Errand { pool, collection, source, plan, hear };
    let proving = || Deadline::within(collection.clock(), PROOF);
    let forsaken = |failure: &Failure| collection.turn().forsake(failure, proving());
    retried(|| attempted(&errand), |ended| ended.as_ref().err().is_some_and(forsaken))
}

fn attempted(errand: &Errand<'_>) -> Result<Report, Failure> {
    let (pool, collection) = (errand.pool, errand.collection);
    let started = collection.clock().now();
    let run = Arc::new(Run::new(Arc::clone(&errand.source), Arc::clone(collection), errand.plan.clone()));
    let enlisted = Enlisted::with(pool, stages(&run));
    let chain = Arc::clone(&enlisted.chain);
    if run.encoding.as_ref().is_some_and(|pass| pass.arm(Duration::ZERO).is_some()) {
        feed_more(&run, &chain);
    }
    ask_work(&run);
    chain.feed(0, Work::Word(Word::Folder(String::new())), 1);
    let Alongside { main, .. } = drive(&chain, &run, started, errand.hear);
    let left = enlisted.leave();
    let forgotten = run.encoding.as_deref().map_or(Ok(()), forget_withheld);
    let ended = run.ended();
    let faultless = forgotten.and_then(|()| ended.fault.map_or(Ok(()), Err));
    let carried = main.and_then(|carried| faultless.map(|()| carried));
    let Carried { word_report } = settled(carried, left, &run.plan.source)?;
    if let Some(unlisted) = unlisted(&ended.failed) {
        let reason = format!("its folder could not be listed, so nothing was changed: {}", unlisted.reason);
        return Err(Failure::Refused { path: run.plan.source.clone().into(), reason });
    }
    let encoded = run.encoding.as_ref().map_or(0, |pass| pass.count());
    let failed = run.encoding.as_ref().and_then(|pass| pass.failed().map(|failed| failed.to_string()));
    let left_out = run.encoding.as_deref().map_or_default(numberless);
    Ok(Report {
        stages: chain.report(),
        waiting: locked(&run.waited).clone(),
        elapsed: collection.clock().now().since(started),
        encoded,
        restarts: run.encoding.as_deref().map_or(0, restarts),
        numberless: left_out.count,
        numberless_files: left_out.files.into_iter().collect(),
        meaning: failed,
        ..word_report.unwrap_or_default()
    })
}

fn drive(
    chain: &Arc<Chain<Work>>,
    run: &Arc<Run>,
    started: Moment,
    hear: &(dyn Fn(Heard) + Sync),
) -> Alongside<(), Result<Carried, Failure>> {
    let Some(pass) = &run.encoding else {
        return Alongside { jobs: Vec::new(), main: drained(chain, run, started, hear) };
    };
    let (driving, lined, finishing) = (Arc::clone(pass), Arc::clone(chain), Arc::clone(pass));
    let job = move || encode(&driving, &lined);
    let main = || {
        let ending = ending(&finishing);
        let carried = drained(chain, run, started, hear);
        drop(ending);
        carried
    };
    alongside(vec![job], main)
}

struct Carried {
    word_report: Option<Report>,
}

struct Draining<'a> {
    chain: &'a Arc<Chain<Work>>,
    run: &'a Arc<Run>,
    started: Moment,
    hear: &'a (dyn Fn(Heard) + Sync),
    tally: Changes,
    step: Phased,
    folding: bool,
    word_report: Option<Report>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phased {
    Waiting,
    Settled,
    Reported,
}

fn drained(
    chain: &Arc<Chain<Work>>,
    run: &Arc<Run>,
    started: Moment,
    hear: &(dyn Fn(Heard) + Sync),
) -> Result<Carried, Failure> {
    let mut draining = Draining {
        chain,
        run,
        started,
        hear,
        tally: Changes::default(),
        step: Phased::Waiting,
        folding: false,
        word_report: None,
    };
    draining.carry()?;
    Ok(Carried { word_report: draining.word_report })
}

impl Draining<'_> {
    fn carry(&mut self) -> Result<(), Failure> {
        loop {
            self.chain.wait_dry(self.run.plan.every);
            if broke(self.chain, self.run) {
                return Ok(());
            }
            self.arm(Duration::ZERO);
            self.tend()?;
            if self.step == Phased::Waiting && self.words()? {
                continue;
            }
            if !encoding_stopped(self.run) {
                folds(self.chain, self.run)?;
            }
            self.folding = !locked(&self.run.folding).is_empty();
            if self.finish() {
                break;
            }
        }
        self.close()
    }

    fn arm(&self, patience: Duration) -> bool {
        let armed = self.run.encoding.as_ref().is_some_and(|pass| pass.arm(patience).is_some());
        if armed {
            feed_more(self.run, self.chain);
        }
        armed
    }

    fn tend(&self) -> Result<(), Failure> {
        (self.hear)(Heard::Stages(self.chain.report()));
        let Some(pass) = &self.run.encoding else { return Ok(()) };
        if self.run.stopped() {
            pass.abandon();
        }
        if let Some(why) = recalled(pass) {
            pass.fail(Stopped::Unready(why));
        }
        let landed = self.chain.wait_dry(Duration::ZERO);
        let complete = attach(pass)?;
        release(pass, &if landed && !pass.stopped() { held(pass) } else { complete });
        if pass.stopped() {
            forget_withheld(pass)?;
            self.settle(pass);
        }
        feed_more(self.run, self.chain);
        Ok(())
    }

    fn settle(&self, pass: &Arc<Pass>) {
        let snapshot = self.run.collection.snapshot();
        let waiting = held(pass);
        let with_vectors =
            |id: u64| snapshot.parts().iter().any(|part| part.opened.id == id && !part.vectors.is_empty());
        let kept: Vec<u64> = waiting.iter().copied().filter(|id| with_vectors(*id)).collect();
        let dropped: Vec<u64> = waiting.iter().copied().filter(|id| !kept.contains(id)).collect();
        locked(&self.run.fixed).extend(kept);
        release(pass, &dropped);
    }

    fn words(&mut self) -> Result<bool, Failure> {
        if !quiet(self.run) {
            self.publish(Round::Midway)?;
            folds(self.chain, self.run)?;
            return Ok(true);
        }
        if feed_rest(self.chain, self.run) {
            return Ok(true);
        }
        if !self.run.stopped() {
            self.publish(Round::Final)?;
        }
        self.step = Phased::Settled;
        Ok(false)
    }

    fn publish(&mut self, round: Round) -> Result<(), Failure> {
        self.tally = self.tally.plus(publish(self.run, round)?);
        feed_more(self.run, self.chain);
        Ok(())
    }

    fn finish(&mut self) -> bool {
        if self.step == Phased::Settled && quiet(self.run) && !self.folding {
            self.report_words();
        }
        let dry = self.chain.wait_dry(Duration::ZERO);
        if !dry || self.step != Phased::Reported || self.folding {
            return false;
        }
        let armed = self.arm(self.run.plan.every);
        let snapshot = self.run.collection.snapshot();
        !armed && !self.run.encoding.as_ref().is_some_and(|pass| pass.waiting() || owing(pass, &snapshot))
    }

    fn report_words(&mut self) {
        let ended = viewed(self.run);
        let report = self.word_report_of(&ended);
        if ended.fault.is_none() {
            (self.hear)(Heard::Words(Box::new(report.clone())));
        }
        self.word_report = Some(report);
        self.step = Phased::Reported;
    }

    fn word_report_of(&self, ended: &Ended) -> Report {
        let damaged = self.run.before.damaged();
        Report {
            added: self.tally.added,
            changed: self.tally.changed,
            removed: self.tally.removed,
            unchanged: self.run.counts.unchanged.load(Ordering::Relaxed),
            skipped: self.run.counts.skipped.load(Ordering::Relaxed),
            skipped_files: ended.skipped.clone(),
            passages: self.run.counts.passages.load(Ordering::Relaxed),
            failed: ended.failed.kept.iter().cloned().collect(),
            failures: ended.failed.count,
            lost: named_losses(damaged),
            losses: u64::try_from(damaged.len()).unwrap_or(u64::MAX),
            dropped: ended.dropped,
            dropped_fields: ended.dropped_fields.clone(),
            stages: self.chain.report(),
            waiting: locked(&self.run.waited).clone(),
            elapsed: self.run.collection.clock().now().since(self.started),
            ..Report::default()
        }
    }

    fn close(&self) -> Result<(), Failure> {
        let Some(pass) = &self.run.encoding else { return Ok(()) };
        if self.run.stopped() {
            return Ok(());
        }
        let complete = attach(pass)?;
        release(pass, &complete);
        if pass.stopped() {
            return Ok(());
        }
        if unlisted(&viewed(self.run).failed).is_none() {
            name_withheld(pass)?;
        }
        joins(&self.run.collection)
    }
}

fn unlisted(failed: &Failed) -> Option<&Skipped> {
    failed.kept.iter().find(|skipped| skipped.path.is_empty())
}

fn encoding_stopped(run: &Run) -> bool {
    run.encoding.as_ref().is_some_and(|pass| pass.stopped())
}

fn feed_more(run: &Run, chain: &Arc<Chain<Work>>) {
    let Some(pass) = &run.encoding else { return };
    let Some(encoder) = pass.loan.encoder().filter(|_| !pass.stopped()) else { return };
    let folding = locked(&run.folding);
    let taken = |id: u64| folding.iter().any(|fold| fold.segments().contains(&id));
    let reach = wide(run.plan.segment_rows).saturating_mul(AHEAD);
    feed_due(pass, chain, &Due { snapshot: &run.collection.snapshot(), encoder: &encoder, taken: &taken, reach });
}

fn feed_rest(chain: &Arc<Chain<Work>>, run: &Run) -> bool {
    let rest = std::mem::take(&mut *locked(&run.pending));
    if rest.ready.is_empty() {
        return false;
    }
    ask_work(run);
    run.unpublished.fetch_add(1, Ordering::SeqCst);
    chain.feed(INDEX, Work::Word(Word::Build(rest.ready)), rest.bytes);
    true
}

fn named_losses(damaged: &[Failure]) -> Vec<Loss> {
    let mut named: Vec<Loss> = damaged.iter().filter_map(lost_of).collect();
    named.sort();
    named.truncate(MOST_NAMED);
    named
}

fn lost_of(failure: &Failure) -> Option<Loss> {
    let path = failure.unusable()?.to_string_lossy().into_owned();
    let reason = if matches!(failure, Failure::Missing(_)) { "is missing" } else { "is damaged" };
    Some(Loss { path, reason: reason.to_owned() })
}

fn broke(chain: &Chain<Work>, run: &Run) -> bool {
    let Some(reason) = chain.broken() else { return false };
    let path = PathBuf::from(&run.plan.source);
    run.stop(Failure::Refused { path, reason: format!("the sync stopped on an internal error: {reason}") });
    true
}

fn folds(chain: &Arc<Chain<Work>>, run: &Run) -> Result<(), Failure> {
    let snapshot = run.collection.snapshot();
    let tight = crowd(run) > MOST_LIVE;
    let mut folding = locked(&run.folding);
    while wide(folding.len()) < MOST_FOLDS && !run.stopped() {
        let mut busy = locked(&run.fixed).clone();
        if let Some(pass) = &run.encoding {
            busy.extend(held(pass));
        }
        busy.extend(folding.iter().flat_map(Fold::segments));
        let taken = |id: u64| busy.contains(&id);
        let fold = match due(&snapshot, &taken, Limits::default()) {
            None if tight => due(&snapshot, &taken, Limits { fan: PRESSURE_FAN, ..Limits::default() }),
            found => found,
        };
        let Some(fold) = fold else { break };
        if let Some(waiting) = room(&run.collection, &snapshot, &fold)? {
            locked(&run.waited).get_or_insert(waiting);
            break;
        }
        folding.push(fold.clone());
        ask_work(run);
        chain.feed(MERGE, Work::Word(Word::Fold(fold)), 1);
    }
    Ok(())
}
