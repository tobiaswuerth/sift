use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{CallShape, Encoder, ModelSeam, WorkerFault};
use sift_proto::lengths::RowLengths;
use sift_testkit::clock::Still;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;

use crate::cutting::encoded_once_all_wait;
use crate::faltering::{Falter, Faltering, Judging};
use crate::support::{plan, put, run, tag};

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
        model.inner.seam().reshape(CallShape::of(size, rows));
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

fn short_and_long(passages: usize) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::timed(Arc::new(Still::default()))?;
    let lines = (0..passages).map(|number| {
        let anchors = " anchor".repeat(if number % 2 == 0 { 0 } else { 8 });
        format!("{{\"id\": \"{number:03}\", \"text\": \"ferry {} cargo{anchors}\"}}\n", tag(number))
    });
    kit.tree.put("docs/all.jsonl", &lines.collect::<String>());
    let words = run(&kit, plan(passages, Duration::from_secs(60)))?;
    assert_eq!(words.passages, u64::try_from(passages)?);
    Ok(kit)
}

#[test]
fn a_model_with_a_ladder_of_lengths_gets_its_full_calls_in_runs_of_one_length_and_every_passage_its_vector() -> Tested {
    let ladder = RowLengths { most: 512, step: 8, parts: 32 };
    for (lengths, runs) in [(ladder, vec![8, 8]), (RowLengths::every(512), vec![4; 4])] {
        let (kit, sent) = (short_and_long(512)?, Arc::new(Mutex::new(Vec::new())));
        let noted = Arc::clone(&sent);
        let judging: Judging = Box::new(move |_, rows| {
            locked(&noted).push((rows.len(), rows.iter().map(Vec::len).max().unwrap_or(0)));
            Falter::Sound
        });
        let model = Faltering::over(Arc::new(Fake::new("one")), judging);
        model.inner.seam().reshape(CallShape { lengths, ..CallShape::of(UNBOUNDED, 32) });
        let report = encoded_once_all_wait(&kit, &model, 256 * (3 + 11))?;
        assert_eq!((report.encoded, report.meaning), (512, None));
        let sent = locked(&sent).clone();
        let found: Vec<usize> = sent.chunk_by(|one, next| one.1 == next.1).map(<[_]>::len).collect();
        assert_eq!((found, sent.iter().all(|call| call.0 == 32)), (runs, true), "{sent:?}");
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
            reshaped.seam().reshape(CallShape::of(UNBOUNDED, 8));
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
