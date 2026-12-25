use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_infer::session::batches::{BatchedCall, CallDue, Produced, Rejoined, cut};
use sift_infer::session::padding::{Bounds, Shapes};
use sift_infer::session::{Breakdown, Session};
use sift_model::libraries::ModelRoute;
use sift_testkit::clock::Still;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::rig::packed;

const fn bounds(rows: usize, area: usize) -> Bounds {
    Bounds { most: 4_096, fewest: 8, known: 1_000, rows, area, shapes: Shapes::Exact }
}

fn whole(count: usize) -> Vec<usize> {
    (0..count).collect()
}

#[test]
fn a_call_that_fits_one_batch_is_run_whole_and_in_its_own_order() {
    assert_eq!(cut(&[5, 37, 9, 20], bounds(16, 4_096)), [whole(4)]);
    assert_eq!(cut(&[256; 16], bounds(16, 4_096)), [whole(16)]);
    assert_eq!(cut(&[3; 16], bounds(16, 128)), [whole(16)]);
    assert_eq!(cut(&[9, 20, 5], bounds(3, 4_096)), [whole(3)]);
    assert_eq!(cut(&[100, 128], bounds(16, 256)), [whole(2)]);
    assert_eq!(cut(&[], bounds(16, 4_096)), Vec::<Vec<usize>>::new());
}

#[test]
fn a_call_larger_than_a_batch_is_cut_with_its_longest_rows_first_and_each_batch_within_the_area() {
    let lengths = [100, 4_000, 300, 2_000, 50, 300, 1_000, 20];
    assert_eq!(cut(&lengths, bounds(16, 4_096)), [vec![1], vec![3, 6], vec![2, 5, 0, 4, 7]]);
    assert_eq!(cut(&[257; 16], bounds(16, 4_096)), [whole(15), vec![15]]);
    assert_eq!(cut(&[3; 17], bounds(16, 128)), [whole(16), vec![16]]);
    assert_eq!(cut(&[3; 16], bounds(16, 100)), [whole(12), vec![12, 13, 14, 15]]);
    assert_eq!(cut(&[100, 129], bounds(16, 256)), [vec![1], vec![0]]);
}

#[test]
fn a_batch_holds_no_more_rows_than_the_engine_takes_and_a_row_longer_than_the_area_runs_alone() {
    let sizes: Vec<usize> = cut(&[8; 40], bounds(16, 4_096)).iter().map(Vec::len).collect();
    assert_eq!(sizes, [16, 16, 8]);
    assert_eq!(cut(&[5_000, 10], bounds(16, 4_096)), [vec![0], vec![1]]);
    assert_eq!(cut(&[1, 1, 1], bounds(1, 4_096)), [vec![0], vec![1], vec![2]]);
}

#[test]
fn any_call_is_cut_into_batches_that_hold_every_row_once_and_keep_to_the_rows_and_the_area() -> Tested {
    let mut seeded = Seeded::new(41);
    for _ in 0..400 {
        let count = usize::try_from(seeded.below(120))?;
        let lengths: Vec<usize> = (0..count).map(|_| usize::try_from(seeded.below(4_096))).collect::<Result<_, _>>()?;
        let limits =
            bounds(usize::try_from(seeded.below(64))?.saturating_add(1), usize::try_from(seeded.below(8_192))?);
        let batches = cut(&lengths, limits);
        let mut seen: Vec<usize> = batches.iter().flatten().copied().collect();
        seen.sort_unstable();
        assert_eq!(seen, whole(count), "{lengths:?} under {} rows and {} tokens", limits.rows, limits.area);
        for batch in &batches {
            let longest =
                batch.iter().filter_map(|at| lengths.get(*at)).copied().max().unwrap_or_default().max(limits.fewest);
            let kept = batch.len() == 1 || batch.len().saturating_mul(longest) <= limits.area;
            assert!(kept && (1..=limits.rows).contains(&batch.len()), "{batch:?} of {lengths:?}");
        }
    }
    Ok(())
}

