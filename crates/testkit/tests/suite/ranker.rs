use sift_core::hash::ContentHash;
use sift_encode::{CallShape, ModelSeam, ModelTold, Ranker, Urgency, WorkerFault};
use sift_testkit::ranker::{FakeRanker, Taste};

type Tested = Result<(), Box<dyn std::error::Error>>;

fn scored(ranker: &FakeRanker, query: &str, passage: &str) -> Result<Vec<f32>, WorkerFault> {
    ranker.rank(vec![ranker.pair(query, passage)?], Urgency::Search)?.finish()
}

#[test]
fn a_fake_ranker_names_the_model_it_ranks_with() {
    let ranker = FakeRanker::new("rank");
    let told = ModelTold { package: ContentHash::of(b"rank"), width: 0, longest: 4096 };
    assert_eq!(ranker.told(), told);
    assert_eq!(ranker.standing().shape, CallShape { size: 1 << 32, rows: 100 });
}

#[test]
fn a_passage_scores_by_the_words_it_shares_and_the_liked_word_lifts_it() -> Tested {
    let plain = FakeRanker::new("rank");
    assert_eq!(scored(&plain, "red car", "a red red car")?, [3.0]);
    assert_eq!((plain.ranked(), plain.urged()), (1, vec![Urgency::Search]));
    let liking = FakeRanker::with("rank", Taste { liked: Some("tide".to_owned()), ..Taste::default() });
    assert_eq!(scored(&liking, "red car", "a tide")?, [10.0]);
    Ok(())
}

#[test]
fn a_fake_ranker_fails_the_way_it_was_told_to() {
    let gone = FakeRanker::new("rank").faulty(WorkerFault::Unreachable("no agent".to_owned()));
    assert_eq!(scored(&gone, "a", "b"), Err(WorkerFault::Unreachable("no agent".to_owned())));
    let refusing = FakeRanker::with("rank", Taste { refused: Some("too long".to_owned()), ..Taste::default() });
    assert_eq!(scored(&refusing, "a", "b"), Err(WorkerFault::Refused("too long".to_owned())));
    assert_eq!((gone.ranked(), refusing.ranked()), (0, 0));
}
