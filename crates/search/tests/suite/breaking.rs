use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_testkit::encoder::Fake;
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);
const VOCABULARY_READS: u64 = 1;

fn stocked() -> Result<(Kit, Arc<dyn Encoder>), Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "ferry alpha");
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &encoder, EVERY)?;
    Ok((kit, encoder))
}

#[test]
fn a_word_search_whose_job_breaks_says_so_and_names_the_collection() -> Tested {
    let (kit, _) = stocked()?;
    kit.files.faults.unwind_on_read("0.lex", VOCABULARY_READS);
    let answer = kit.search("ferry", 100_000)?;
    assert_eq!(
        answer.partial.as_deref(),
        Some("kit was left out: the work broke off: the fake files broke on reading `0.lex`")
    );
    assert_eq!(answer.hits.len(), 0);
    Ok(())
}

#[test]
fn a_meaning_search_whose_job_breaks_says_so_and_names_the_collection() -> Tested {
    let (kit, encoder) = stocked()?;
    kit.files.faults.unwind_on_read(".vec", 0);
    let answer = meant(&kit, "ferry", 100_000, Some(&encoder))?;
    assert_eq!(
        answer.partial.as_deref(),
        Some(
            "the meaning of kit is left out where it reads the work broke off: the fake files broke on reading `.vec`"
        )
    );
    assert_eq!(answer.hits.len(), 1);
    Ok(())
}

#[test]
fn a_phrase_check_whose_job_breaks_says_so_and_names_the_collection() -> Tested {
    let (kit, _) = stocked()?;
    kit.files.faults.unwind_on_read("0.text", 0);
    let answer = kit.search("\"ferry alpha\"", 100_000)?;
    assert_eq!(
        answer.partial.as_deref(),
        Some("kit was left out: the work broke off: the fake files broke on reading `0.text`")
    );
    assert_eq!(answer.hits.len(), 0);
    Ok(())
}
