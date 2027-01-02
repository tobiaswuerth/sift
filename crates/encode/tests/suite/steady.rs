use std::collections::BTreeMap;
use std::sync::Mutex;

use sift_core::held::{Asker, locked};
use sift_encode::{CallShape, ModelSeam, ModelStanding, ModelTold, Ranker, Submitted, Urgency, WorkerFault, scores};
use sift_proto::lengths::RowLengths;
use sift_testkit::ranker::{FakeRanker, Taste};
use sift_testkit::seeded::Seeded;

use crate::rig::{Tested, told};

const STANDINGS: [CallShape; 6] = [
    CallShape::of(1, 1),
    CallShape::of(1 << 10, 20),
    CallShape::of(1 << 11, 100),
    CallShape::of(1 << 12, 20),
    CallShape::of(1 << 13, 100),
    CallShape::of(1 << 32, 100),
];

fn swaying() -> FakeRanker {
    FakeRanker::with("rank", Taste { swayed: true, ..Taste::default() })
}

fn drawn(count: usize) -> Result<Vec<Vec<u32>>, Box<dyn std::error::Error>> {
    let ranker = swaying();
    let mut seeded = Seeded::new(775);
    let mut pairs = Vec::new();
    for number in 0..count {
        let words = seeded.below(300).saturating_add(1);
        pairs.push(ranker.pair("who keeps the ferry", &format!("n{number} {}", seeded.words(words)))?);
    }
    Ok(pairs)
}

#[test]
fn a_pair_gets_the_same_score_whatever_size_of_call_the_model_stands_at() -> Tested {
    for count in [1, 2, 19, 20, 21, 57, 100] {
        let pairs = drawn(count)?;
        let mut found = Vec::new();
        for standing in STANDINGS {
            let ranker = swaying();
            ranker.seam().reshape(standing);
            found.push(scores(&ranker, pairs.clone(), Urgency::Search, &Asker::default())?);
        }
        let first = found.first().cloned().ok_or("a run")?;
        assert_eq!(first.len(), count);
        assert_eq!(found, vec![first; STANDINGS.len()], "{count} pairs");
    }
    Ok(())
}

#[test]
fn a_worker_that_cuts_its_calls_itself_gets_the_pairs_of_a_question_at_once_and_any_other_gets_twenty() -> Tested {
    let (pairs, lengths) = (drawn(100)?, RowLengths { most: 512, step: 128, parts: 32 });
    let itself = CallShape { lengths, ..CallShape::of(1, 1 << 16) };
    for (standing, calls) in [(itself, 1), (CallShape::of(1 << 32, 1 << 16), 5)] {
        let ranker = swaying();
        ranker.seam().reshape(standing);
        scores(&ranker, pairs.clone(), Urgency::Search, &Asker::default())?;
        assert_eq!(ranker.urged(), vec![Urgency::Search; calls]);
    }
    Ok(())
}

#[test]
fn a_pair_gets_the_same_score_in_whatever_order_the_pairs_arrive() -> Tested {
    let pairs = drawn(57)?;
    let ranker = swaying();
    let asked = |arrived: Vec<Vec<u32>>| scores(&ranker, arrived, Urgency::Search, &Asker::default());
    let first = asked(pairs.clone())?;
    let mut turned: Vec<usize> = (0..pairs.len()).collect();
    for step in [1, 13, 40] {
        turned.rotate_left(step);
        turned.swap(0, step);
        let arrived = turned.iter().filter_map(|place| pairs.get(*place).cloned()).collect();
        let wanted: Vec<f32> = turned.iter().filter_map(|place| first.get(*place).copied()).collect();
        assert_eq!(asked(arrived)?, wanted, "{turned:?}");
    }
    Ok(())
}

const LONG: u32 = 1 << 16;

#[derive(Default)]
struct Recorder(Mutex<Vec<Vec<Vec<u32>>>>);

impl ModelSeam for Recorder {
    fn told(&self) -> ModelTold {
        ModelTold { longest: LONG, ..told() }
    }

