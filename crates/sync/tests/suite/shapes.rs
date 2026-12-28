use std::sync::Arc;
use std::time::Duration;

use sift_encode::{CallShape, Encoder, ModelSeam, WorkerFault};
use sift_testkit::clock::Still;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;

use crate::faltering::{Falter, Faltering, Judging};
use crate::support::{plan, put, run};

const EVERY: Duration = Duration::from_millis(20);
const DOCUMENTS: usize = 100;
const UNBOUNDED: u64 = 1 << 32;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn worded() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::timed(Arc::new(Still::default()))?;
    put(&kit, 0, DOCUMENTS);
    let words = run(&kit, plan(DOCUMENTS, Duration::from_secs(60)))?;
    assert_eq!(words.passages, u64::try_from(DOCUMENTS)?);
    Ok(kit)
}

fn sound() -> Judging {
    Box::new(|_, _| Falter::Sound)
}

#[test]
fn the_rows_of_a_call_are_those_the_models_shape_takes() -> Tested {
    for (size, rows, sizes) in [(UNBOUNDED, 64, vec![64, 36]), (UNBOUNDED, 4, vec![4; 25]), (12, 64, vec![4; 25])] {
        let kit = worded()?;
        let model = Faltering::over(Arc::new(Fake::new("one")), sound());
        model.inner.seam().reshape(CallShape { size, rows });
        let encoder: Arc<dyn Encoder> = Arc::<Faltering>::clone(&model);
        let report = encode(&kit, &encoder, EVERY)?;
        assert_eq!((report.encoded, report.meaning), (u64::try_from(DOCUMENTS)?, None));
        assert_eq!(
            (model.inner.encoded().rows, model.inner.encoded().tokens),
            (u64::try_from(DOCUMENTS)?, u64::try_from(DOCUMENTS * 3)?)
        );
        assert_eq!(model.log.sizes(), sizes, "{size} {rows}");
    }
    Ok(())
}

#[test]
fn a_shape_that_changes_amid_the_encoding_cuts_the_calls_that_follow() -> Tested {
    let kit = worded()?;
    let fake = Arc::new(Fake::new("one"));
    let reshaped = Arc::clone(&fake);
    let judging: Judging = Box::new(move |call, _| {
        if call == 0 {
            reshaped.seam().reshape(CallShape { size: UNBOUNDED, rows: 8 });
        }
        Falter::Sound
    });
    let model = Faltering::over(fake, judging);
    assert_eq!(model.standing().shape.rows, 64);
    let encoder: Arc<dyn Encoder> = Arc::<Faltering>::clone(&model);
    let report = encode(&kit, &encoder, EVERY)?;
    assert_eq!((report.encoded, report.meaning), (u64::try_from(DOCUMENTS)?, None));
    assert_eq!(model.log.sizes(), [64, 8, 8, 8, 8, 4]);
    Ok(())
}

#[test]
fn an_encoder_that_refuses_a_submission_ends_the_run_with_its_reason() -> Tested {
    let kit = worded()?;
    let judging: Judging = Box::new(|_, _| Falter::Unsent(WorkerFault::Refused("the fake submit refused".to_owned())));
    let encoder: Arc<dyn Encoder> = Faltering::over(Arc::new(Fake::new("refuse")), judging);
    let report = encode(&kit, &encoder, EVERY)?;
    assert_eq!(report.encoded, 0);
    assert_eq!(report.meaning.as_deref(), Some("the fake submit refused"));
    Ok(())
}

#[test]
fn a_sync_whose_batches_find_the_worker_full_of_others_waits_until_they_are_taken() -> Tested {
    for crowded in [0..7, 1..7] {
        let kit = worded()?;
        let full = Arc::new(Fake::with("full", Manner { crowded, ..Manner::default() }));
        let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&full);
        let report = encode(&kit, &encoder, EVERY)?;
        assert_eq!((report.encoded, report.meaning), (u64::try_from(DOCUMENTS)?, None));
        assert_eq!(full.encoded().rows, u64::try_from(DOCUMENTS)?);
    }
    Ok(())
}
