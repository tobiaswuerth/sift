use std::sync::Mutex;
use std::time::Duration;

use sift_core::held::{Asker, locked};
use sift_core::num::at;
use sift_encode::{
    CallShape, Encoder, ModelSeam, ModelStanding, ModelTold, Ranker, Submitted, TextRole, Urgency, WorkerFault,
    encoding, parted, scores, undivided, unwhole, vectors,
};
use sift_proto::lengths::RowLengths;

use crate::rig::{Tested, told};

const UNFIT_ROW: &str =
    "a text became no token or more tokens than the model takes: use the same model folder on both ends";
const UNWHOLE_VECTORS: &str = "the model answered with vectors that are missing, of another width, not numbers or not of length one: check \
     the model folder, then sync again";
const UNWHOLE_SCORES: &str =
    "the ranking model answered with scores that are missing or not numbers: check the model folder";

type Answering<Answer> = fn(&[Vec<u32>]) -> Result<Answer, WorkerFault>;

struct Stub {
    rows: u32,
    encode: Answering<Vec<Vec<f32>>>,
    rank: Answering<Vec<f32>>,
    sent: Mutex<Vec<(usize, Urgency)>>,
}

fn marked(rows: &[Vec<u32>]) -> Vec<Vec<f32>> {
    let unit = |row: &Vec<u32>| match row.first() {
        Some(1) => vec![1.0, 0.0, 0.0],
        Some(2) => vec![0.0, 1.0, 0.0],
        _ => vec![0.0, 0.0, 1.0],
    };
    rows.iter().map(unit).collect()
}

fn numbered(rows: &[Vec<u32>]) -> Vec<f32> {
    let first = |row: &Vec<u32>| row.first().and_then(|first| u16::try_from(*first).ok()).map_or(0.0, f32::from);
    rows.iter().map(first).collect()
}

fn stub(most_rows: u32) -> Stub {
    Stub { rows: most_rows, encode: |rows| Ok(marked(rows)), rank: |rows| Ok(numbered(rows)), sent: Mutex::default() }
}

impl ModelSeam for Stub {
    fn told(&self) -> ModelTold {
        told()
    }

    fn standing(&self) -> ModelStanding {
        let shape = CallShape::of(1 << 20, self.rows);
        ModelStanding { shape, searched: shape, roomy: true }
    }
}

impl Encoder for Stub {
    fn tokens(&self, _text: &str, _role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        Ok(vec![1])
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        locked(&self.sent).push((rows.len(), urgency));
        let answer = (self.encode)(&rows);
        Ok(Submitted::new(move || answer))
    }
}

impl Ranker for Stub {
    fn pair(&self, _query: &str, _passage: &str) -> Result<Vec<u32>, WorkerFault> {
        Ok(vec![1])
    }

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted<Vec<f32>>, WorkerFault> {
        locked(&self.sent).push((pairs.len(), urgency));
        let answer = (self.rank)(&pairs);
        Ok(Submitted::new(move || answer))
    }
}

fn rows(firsts: &[u32]) -> Vec<Vec<u32>> {
    firsts.iter().map(|first| vec![*first]).collect()
}

#[test]
fn a_shape_admits_one_row_of_any_length_and_more_up_to_its_area_and_rows() {
    let shape = CallShape::of(12, 3);
    assert!(shape.admits(1, 1000));
    assert!(shape.admits(3, 4));
    assert!(!shape.admits(3, 5));
    assert!(!shape.admits(4, 1));
    assert!(!shape.admits(usize::MAX, 2));
}

#[test]
fn a_shape_of_a_model_with_a_ladder_counts_a_row_as_long_as_the_model_runs_it() {
    let lengths = RowLengths { most: 512, step: 16, parts: 32 };
    let shape = CallShape { lengths, ..CallShape::of(4_096, 64) };
    let admitted = |tokens| (1..100_usize).take_while(|rows| shape.admits(*rows, tokens)).count();
    assert_eq!([1, 64, 65, 100, 200, 500, 600].map(admitted), [64, 64, 51, 36, 19, 8, 6]);
}

#[test]
fn rows_are_parted_by_area_and_rows_in_their_order() -> Tested {
    let shape = CallShape::of(6, 2);
    let given = vec![vec![1; 3], vec![2; 3], vec![3; 1], vec![4; 4], vec![5; 1], vec![6; 1]];
    let lengths: Vec<Vec<usize>> =
        parted(given, shape, 8)?.iter().map(|part| part.iter().map(Vec::len).collect()).collect();
    assert_eq!(lengths, [vec![3, 3], vec![1], vec![4], vec![1, 1]]);
    assert_eq!(parted(Vec::new(), shape, 8)?, Vec::<Vec<Vec<u32>>>::new());
    Ok(())
}