#[test]
fn the_answers_of_the_batches_come_back_in_the_order_of_the_call() -> Tested {
    let mut rejoined = Rejoined::of(3);
    rejoined.place(&[2, 0], 2, &[5.0, 6.0, 1.0, 2.0])?;
    rejoined.place(&[1], 2, &[3.0, 4.0])?;
    let answered = rejoined.whole()?;
    assert_eq!((answered.width, answered.values), (2, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]));
    Ok(())
}

fn shape_of(result: Result<(), Breakdown>) -> Option<String> {
    match result {
        Err(Breakdown::Shape(found)) => Some(found),
        Ok(()) | Err(_) => None,
    }
}

#[test]
fn answers_that_do_not_fit_the_call_are_refused_with_what_was_wrong() {
    let mut rejoined = Rejoined::of(2);
    let uneven = shape_of(rejoined.place(&[0], 2, &[1.0, 2.0, 3.0]));
    assert_eq!(uneven.as_deref(), Some("1 rows of width 2 answered with 3 values"));
    let widthless = shape_of(rejoined.place(&[], 0, &[]));
    assert_eq!(widthless.as_deref(), Some("0 rows of width 0 answered with 0 values"));
    let outside = shape_of(rejoined.place(&[2], 2, &[1.0, 2.0]));
    assert_eq!(outside.as_deref(), Some("an answer for row 2 of a call of 2 rows"));
    assert_eq!(shape_of(rejoined.place(&[0], 2, &[1.0, 2.0])), None);
    let other = shape_of(rejoined.place(&[1], 3, &[1.0, 2.0, 3.0]));
    assert_eq!(other.as_deref(), Some("a batch answered with width 3 after one with 2"));
    let missing = rejoined.whole().err().map(|fault| fault.to_string());
    assert_eq!(missing.as_deref(), Some(Breakdown::Shape("1 of 2 rows were answered".to_owned()).to_string().as_str()));
}

fn sizes(session: &Session, lengths: &[usize]) -> Vec<usize> {
    session.batches(lengths).iter().map(Vec::len).collect()
}

#[test]
fn a_model_runs_a_call_in_batches_of_the_area_its_kind_is_tuned_for() -> Tested {
    let embedding = packed(TinyModel::Qwen3)?;
    let embedder = embedding.runtime.session(&embedding.package, ModelRoute::Cpu)?;
    let longest = usize::try_from(embedding.package.formula().longest_row())?;
    assert_eq!(sizes(&embedder, &[longest; 32]), [16, 16]);
    assert_eq!(sizes(&embedder, &[longest / 2; 32]), [32]);
    assert_eq!(sizes(&embedder, &[longest / 2; 33]), [32, 1]);
    let ranking = packed(TinyModel::Ranker)?;
    let ranker = ranking.runtime.session(&ranking.package, ModelRoute::Cpu)?;
    let pair = usize::try_from(ranking.package.formula().longest_row())?;
    assert_eq!(sizes(&ranker, &[pair; 20]), [20]);
    assert_eq!(sizes(&ranker, &[pair; 21]), [20, 1]);
    Ok(())
}

fn answers_in_time(allowed: u64) -> (usize, Result<Vec<f32>, String>) {
    let still = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
    let until = Deadline::within(clock.as_ref(), Duration::from_secs(allowed));
    let call = BatchedCall { lengths: &[8; 40], bounds: bounds(10, 4_096), due: Some(CallDue { clock, until }) };
    let mut ran = 0_usize;
    let answered = call.run(|batch| {
        ran = ran.saturating_add(1);
        still.advance(Duration::from_secs(1));
        Ok(Produced { width: 1, values: vec![1.0; batch.len()] })
    });
    (ran, answered.map(|produced| produced.values).map_err(|breakdown| breakdown.to_string()))
}

#[test]
fn a_call_whose_time_passes_ends_between_two_of_its_batches_and_one_in_time_is_run_whole() {
    let late = "the time given to this call passed while the model worked on it: ask again, ask for less, or give it \
                more time";
    assert_eq!(answers_in_time(2), (2, Err(late.to_owned())));
    assert_eq!(answers_in_time(3), (3, Err(late.to_owned())));
    assert_eq!(answers_in_time(4), (4, Ok(vec![1.0; 40])));
}
