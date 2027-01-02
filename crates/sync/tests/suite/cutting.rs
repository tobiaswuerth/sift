use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{CallShape, Encoder, WorkerFault};
use sift_sync::{Plan, Report, watched};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner, at_hand, times};
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

use crate::faltering::{Falter, Faltering, Judging, SentCall, ended};
use crate::joining::assert_vectors;
use crate::support::{plan, sized, tag, vectors};

const EVERY: Duration = Duration::from_millis(1);
const WIDE: u64 = 1 << 32;
const DOCUMENTS: usize = 10;

type Tested = Result<(), Box<dyn std::error::Error>>;
type RowsSeen = Arc<Mutex<Vec<Vec<Vec<u32>>>>>;

fn text(number: usize) -> String {
    let longer = " amber".repeat(number.saturating_mul(7) % DOCUMENTS);
    format!("ferry {} cargo{longer}", tag(number))
}

fn uneven(count: usize) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for number in 0..count {
        kit.tree.put(&format!("docs/d{number:03}.txt"), &text(number));
    }
    sized(&kit, count)?;
    Ok(kit)
}

fn tokens(count: usize) -> u64 {
    let words = (0..count).map(|number| text(number).split(' ').count()).sum::<usize>();
    u64::try_from(words).unwrap_or(u64::MAX)
}

fn narrowed(fake: &Arc<Fake>, rows: u32) {
    fake.seam().reshape(CallShape::of(WIDE, rows));
}

pub(crate) fn encoded_once_all_wait(
    kit: &Kit,
    model: &Arc<Faltering>,
    owed: u64,
) -> Result<Report, Box<dyn std::error::Error>> {
    model.inner.seam().crowd();
    let encoder: Arc<dyn Encoder> = Arc::<Faltering>::clone(model);
    let planned = Plan { encoder: Some(at_hand(encoder)), ..plan(DOCUMENTS, EVERY) };
    let tree = Arc::<Tree>::clone(&kit.tree);
    let report = std::thread::scope(|scope| {
        let running = scope.spawn(|| watched(&kit.pool, &kit.collection, tree, planned, &|_| {}));
        until(|| model.inner.seam().owed().last().is_some_and(|told| told.units == owed) || running.is_finished());
        model.inner.seam().relieve();
        running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })?;
    Ok(report)
}

fn assert_each_once(fake: &Fake, count: usize) -> Tested {
    for number in 0..count {
        assert_eq!(times(fake, &text(number))?, 1, "{}", text(number));
    }
    Ok(())
}

#[test]
fn a_batch_leased_for_a_wide_shape_that_shrinks_before_it_is_sent_goes_in_several_calls_one_at_a_time() -> Tested {
    let kit = uneven(DOCUMENTS)?;
    let fake = Arc::new(Fake::new("m"));
    let shrinking = Arc::clone(&fake);
    let judging: Judging = Box::new(move |call, _| {
        if call > 0 {
            return Falter::Sound;
        }
        narrowed(&shrinking, 3);
        Falter::Unsent(WorkerFault::Crowded)
    });
    let model = Faltering::over(Arc::clone(&fake), judging);
    let report = encoded_once_all_wait(&kit, &model, tokens(DOCUMENTS))?;
    assert_eq!((report.meaning, report.encoded, report.restarts, vectors(&kit)), (None, 10, 0, 10));
    let alone = |rows| SentCall { rows, accompanied: false, beside: 0 };
    assert_eq!(model.log.sent(), [alone(10), alone(3), alone(3), alone(3), alone(1)]);
    assert_each_once(&fake, DOCUMENTS)?;
    assert_vectors(&kit)
}