#[test]
fn a_row_without_a_token_or_longer_than_the_model_takes_is_refused() -> Tested {
    let shape = CallShape::of(64, 8);
    assert_eq!(parted(vec![vec![1; 4]], shape, 4)?, [[vec![1; 4]]]);
    for row in [Vec::new(), vec![1; 5]] {
        let fault = parted(vec![vec![1], row], shape, 4).err();
        assert_eq!(fault, Some(WorkerFault::Refused(UNFIT_ROW.to_owned())));
    }
    let longest = usize::try_from(told().longest)?;
    let model = stub(8);
    let fault = vectors(&model, vec![vec![1; longest.saturating_add(1)]], Urgency::Bulk, &Asker::default()).err();
    assert_eq!(fault, Some(WorkerFault::Refused(UNFIT_ROW.to_owned())));
    assert_eq!(locked(&model.sent).len(), 0);
    Ok(())
}

#[test]
fn rows_over_the_shape_go_in_parts_and_come_back_in_order() -> Tested {
    let model = stub(2);
    let pending = encoding(&model, rows(&[1, 2, 3, 2, 1]), Urgency::Search)?;
    assert!(pending.arrived(Duration::ZERO));
    let [one, two, three] = [vec![1.0, 0.0, 0.0], vec![0.0, 1.0, 0.0], vec![0.0, 0.0, 1.0]];
    assert_eq!(pending.finish()?, [one.clone(), two.clone(), three, two, one]);
    assert_eq!(*locked(&model.sent), [(2, Urgency::Search), (2, Urgency::Search), (1, Urgency::Search)]);
    Ok(())
}

#[test]
fn a_model_that_cannot_be_renewed_goes_on_as_it_was() -> Tested {
    let model = stub(2);
    model.retire();
    assert_eq!(vectors(&model, rows(&[1]), Urgency::Bulk, &Asker::default())?, [vec![1.0, 0.0, 0.0]]);
    assert_eq!(*locked(&model.sent), [(1, Urgency::Bulk)]);
    Ok(())
}

#[test]
fn nothing_to_encode_is_no_call() -> Tested {
    let model = stub(2);
    assert_eq!(vectors(&model, Vec::new(), Urgency::Bulk, &Asker::default())?, Vec::<Vec<f32>>::new());
    assert_eq!(scores(&model, Vec::new(), Urgency::Bulk, &Asker::default())?, Vec::<f32>::new());
    assert_eq!(locked(&model.sent).len(), 0);
    Ok(())
}

#[test]
fn an_answer_that_lacks_a_row_or_has_another_width_is_refused_whole() {
    let short = Stub { encode: |_| Ok(vec![vec![1.0, 0.0, 0.0]]), ..stub(8) };
    let narrow = Stub { encode: |rows| Ok(vec![vec![1.0, 0.0]; rows.len()]), ..stub(8) };
    for model in [short, narrow] {
        let fault = vectors(&model, rows(&[1, 2]), Urgency::Bulk, &Asker::default()).err();
        assert_eq!(fault, Some(WorkerFault::Refused(UNWHOLE_VECTORS.to_owned())));
    }
    assert_eq!(unwhole(), WorkerFault::Refused(UNWHOLE_VECTORS.to_owned()));
}

#[test]
fn a_vector_that_is_no_number_or_not_of_length_one_costs_its_own_row_alone() -> Tested {
    fn spoiled(rows: &[Vec<u32>]) -> Vec<Vec<f32>> {
        let spoil = |row: &Vec<u32>| match row.first() {
            Some(1) => vec![f32::NAN, 0.0, 0.0],
            Some(2) => vec![2.0, 0.0, 0.0],
            Some(3) => vec![f32::INFINITY, 0.0, 0.0],
            _ => vec![0.0, 1.0, 0.0],
        };
        rows.iter().map(spoil).collect()
    }
    let model = Stub { encode: |rows| Ok(spoiled(rows)), ..stub(8) };
    let judged = encoding(&model, rows(&[1, 4, 2, 3]), Urgency::Bulk)?.judged()?;
    assert_eq!(judged, [None, Some(vec![0.0, 1.0, 0.0]), None, None]);
    let fault = vectors(&model, rows(&[4, 1]), Urgency::Bulk, &Asker::default()).err();
    assert_eq!(fault, Some(WorkerFault::Refused(UNWHOLE_VECTORS.to_owned())));
    Ok(())
}

#[test]
fn a_fault_of_a_part_is_the_fault_of_the_whole() {
    let model = Stub { encode: |_| Err(WorkerFault::Crowded), rank: |_| Err(WorkerFault::Crowded), ..stub(1) };
    assert_eq!(vectors(&model, rows(&[1, 2]), Urgency::Bulk, &Asker::default()).err(), Some(WorkerFault::Crowded));
    assert_eq!(scores(&model, rows(&[1, 2]), Urgency::Bulk, &Asker::default()).err(), Some(WorkerFault::Crowded));
}

