use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{Encoder, Running, Urgency, WorkerFault};
use sift_proto::message::Model;
use sift_sync::meaning::{Budget, encoded};
use sift_testkit::clock::Still;
use sift_testkit::encoder::Fake;
use sift_testkit::kit::Kit;

use crate::support::{plan, run};

const EVERY: Duration = Duration::from_millis(20);
const DOCUMENTS: usize = 100;

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Recorded {
    inner: Arc<Fake>,
    calls: Arc<Mutex<Vec<usize>>>,
}

impl Running for Recorded {
    fn model(&self) -> &Model {
        self.inner.model()
    }
}

impl Encoder for Recorded {
    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, query)
    }

    fn encode(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
        locked(&self.calls).push(rows.len());
        self.inner.encode(rows, urgency)
    }
}

#[test]
fn the_budget_fits_an_area_and_clamps_its_tuned_size() {
    let start = Budget::fresh();
    assert_eq!(start.area, 1 << 14);
    assert!(start.admits(64, 256));
    assert!(!start.admits(64, 257));
    assert_eq!(Budget::tuned(4096, Duration::from_millis(100)).area, 8192);
    assert_eq!(Budget::tuned(0, Duration::ZERO).area, 1 << 11);
    assert_eq!(Budget::tuned(1, Duration::from_millis(200)).area, 1 << 11);
    assert_eq!(Budget::tuned(1, Duration::ZERO).area, 1 << 18);
    assert_eq!(Budget::tuned(1 << 40, Duration::from_millis(1)).area, 1 << 18);
}

#[test]
fn a_fixed_budget_and_clock_set_how_many_rows_each_call_takes() -> Tested {
    let kit = Kit::timed(Arc::new(Still::default()))?;
    crate::support::put(&kit, 0, DOCUMENTS);
    let report = run(&kit, plan(DOCUMENTS, Duration::from_secs(60)))?;
    assert_eq!(report.passages, u64::try_from(DOCUMENTS)?);
    let fake = Arc::new(Fake::new("one"));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let encoder: Arc<dyn Encoder> = Arc::new(Recorded { inner: Arc::clone(&fake), calls: Arc::clone(&calls) });
    let meaning = encoded(&kit.pool, &kit.collection, &encoder, EVERY, &|_| {})?;
    assert_eq!((meaning.encoded, meaning.failed), (u64::try_from(DOCUMENTS)?, None));
    assert_eq!(
        (fake.encoded().rows, fake.encoded().tokens),
        (u64::try_from(DOCUMENTS)?, u64::try_from(DOCUMENTS * 3)?)
    );
    assert_eq!(locked(&calls).as_slice(), [64, 36]);
    Ok(())
}
