use std::sync::Arc;

use sift_core::held::Asker;
use sift_encode::{
    ASKER_LEFT, Encoder, ModelSeam, ModelStanding, ModelTold, Ranker, Submitted, TextRole, Urgency, WorkerFault,
};
use sift_search::answer::{Answer, Learned, Offer, Request};
use sift_search::refusal::Refusal;
use sift_search::search;
use sift_testkit::encoder::Fake;
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;
use sift_testkit::ranker::FakeRanker;

type Tested = Result<(), Box<dyn std::error::Error>>;

struct LeftWhileEncoding {
    fake: Arc<Fake>,
    asker: Asker,
}

impl ModelSeam for LeftWhileEncoding {
    fn told(&self) -> ModelTold {
        self.fake.told()
    }

    fn standing(&self) -> ModelStanding {
        self.fake.standing()
    }
}

impl Encoder for LeftWhileEncoding {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        self.fake.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        self.asker.leave();
        self.fake.submit(rows, urgency)
    }
}

struct Stored {
    kit: Kit,
    fake: Arc<Fake>,
    ranker: Arc<FakeRanker>,
}

fn stored() -> Result<Stored, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "ferry alpha");
    kit.tree.put("b.txt", "ferry beta");
    let fake = Arc::new(Fake::new("m"));
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    encode(&kit, &encoder, std::time::Duration::from_secs(60))?;
    Ok(Stored { kit, fake, ranker: Arc::new(FakeRanker::new("rank")) })
}

impl Stored {
    fn asked(&self, encoder: Arc<dyn Encoder>, asker: &Asker) -> Result<Answer, Refusal> {
        let ranker: Arc<dyn Ranker> = Arc::<FakeRanker>::clone(&self.ranker);
        let learned = Learned { meaning: Offer::Ready(encoder), ranking: Offer::Ready(ranker), asker: asker.clone() };
        search(&self.kit.pool, &self.kit.scopes(), &Request::one("ferry", 100_000), &learned)
    }

    fn whole(&self) -> Arc<dyn Encoder> {
        Arc::<Fake>::clone(&self.fake)
    }
}

fn refused() -> Refusal {
    Refusal::Request(ASKER_LEFT.to_owned())
}

#[test]
fn a_search_whose_asker_left_before_it_is_refused_and_calls_no_model() -> Tested {
    let stored = stored()?;
    let before = stored.fake.encoded();
    let asker = Asker::default();
    asker.leave();
    assert_eq!(stored.asked(stored.whole(), &asker).err(), Some(refused()));
    assert_eq!(stored.fake.encoded(), before);
    assert_eq!((stored.ranker.asked().len(), stored.ranker.ranked()), (0, 0));
    Ok(())
}

#[test]
fn a_search_whose_asker_leaves_while_the_encoder_is_asked_is_refused_and_the_ranker_is_not_asked() -> Tested {
    let stored = stored()?;
    let before = stored.fake.encoded();
    let asker = Asker::default();
    let leaving = Arc::new(LeftWhileEncoding { fake: Arc::clone(&stored.fake), asker: asker.clone() });
    assert_eq!(stored.asked(leaving, &asker).err(), Some(refused()));
    assert_eq!(stored.fake.encoded().rows, before.rows.saturating_add(1), "the question was encoded");
    assert_eq!((stored.ranker.asked().len(), stored.ranker.ranked()), (0, 0));
    Ok(())
}

#[test]
fn a_search_whose_asker_stays_is_answered_by_both_models() -> Tested {
    let stored = stored()?;
    let answer = stored.asked(stored.whole(), &Asker::default())?;
    let mut places: Vec<&str> = answer.hits.iter().map(|hit| hit.at.as_str()).collect();
    places.sort_unstable();
    assert_eq!(places, ["kit/a.txt:1-1", "kit/b.txt:1-1"]);
    assert_eq!((answer.partial.clone(), stored.ranker.ranked()), (None, 2));
    Ok(())
}
