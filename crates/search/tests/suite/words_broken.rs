use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_search::answer::Request;
use sift_search::search;
use sift_testkit::encoder::Fake;
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};

use crate::learned::ready;

const BROKEN_OFF: &str = "kit was searched in part, as a step of the search broke off by a fault of sift: search again, and report it if it stays";

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);
const VOCABULARY_READS: u64 = 1;

struct Pair {
    kit: Kit,
    encoder: Arc<dyn Encoder>,
}

fn pair() -> Result<Pair, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "ferry alpha");
    kit.tree.put("b.txt", "ferry beta");
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &encoder, EVERY)?;
    Ok(Pair { kit, encoder })
}

#[test]
fn meaning_shows_no_passage_the_filter_may_refuse_when_the_words_broke() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "---\nyear: 2020\n---\nferry alpha");
    kit.tree.put("b.md", "---\nyear: 2021\n---\nferry beta");
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &encoder, EVERY)?;
    let request = Request { filter: Some("year = 2020".to_owned()), ..Request::one("ferry", 100_000) };
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    kit.files.faults.unwind_on_read("0.lex", VOCABULARY_READS);
    let answer = search(&kit.pool, &kit.scopes(), &request, deadline, &ready(&encoder))?;
    assert_eq!((answer.hits, answer.partial.as_deref()), (Vec::new(), Some(BROKEN_OFF)));
    Ok(())
}

#[test]
fn meaning_does_not_stand_in_for_words_that_broke_when_a_word_is_excluded() -> Tested {
    let Pair { kit, encoder } = pair()?;
    kit.files.faults.unwind_on_read("0.lex", VOCABULARY_READS);
    let answer = meant(&kit, "ferry -beta", 100_000, Some(&encoder))?;
    assert_eq!(answer.hits, []);
    assert_eq!(answer.partial.as_deref(), Some(BROKEN_OFF));
    Ok(())
}
