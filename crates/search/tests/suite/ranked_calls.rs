use std::sync::Arc;

use sift_encode::{CallShape, Ranker};
use sift_search::answer::{Learned, Offer, Request};
use sift_search::search;
use sift_testkit::kit::Kit;
use sift_testkit::ranker::{FakeRanker, Taste};
use sift_testkit::seeded::Seeded;

#[test]
fn more_than_a_call_of_pairs_of_several_phrasings_get_one_order_of_answers_whatever_the_model_stands_at()
-> Result<(), Box<dyn std::error::Error>> {
    let mut seeded = Seeded::new(775);
    let kit = Kit::new()?;
    for number in 0..40_u64 {
        let words = seeded.words(number.saturating_mul(7).rem_euclid(40).saturating_add(1));
        let asked = ["ferry", "amber harbor", "cedar"].get(usize::try_from(number.rem_euclid(3))?);
        kit.tree.put(&format!("d{number:02}.txt"), &format!("{} {words}", asked.ok_or("a word")?));
    }
    kit.sync()?;
    let orders = [["ferry", "amber", "cedar"], ["cedar", "ferry", "amber"], ["amber", "cedar", "ferry"]];
    for order in orders {
        let mut answers = Vec::new();
        for shape in [(1, 1), (1 << 6, 20), (1 << 32, 100)] {
            let fake = Arc::new(FakeRanker::with("rank", Taste { swayed: true, ..Taste::default() }));
            fake.seam().reshape(CallShape { size: shape.0, rows: shape.1 });
            let ranker: Arc<dyn Ranker> = Arc::<FakeRanker>::clone(&fake);
            let learned = Learned { ranking: Offer::Ready(ranker), ..Learned::default() };
            let queries = order.map(str::to_owned).to_vec();
            let request = Request { queries, size: 100_000, ..Request::one("", 0) };
            let answer = search(&kit.pool, &kit.scopes(), &request, &learned)?;
            assert!(fake.ranked() > 40, "{}", fake.ranked());
            assert_eq!(answer.partial, None);
            answers.push(answer.hits.into_iter().map(|hit| hit.at).collect::<Vec<String>>());
        }
        let first = answers.first().cloned().ok_or("an answer")?;
        assert_eq!(answers, vec![first; 3], "{order:?}");
    }
    Ok(())
}