#[test]
fn scores_come_back_for_each_pair_in_the_order_asked() -> Tested {
    let model = stub(2);
    assert_eq!(scores(&model, rows(&[5, 3, 4]), Urgency::Search, &Asker::default())?, [5.0, 3.0, 4.0]);
    assert_eq!(*locked(&model.sent), [(3, Urgency::Search)]);
    Ok(())
}

#[test]
fn the_pairs_to_rank_go_shortest_first_and_twenty_in_a_call_whatever_the_model_stands_at() -> Tested {
    fn longest(pairs: &[Vec<u32>]) -> Vec<f32> {
        let most = pairs.iter().map(Vec::len).max().and_then(|most| u16::try_from(most).ok()).map_or(0.0, f32::from);
        vec![most; pairs.len()]
    }
    let drawn = |number: u32| vec![number; at(number.div_euclid(3)).saturating_add(1)];
    let pairs: Vec<Vec<u32>> = (0..45).rev().map(drawn).collect();
    let wanted: Vec<f32> = [vec![15.0; 5], vec![14.0; 20], vec![7.0; 20]].concat();
    for most_rows in [1, 7, 100] {
        let model = Stub { rank: |call| Ok(longest(call)), ..stub(most_rows) };
        assert_eq!(scores(&model, pairs.clone(), Urgency::Search, &Asker::default())?, wanted, "{most_rows}");
        assert_eq!(locked(&model.sent).iter().map(|(count, _)| *count).collect::<Vec<usize>>(), [20, 20, 5]);
    }
    Ok(())
}

#[test]
fn scores_that_are_missing_or_no_numbers_are_refused() {
    let short = Stub { rank: |_| Ok(vec![1.0]), ..stub(8) };
    let nan = Stub { rank: |rows| Ok(vec![f32::NAN; rows.len()]), ..stub(8) };
    let endless = Stub { rank: |rows| Ok(vec![f32::NEG_INFINITY; rows.len()]), ..stub(8) };
    for model in [short, nan, endless] {
        let fault = scores(&model, rows(&[1, 2]), Urgency::Bulk, &Asker::default()).err();
        assert_eq!(fault, Some(WorkerFault::Refused(UNWHOLE_SCORES.to_owned())));
    }
}

#[test]
fn an_unwhole_later_call_refuses_the_whole_list() {
    fn alone(rows: &[Vec<u32>], answer: Vec<f32>) -> Vec<f32> {
        if rows.len() == 1 { answer } else { numbered(rows) }
    }
    let nan = Stub { rank: |rows| Ok(alone(rows, vec![f32::NAN])), ..stub(8) };
    let none = Stub { rank: |rows| Ok(alone(rows, Vec::new())), ..stub(8) };
    let more = Stub { rank: |rows| Ok(alone(rows, vec![1.0, 2.0])), ..stub(8) };
    for model in [nan, none, more] {
        let fault = scores(&model, rows(&[1; 21]), Urgency::Search, &Asker::default()).err();
        assert_eq!(fault, Some(WorkerFault::Refused(UNWHOLE_SCORES.to_owned())));
        assert_eq!(*locked(&model.sent), [(20, Urgency::Search), (1, Urgency::Search)]);
    }
}

#[test]
fn a_pair_that_the_ranking_model_cannot_take_refuses_the_list_before_any_call() -> Tested {
    let longest = usize::try_from(told().longest)?;
    let model = stub(8);
    for pair in [Vec::new(), vec![1; longest.saturating_add(1)]] {
        let mut pairs = rows(&[1; 30]);
        pairs.push(pair);
        let fault = scores(&model, pairs, Urgency::Search, &Asker::default()).err();
        assert_eq!(fault, Some(WorkerFault::Refused(UNFIT_ROW.to_owned())));
    }
    assert_eq!(*locked(&model.sent), []);
    assert_eq!(scores(&model, vec![vec![3; longest]], Urgency::Search, &Asker::default())?, [3.0]);
    Ok(())
}

#[test]
fn rows_that_must_stay_together_go_as_one_call_however_the_model_takes_them() -> Tested {
    let model = stub(1);
    let pending = undivided(&model, rows(&[1, 2]), Urgency::Search)?;
    assert_eq!(pending.finish()?, [vec![1.0, 0.0, 0.0], vec![0.0, 1.0, 0.0]]);
    assert_eq!(*locked(&model.sent), [(2, Urgency::Search)]);
    for row in [Vec::new(), vec![1; usize::try_from(told().longest)?.saturating_add(1)]] {
        let fault = undivided(&model, vec![vec![1], row], Urgency::Bulk).err();
        assert_eq!(fault, Some(WorkerFault::Refused(UNFIT_ROW.to_owned())));
    }
    assert_eq!(locked(&model.sent).len(), 1);
    Ok(())
}
