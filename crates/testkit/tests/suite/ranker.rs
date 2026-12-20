use sift_core::hash::ContentHash;
use sift_encode::Running;
use sift_testkit::ranker::FakeRanker;

#[test]
fn a_fake_ranker_names_the_model_it_ranks_with() {
    let ranker = FakeRanker::new("rank");
    let model = ranker.model();
    assert_eq!(model.front, ContentHash::of(b"front"));
    assert_eq!(model.weights, ContentHash::of(b"rank"));
    assert_eq!((model.width, model.most_tokens, model.ranks), (0, 4096, true));
    assert_eq!(model.device, "none");
}
