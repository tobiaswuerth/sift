use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_encode::worker::Worker;
use sift_encode::{Encoder, MOST_BATCHES, Ranker, Running, Urgency, WorkerFault, scores, vectors};
use sift_proto::message::{Message, Model, Timing};
use sift_testkit::encoder::Fake;
use sift_testkit::ranker::FakeRanker;
use sift_testkit::tiny::id;
use sift_testkit::worker::Serving;

use crate::{PATIENCE, TOKEN, Tested, finished, greeting_then, opened, ready, said};

fn model(width: u32) -> Model {
    Model {
        front: ContentHash::of(b"front"),
        weights: ContentHash::of(b"weights"),
        width,
        most_tokens: 4096,
        ranks: false,
        device: "none".to_owned(),
        timing: Timing::default(),
    }
}

struct Thin {
    model: Model,
}

impl Running for Thin {
    fn model(&self) -> &Model {
        &self.model
    }
}

impl Encoder for Thin {
    fn tokens(&self, _text: &str, _query: bool) -> Result<Vec<u32>, WorkerFault> {
        Ok(Vec::new())
    }

    fn encode(&self, _rows: Vec<Vec<u32>>, _urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
        Ok(vec![vec![1.0]])
    }
}

impl Ranker for Thin {
    fn pair(&self, _query: &str, _passage: &str) -> Result<Vec<u32>, WorkerFault> {
        Ok(Vec::new())
    }

    fn rank(&self, _pairs: Vec<Vec<u32>>, _urgency: Urgency) -> Result<Vec<f32>, WorkerFault> {
        Ok(vec![1.0])
    }
}

#[test]
fn a_worker_fault_shows_its_cause_and_its_bounded_wait() {
    assert_eq!(WorkerFault::Unreachable("a".to_owned()).to_string(), "a");
    assert_eq!(WorkerFault::Ended("b".to_owned()).to_string(), "b");
    assert_eq!(WorkerFault::Refused("c".to_owned()).to_string(), "c");
    assert_eq!(WorkerFault::Late(Duration::from_millis(5)).to_string(), "the model worker did not answer within 5 ms");
}

#[test]
fn a_default_submission_is_finished_by_the_encoders_own_encode() -> Tested {
    let thin = Thin { model: model(1) };
    let vectors = thin.submit(vec![vec![1, 2]], Urgency::Bulk)?.finish(&thin)?;
    assert_eq!(vectors, [vec![1.0]]);
    assert_eq!(MOST_BATCHES, 2);
    Ok(())
}

#[test]
fn a_running_role_without_a_fault_is_not_broken() {
    assert_eq!(Fake::new("m").broken(), None);
}

#[test]
fn checked_vectors_pass_a_whole_answer_and_refuse_a_short_one() -> Tested {
    let fake = Fake::new("m");
    let good = vectors(&fake, vec![vec![1], vec![2]], Urgency::Bulk)?;
    assert_eq!(good.iter().map(Vec::len).collect::<Vec<_>>(), [128, 128]);
    let thin = Thin { model: model(2) };
    assert_eq!(
        said(vectors(&thin, vec![vec![1]], Urgency::Bulk)).as_deref(),
        Some(
            "the model answered with vectors that are missing, of another width or not numbers: check the model \
             folder, then sync again"
        )
    );
    Ok(())
}

#[test]
fn checked_scores_pass_a_whole_answer_and_refuse_a_short_one() -> Tested {
    let ranker = FakeRanker::new("r");
    let good = scores(&ranker, vec![vec![1], vec![1, 2]], Urgency::Bulk)?;
    assert_eq!(good, [0.0, 0.0]);
    let thin = Thin { model: model(0) };
    assert_eq!(
        said(scores(&thin, vec![vec![1], vec![2]], Urgency::Bulk)).as_deref(),
        Some("the ranking model answered with scores that are missing or not numbers: check the model folder")
    );
    Ok(())
}

#[test]
fn a_worker_pairs_and_ranks_through_a_ranking_worker() -> Tested {
    let (_folder, package) = opened(None)?;
    let served = Serving::ranking(package.name(), TOKEN, "r")?;
    let worker = Worker::joined(&served.address, TOKEN, &package, PATIENCE)?;
    let pair = worker.pair("amber", "cedar")?;
    let (amber, cedar) = (id("amber").ok_or("a word")?, id("cedar").ok_or("a word")?);
    assert_eq!(pair, [1, amber, 2, cedar, 2]);
    assert_eq!(worker.rank(vec![vec![1], vec![1, 2]], Urgency::Bulk)?, [1.0, 2.0]);
    drop(worker);
    Ok(())
}

#[test]
fn a_rank_answered_with_a_failure_another_kind_or_a_wrong_count_is_an_error() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let wrong: [fn(u64) -> Message; 3] = [
            |id| Message::Failed { id, reason: "out of memory".to_owned() },
            |id| Message::Vectors { id, width: 3, values: vec![1.0; 3] },
            |id| Message::Scores { id, values: vec![1.0] },
        ];
        for answer in wrong {
            let Some(Message::Rank { call, .. }) = talk.hear()? else { return Err("a rank".to_owned()) };
            talk.say(&answer(call.id))?;
        }
        talk.drain()
    })?;
    let worker = Worker::joined(&address, TOKEN, &package, PATIENCE)?;
    assert_eq!(said(worker.rank(vec![vec![1], vec![2]], Urgency::Bulk)).as_deref(), Some("out of memory"));
    for _ in 0..2 {
        assert_eq!(
            said(worker.rank(vec![vec![1], vec![2]], Urgency::Bulk)).as_deref(),
            Some("the model worker answered something else than scores")
        );
    }
    drop(worker);
    finished(server)?;
    Ok(())
}
