use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_testkit::encoder::Fake;
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};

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
fn meaning_does_not_stand_in_for_words_that_broke_when_a_word_is_excluded() -> Tested {
    let Pair { kit, encoder } = pair()?;
    kit.files.faults.unwind_on_read("0.lex", VOCABULARY_READS);
    let answer = meant(&kit, "ferry -beta", 100_000, Some(&encoder))?;
    assert_eq!(answer.hits, []);
    assert_eq!(
        answer.partial.as_deref(),
        Some(
            "kit was left out: the work broke off: the fake files broke on reading `0.lex`; the deadline passed before the answer was whole"
        )
    );
    Ok(())
}
