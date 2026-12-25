use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::time::{Deadline, Moment};
use sift_index::collection::{Collection, prove_doubts, retried};
use sift_sched::chain::{Chain, dry};
use sift_sched::pool::{Alongside, Lost, Pool, alongside, threads};
use sift_store::failure::Failure;

use crate::attach::{attach, forget_withheld, name_withheld};
use crate::changes::Changes;
use crate::changes::Round;
use crate::encode::encode;
use crate::feed::{AHEAD, Due, feed_due, owing};
use crate::folding::{Flying, begin_folds, flying};
use crate::merge::{Fold, joins};
use crate::naming::VectorlessFound;
use crate::pass::{Pass, Stopped, ending, held, release, restarts};
use crate::plan::Plan;
use crate::publish::{changed, publish};
use crate::report::{Heard, Loss, MOST_NAMED, Report, Skipped};
use crate::run::{Ended, Failed, Run, ask_work, encoding_stopped, quiet, viewed};
use crate::source::Source;
use crate::stages::{INDEX, stages};
use crate::standing::spare_documents;
use crate::work::{Enlisted, Word, Work, settled};

const PROOF: Duration = Duration::from_mins(30);

struct Errand<'a> {
    pool: &'a Pool,
    collection: &'a Arc<Collection>,
    source: Arc<dyn Source>,
    plan: Plan,
    hear: &'a (dyn Fn(Heard) + Sync),
    started: Moment,
    gained: Mutex<Gained>,
}

#[derive(Default)]
struct Gained {
    changes: Changes,
    encoded: u64,
    restarts: u64,
    retaken: u64,
    told: VectorlessFound,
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
    gained.changes = changed(&run);
    let Some(pass) = &run.encoding else { return Finish { lost: ended.as_ref().err().cloned(), ended } };
    gained.encoded = gained.encoded.saturating_add(pass.count());
    gained.restarts = gained.restarts.saturating_add(restarts(pass));
    gained.retaken = gained.retaken.saturating_add(pass.retaken.load(Ordering::SeqCst));
    let failed = pass.failed();
    gained.told.gather(locked(&pass.naming).told());
    let meaning = failed.as_ref().map(ToString::to_string);
    let unread = if let Some(Stopped::Store(failure)) = failed { Some(failure) } else { None };
    let mut met = ended.as_ref().err().cloned().into_iter().chain(unread);
    Finish {
        lost: met.find(|failure| failure.unusable().is_some()),
        ended: ended.map(|report| Report {
            encoded: gained.encoded,
            restarts: gained.restarts,
            retaken: gained.retaken,
            numberless: gained.told.count(),
            numberless_files: gained.told.files(),
            meaning,
            ..report
        }),
    }
}

fn carried_out(errand: &Errand<'_>, run: &Arc<Run>) -> Result<Report, Failure> {
    let enlisted = Enlisted::with(errand.pool, stages(run));
    let chain = Arc::clone(&enlisted.chain);
    if run.encoding.as_ref().is_some_and(|pass| pass.arm(Duration::ZERO).is_some()) {
        feed_more(run, &chain);
    }
    ask_work(run);
    chain.feed(0, Work::Word(Word::Folder(String::new())), 1);
    let Alongside { main, .. } = drive(&chain, run, errand);
    let left = enlisted.leave();
    let forgotten = run.encoding.as_deref().map_or(Ok(()), forget_withheld);
    let ended = run.ended();
    let faultless = forgotten.and_then(|()| ended.fault.map_or(Ok(()), Err));
    let carried = main.and_then(|carried| faultless.map(|()| carried));
    let Carried { word_report } = settled(carried, left, &run.plan.source)?;
    if let Some(unlisted) = unlisted(&ended.failed) {
        let reason = unlisted.reason.clone();
        return Err(Failure::Refused { path: run.plan.source.clone().into(), reason });
    }
    Ok(Report {
        stages: chain.report(),
        waiting: locked(&run.waited).clone(),
        elapsed: errand.collection.clock().now().since(errand.started),
        ..word_report.unwrap_or_default()
    })
}

