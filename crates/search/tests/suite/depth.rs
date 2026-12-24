use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::Ranker;
use sift_search::answer::{Learned, Offer, Request};
use sift_search::search;
use sift_testkit::kit::Kit;
use sift_testkit::ranker::FakeRanker;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_question_ranks_at_most_a_hundred_pairs_shared_by_its_phrasings_and_twenty_of_each() -> Tested {
    let kit = Kit::new()?;
    for number in 0..30 {
        let words: Vec<String> = (0..20).map(|word| format!("word{word}")).collect();
        kit.tree.put(&format!("d{number:02}.txt"), &format!("{} n{number}", words.join(" ")));
    }
    kit.sync()?;
    for (phrasings, depth) in [(1, 20), (2, 20), (5, 20), (6, 16), (10, 10), (20, 5)] {
        let queries: Vec<String> = (0..phrasings).map(|word| format!("word{word}")).collect();
        let fake = Arc::new(FakeRanker::new("rank"));
        let ranker: Arc<dyn Ranker> = Arc::<FakeRanker>::clone(&fake);
        let learned = Learned { meaning: Offer::Off, ranking: Offer::Ready(ranker) };
        let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
        let request = Request { queries: queries.clone(), ..Request::one("", 100_000) };
        let answer = search(&kit.pool, &kit.scopes(), &request, deadline, &learned)?;
        assert_eq!((answer.hits.len(), answer.partial), (30, None), "{phrasings} phrasings");
        let mut paired: BTreeMap<String, u64> = BTreeMap::new();
        for pairing in fake.asked() {
            *paired.entry(pairing.query).or_default() += 1;
        }
        assert_eq!(paired, queries.into_iter().map(|query| (query, depth)).collect::<BTreeMap<_, _>>());
        assert_eq!(fake.ranked(), depth * u64::try_from(phrasings)?);
    }
    Ok(())
}
