use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::checksum;
use sift_core::num::real;
use sift_encode::{Encoder, WorkOwed, WorkerFault};
use sift_store::failure::Failure;
use sift_sync::{Plan, Report, watched};
use sift_testkit::clock::{Still, until};
use sift_testkit::encoder::Fake;
use sift_testkit::kit::Kit;
use sift_testkit::recall::{LineRecall, lent_on};
use sift_testkit::tree::Tree;

use crate::faltering::{Falter, Faltering};
use crate::support::{plan, put, run, vectors};

const EVERY: Duration = Duration::from_millis(1);
const DOCUMENTS: usize = 100;
const TOKENS: u64 = 300;
const WAITED: Duration = Duration::from_secs(5);
const REFUSED: &str = "the fake model refused the call";
const RECALLED: &str = "the model is needed elsewhere";

type Tested = Result<(), Box<dyn std::error::Error>>;

struct BacklogRig {
    kit: Kit,
    still: Arc<Still>,
    fake: Arc<Fake>,
    line: Arc<LineRecall>,
}

impl BacklogRig {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let still = Arc::new(Still::default());
        let kit = Kit::timed(Arc::<Still>::clone(&still))?;
        put(&kit, 0, DOCUMENTS);
        run(&kit, plan(DOCUMENTS, Duration::from_secs(60)))?;
        let fake = Arc::new(Fake::new("m"));
        fake.seam().crowd();
        Ok(Self { kit, still, fake, line: Arc::default() })
    }

    fn last(&self) -> Option<WorkOwed> {
        self.fake.seam().owed().last().copied()
    }

    fn told(&self, act: impl FnOnce()) -> Result<Report, Box<dyn std::error::Error>> {
        self.told_of(Arc::<Fake>::clone(&self.fake), act)
    }

    fn told_of(&self, encoder: Arc<dyn Encoder>, act: impl FnOnce()) -> Result<Report, Box<dyn std::error::Error>> {
        let planned = Plan { encoder: Some(lent_on(&self.line, encoder)), ..plan(DOCUMENTS, EVERY) };
        let report = std::thread::scope(|scope| {
            let tree = Arc::<Tree>::clone(&self.kit.tree);
            let running = scope.spawn(|| run_in(&self.kit, tree, planned));
            until(|| self.last().is_some_and(|owed| owed.units == TOKENS) || running.is_finished());
            act();
            running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })?;
        Ok(report)
    }
}

fn run_in(kit: &Kit, tree: Arc<Tree>, planned: Plan) -> Result<Report, Failure> {
    watched(&kit.pool, &kit.collection, tree, planned, &|_| {})
}

fn pass_of(kit: &Kit) -> u64 {
    checksum(kit.collection.folder().as_os_str().as_encoded_bytes())
}

fn nothing(kit: &Kit) -> WorkOwed {
    WorkOwed { by: pass_of(kit), ..WorkOwed::default() }
}

fn owed_after(kit: &Kit, waited: Duration) -> WorkOwed {
    let worth = real(100);
    WorkOwed { units: TOKENS, worth, head: worth / real(TOKENS), waited, by: pass_of(kit) }
}

#[test]
fn the_passages_that_wait_are_owed_to_the_model_with_their_tokens_and_their_wait() -> Tested {
    let waiting = BacklogRig::new()?;
    let report = waiting.told(|| {
        assert_eq!(waiting.last(), Some(owed_after(&waiting.kit, Duration::ZERO)));
        waiting.still.advance(WAITED);
        until(|| waiting.last() == Some(owed_after(&waiting.kit, WAITED)));
        assert_eq!(waiting.fake.encoded().rows, 0);
        waiting.fake.seam().relieve();
    })?;
    assert_eq!((report.encoded, report.meaning, vectors(&waiting.kit)), (100, None, 100));
    assert_eq!(waiting.last(), Some(nothing(&waiting.kit)));
    Ok(())
}

#[test]
fn a_sync_that_a_fault_stops_owes_the_model_nothing_any_more() -> Tested {
    let waiting = BacklogRig::new()?;
    let refused = || Falter::Unanswered(WorkerFault::Refused(REFUSED.to_owned()));
    let model = Faltering::over(Arc::clone(&waiting.fake), Box::new(move |_, _| refused()));
    let report = waiting.told_of(model, || waiting.fake.seam().relieve())?;
    assert_eq!((report.encoded, report.meaning.as_deref()), (0, Some(REFUSED)));
    assert_eq!(waiting.last(), Some(nothing(&waiting.kit)));
    Ok(())
}

#[test]
fn a_sync_that_ends_with_passages_waiting_owes_the_model_nothing_any_more() -> Tested {
    let waiting = BacklogRig::new()?;
    let report = waiting.told(|| waiting.line.begin(RECALLED))?;
    assert_eq!((report.encoded, report.meaning.as_deref()), (0, Some(RECALLED)));
    assert_eq!(waiting.last(), Some(nothing(&waiting.kit)));
    Ok(())
}
