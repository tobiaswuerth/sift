use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{Encoder, Running, Submitted, Urgency, WorkerFault};
use sift_proto::message::{Model, Timing, TimingShape};
use sift_sync::encode::Budget;
use sift_testkit::clock::Still;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;

use crate::support::{plan, run};

const EVERY: Duration = Duration::from_millis(20);
const DOCUMENTS: usize = 100;

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Recorded {
    inner: Arc<Fake>,
    model: Model,
    calls: Arc<Mutex<Vec<usize>>>,
}

impl Running for Recorded {
    fn model(&self) -> &Model {
        &self.model
    }
}

impl Encoder for Recorded {
    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, query)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        locked(&self.calls).push(rows.len());
        self.inner.submit(rows, urgency)
    }
}

fn recorded(key: &str, timing: Timing) -> Built {
    let fake = Arc::new(Fake::new(key));
    let mut model = fake.model().clone();
    model.timing = timing;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let encoder: Arc<dyn Encoder> = Arc::new(Recorded { inner: Arc::clone(&fake), model, calls: Arc::clone(&calls) });
    Built { fake, calls, encoder }
}

struct Built {
    fake: Arc<Fake>,
    calls: Arc<Mutex<Vec<usize>>>,
    encoder: Arc<dyn Encoder>,
}

struct Refusing {
    inner: Arc<Fake>,
    model: Model,
}

impl Running for Refusing {
    fn model(&self) -> &Model {
        &self.model
    }
}

impl Encoder for Refusing {
    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, query)
    }

    fn submit(&self, _rows: Vec<Vec<u32>>, _urgency: Urgency) -> Result<Submitted, WorkerFault> {
        Err(WorkerFault::Refused("the fake submit refused".to_owned()))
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
    let words = run(&kit, plan(DOCUMENTS, Duration::from_secs(60)))?;
    assert_eq!(words.passages, u64::try_from(DOCUMENTS)?);
    let built = recorded("one", Timing::default());
    let report = encode(&kit, &built.encoder, EVERY)?;
    assert_eq!((report.encoded, report.meaning), (u64::try_from(DOCUMENTS)?, None));
    assert_eq!(
        (built.fake.encoded().rows, built.fake.encoded().tokens),
        (u64::try_from(DOCUMENTS)?, u64::try_from(DOCUMENTS * 3)?)
    );
    assert_eq!(locked(&built.calls).as_slice(), [64, 36]);
    Ok(())
}

#[test]
fn a_timing_table_cuts_a_batch_by_its_time_not_by_count() -> Tested {
    let kit = Kit::timed(Arc::new(Still::default()))?;
    crate::support::put(&kit, 0, DOCUMENTS);
    run(&kit, plan(DOCUMENTS, Duration::from_secs(60)))?;
    let timing = Timing {
        shapes: vec![
            TimingShape { rows: 1, tokens: 3, micros: 5_000 },
            TimingShape { rows: 5, tokens: 3, micros: 30_000 },
        ],
    };
    let built = recorded("cut", timing);
    let report = encode(&kit, &built.encoder, EVERY)?;
    assert_eq!((report.encoded, report.meaning), (u64::try_from(DOCUMENTS)?, None));
    let sizes = locked(&built.calls).clone();
    assert!(sizes.iter().all(|rows| *rows == 4), "{sizes:?}");
    assert_eq!(sizes.len(), DOCUMENTS.checked_div(4).unwrap_or(0));
    let total: usize = sizes.iter().sum();
    assert_eq!(total, DOCUMENTS);
    Ok(())
}

#[test]
fn an_encoder_that_refuses_a_submission_ends_the_run_with_its_reason() -> Tested {
    let kit = Kit::timed(Arc::new(Still::default()))?;
    crate::support::put(&kit, 0, DOCUMENTS);
    run(&kit, plan(DOCUMENTS, Duration::from_secs(60)))?;
    let inner = Arc::new(Fake::new("refuse"));
    let refusing = Refusing { model: inner.model().clone(), inner };
    let encoder: Arc<dyn Encoder> = Arc::new(refusing);
    let report = encode(&kit, &encoder, EVERY)?;
    assert_eq!(report.encoded, 0);
    assert_eq!(report.meaning.as_ref().map(ToString::to_string).as_deref(), Some("the fake submit refused"));
    Ok(())
}

#[test]
fn a_sync_whose_batches_find_the_worker_full_of_others_waits_until_they_are_taken() -> Tested {
    for crowded in [0..7, 1..7] {
        let kit = Kit::timed(Arc::new(Still::default()))?;
        crate::support::put(&kit, 0, DOCUMENTS);
        run(&kit, plan(DOCUMENTS, Duration::from_secs(60)))?;
        let full = Arc::new(Fake::with("full", Manner { crowded, ..Manner::default() }));
        let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&full);
        let report = encode(&kit, &encoder, EVERY)?;
        assert_eq!((report.encoded, report.meaning), (u64::try_from(DOCUMENTS)?, None));
        assert_eq!(full.encoded().rows, u64::try_from(DOCUMENTS)?);
    }
    Ok(())
}