    fn standing(&self) -> ModelStanding {
        ModelStanding { shape: CallShape::of(1, 1), searched: CallShape::of(1, 1), roomy: true }
    }
}

impl Ranker for Recorder {
    fn pair(&self, _query: &str, _passage: &str) -> Result<Vec<u32>, WorkerFault> {
        Ok(vec![1])
    }

    fn rank(&self, pairs: Vec<Vec<u32>>, _urgency: Urgency) -> Result<Submitted<Vec<f32>>, WorkerFault> {
        let answer = vec![0.0; pairs.len()];
        locked(&self.0).push(pairs);
        Ok(Submitted::new(move || Ok(answer)))
    }
}

fn calls(pairs: Vec<Vec<u32>>) -> Result<Vec<Vec<Vec<u32>>>, WorkerFault> {
    let recorder = Recorder::default();
    scores(&recorder, pairs, Urgency::Search, &Asker::default())?;
    Ok(locked(&recorder.0).clone())
}

fn shuffled<Item>(mut items: Vec<Item>, seeded: &mut Seeded) -> Result<Vec<Item>, std::num::TryFromIntError> {
    for last in (1..items.len()).rev() {
        let other = seeded.below(u64::try_from(last)?.saturating_add(1));
        items.swap(last, usize::try_from(other)?);
    }
    Ok(items)
}

#[test]
fn a_list_is_cut_after_every_twentieth_pair() -> Tested {
    let wanted: [(u32, &[usize]); 6] =
        [(0, &[]), (1, &[1]), (20, &[20]), (21, &[20, 1]), (40, &[20, 20]), (41, &[20, 20, 1])];
    for (count, sizes) in wanted {
        let sent = calls((0..count).map(|number| vec![number]).collect())?;
        assert_eq!(sent.iter().map(Vec::len).collect::<Vec<usize>>(), sizes, "{count} pairs");
    }
    Ok(())
}

#[test]
fn twenty_pairs_as_long_as_the_model_takes_go_as_one_call() -> Tested {
    let pairs = vec![vec![1; usize::try_from(LONG)?]; 20];
    assert_eq!(calls(pairs)?.iter().map(Vec::len).collect::<Vec<usize>>(), [20]);
    Ok(())
}

#[test]
fn pairs_of_one_length_go_to_the_calls_by_what_they_hold() -> Tested {
    let pairs: Vec<Vec<u32>> = (0..40).map(|number| vec![7, number]).collect();
    let wanted: Vec<Vec<Vec<u32>>> = pairs.chunks(20).map(<[Vec<u32>]>::to_vec).collect();
    let mut seeded = Seeded::new(775);
    for _ in 0..3 {
        assert_eq!(calls(shuffled(pairs.clone(), &mut seeded)?)?, wanted);
    }
    Ok(())
}

#[test]
fn the_score_of_a_pair_depends_only_on_the_pair_and_the_list_it_is_in() -> Tested {
    let mut seeded = Seeded::new(775);
    for round in 0..200_u32 {
        let count = u32::try_from(seeded.below(70))?;
        let mut pairs = Vec::new();
        for number in 0..count {
            let tail = usize::try_from(seeded.below(4))?;
            pairs.push([vec![number], vec![round; tail]].concat());
        }
        let asked = |arrived: Vec<Vec<u32>>, standing: CallShape| {
            let ranker = swaying();
            ranker.seam().reshape(standing);
            let found = scores(&ranker, arrived.clone(), Urgency::Search, &Asker::default())?;
            let found = found.into_iter().map(f32::to_bits);
            Ok::<_, WorkerFault>(arrived.into_iter().zip(found).collect::<BTreeMap<Vec<u32>, u32>>())
        };
        let first = asked(pairs.clone(), STANDINGS[0])?;
        assert_eq!(first.len(), pairs.len());
        let standing = STANDINGS.get(usize::try_from(seeded.below(6))?).copied().ok_or("a standing")?;
        assert_eq!(asked(shuffled(pairs, &mut seeded)?, standing)?, first, "round {round}");
    }
    Ok(())
}