fn drive(chain: &Arc<Chain<Work>>, run: &Arc<Run>, errand: &Errand<'_>) -> Alongside<(), Result<Carried, Failure>> {
    let Some(pass) = &run.encoding else {
        return Alongside { jobs: Vec::new(), main: drained(chain, run, errand) };
    };
    let (driving, lined, finishing) = (Arc::clone(pass), Arc::clone(chain), Arc::clone(pass));
    let job = move || encode(&driving, &lined);
    let main = |refused: Option<&Lost>| {
        let ending = ending(&finishing);
        let unstarted = |lost: &Lost| {
            let reason = format!("its passages cannot be encoded: {lost}: sync again");
            Err(Failure::Refused { path: PathBuf::from(&run.plan.source), reason })
        };
        let carried = refused.map_or_else(|| drained(chain, run, errand), unstarted);
        drop(ending);
        carried
    };
    alongside(&working("encode", errand.collection), vec![job], main)
}

pub(crate) fn working(task: &str, collection: &Collection) -> String {
    format!("sift-{task}-{}", collection.folder().file_name().unwrap_or_default().to_string_lossy())
}

struct Carried {
    word_report: Option<Report>,
}

struct Draining<'a> {
    chain: &'a Arc<Chain<Work>>,
    run: &'a Arc<Run>,
    errand: &'a Errand<'a>,
    step: Phased,
    flying: Flying,
    word_report: Option<Report>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phased {
    Waiting,
    Settled,
    Reported,
}

fn drained(chain: &Arc<Chain<Work>>, run: &Arc<Run>, errand: &Errand<'_>) -> Result<Carried, Failure> {
    let mut draining =
        Draining { chain, run, errand, step: Phased::Waiting, flying: Flying::Nothing, word_report: None };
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
                begin_folds(self.chain, self.run)?;
            }
            self.flying = flying(self.run);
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
        (self.errand.hear)(Heard::Stages(self.chain.report()));
        let Some(pass) = &self.run.encoding else { return Ok(()) };
        if self.run.stopped() {
            pass.abandon();
        }
        let landed = dry(self.chain);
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
            begin_folds(self.chain, self.run)?;
            return Ok(true);
        }
        if feed_rest(self.chain, self.run) {
            return Ok(true);
        }
        if !self.run.stopped() {
            spare_documents(self.run);
            self.publish(Round::Final)?;
        }
        self.step = Phased::Settled;
        Ok(false)
    }

    fn publish(&self, round: Round) -> Result<(), Failure> {
        publish(self.run, round)?;
        feed_more(self.run, self.chain);
        Ok(())
    }

    fn finish(&mut self) -> bool {
        if self.step == Phased::Settled && quiet(self.run) && self.flying != Flying::Merges {
            self.report_words();
        }
        if !dry(self.chain) || self.step != Phased::Reported || self.flying != Flying::Nothing {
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
            (self.errand.hear)(Heard::Words(Box::new(report.clone())));
        }
        self.word_report = Some(report);
        self.step = Phased::Reported;
    }

    fn word_report_of(&self, ended: &Ended) -> Report {
        let damaged = self.run.before.damaged();
        let Changes { added, changed, removed, unchanged, passages } = changed(self.run);
        Report {
            added,
            changed,
            removed,
            unchanged,
            skipped: self.run.counts.skipped.load(Ordering::Relaxed),
            skipped_files: ended.skipped.clone(),
            passages,
            failed: ended.failed.kept.iter().cloned().collect(),
            failures: ended.failed.count,
            lost: named_losses(damaged),
            losses: u64::try_from(damaged.len()).unwrap_or(u64::MAX),
            dropped: ended.dropped,
            dropped_fields: ended.dropped_fields.clone(),
            long_files: ended.long_files.clone(),
            stages: self.chain.report(),
            waiting: locked(&self.run.waited).clone(),
            elapsed: self.run.collection.clock().now().since(self.errand.started),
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

fn feed_more(run: &Run, chain: &Arc<Chain<Work>>) {
    let Some(pass) = &run.encoding else { return };
    let Some(encoder) = pass.loan.held().filter(|_| !pass.stopped()) else { return };
    let folding = locked(&run.folding);
    let taken = |id: u64| folding.iter().any(|fold| matches!(fold, Fold::Merge(ids) if ids.contains(&id)));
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