#[test]
fn a_call_that_finds_no_room_keeps_what_the_batch_has_answered_and_goes_before_any_new_batch() -> Tested {
    let kit = uneven(8)?;
    let fake = Arc::new(Fake::new("m"));
    narrowed(&fake, 4);
    let seen: RowsSeen = Arc::default();
    let (shrinking, noted) = (Arc::clone(&fake), Arc::clone(&seen));
    let judging: Judging = Box::new(move |call, sent| {
        locked(&noted).push(sent.to_vec());
        match call {
            0 => {
                narrowed(&shrinking, 2);
                Falter::Unsent(WorkerFault::Crowded)
            }
            2 => Falter::Unsent(WorkerFault::Crowded),
            _ => Falter::Sound,
        }
    });
    let model = Faltering::over(Arc::clone(&fake), judging);
    model.hold_room(1);
    let report = encoded_once_all_wait(&kit, &model, tokens(8))?;
    assert_eq!((report.meaning, report.encoded, vectors(&kit)), (None, 8, 8));
    assert_eq!(model.log.sizes(), [4, 2, 2, 2, 2, 2]);
    let seen = locked(&seen).clone();
    assert_eq!(seen.get(3), seen.get(2), "the call that found no room goes next, unchanged");
    assert_each_once(&fake, 8)?;
    assert_vectors(&kit)
}

#[test]
fn a_call_answered_as_crowded_is_sent_anew_and_every_row_gets_its_own_vector() -> Tested {
    let kit = uneven(DOCUMENTS)?;
    let fake = Arc::new(Fake::new("m"));
    let shrinking = Arc::clone(&fake);
    let judging: Judging = Box::new(move |call, _| {
        if call > 0 {
            return Falter::Sound;
        }
        narrowed(&shrinking, 3);
        Falter::Unanswered(WorkerFault::Crowded)
    });
    let model = Faltering::over(Arc::clone(&fake), judging);
    let report = encoded_once_all_wait(&kit, &model, tokens(DOCUMENTS))?;
    assert_eq!((report.meaning, report.encoded, report.restarts, vectors(&kit)), (None, 10, 0, 10));
    assert_eq!(model.log.sizes().first(), Some(&10));
    assert!(model.log.sizes().iter().skip(1).all(|rows| *rows <= 3), "{:?}", model.log.sizes());
    assert_each_once(&fake, DOCUMENTS)?;
    assert_vectors(&kit)
}

#[test]
fn an_accompanied_batch_on_a_shape_of_one_row_and_one_call_ahead_ends() -> Tested {
    let kit = uneven(3)?;
    let fake = Arc::new(Fake::new("m"));
    narrowed(&fake, 1);
    let judging: Judging = Box::new(|call, _| if call == 0 { Falter::Unanswered(ended()) } else { Falter::Sound });
    let model = Faltering::over(Arc::clone(&fake), judging);
    model.hold_room(1);
    let report = encoded_once_all_wait(&kit, &model, tokens(3))?;
    assert_eq!((report.meaning, report.encoded, report.restarts, vectors(&kit)), (None, 3, 1, 3));
    let call = |accompanied| SentCall { rows: 1, accompanied, beside: 0 };
    assert_eq!(model.log.sent(), [call(false), call(false), call(true), call(false), call(false)]);
    assert_each_once(&fake, 3)?;
    assert_vectors(&kit)
}

#[test]
fn an_unsound_control_that_follows_a_row_retires_the_model_before_anything_of_the_batch_is_laid_down() -> Tested {
    let kit = uneven(3)?;
    let word = "Plain".to_lowercase();
    let fake = Arc::new(Fake::with("m", Manner { numberless: Some(word), ..Manner::default() }));
    narrowed(&fake, 1);
    let judging: Judging = Box::new(|call, _| if call == 0 { Falter::Unanswered(ended()) } else { Falter::Sound });
    let model = Faltering::over(Arc::clone(&fake), judging);
    model.hold_room(1);
    let report = encoded_once_all_wait(&kit, &model, tokens(3))?;
    let unwhole = sift_encode::unwhole().to_string();
    assert_eq!((report.meaning, report.encoded, fake.retired(), vectors(&kit)), (Some(unwhole), 0, 1, 0));
    assert_eq!(model.log.sizes(), [1, 1, 1]);
    Ok(())
}
