use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);

fn places(kit: &Kit, query: &str, encoder: &Arc<dyn Encoder>) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let answer = meant(kit, query, 100_000, Some(encoder))?;
    Ok(answer.hits.iter().map(|hit| hit.at.replace("kit/", "").replace(".txt:1-1", "")).collect())
}

fn aliased() -> Arc<dyn Encoder> {
    Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"], ["fjord", "gamma"]])))
}

#[test]
fn words_and_meaning_are_fused_by_standardised_scores_when_part_of_the_passages_has_no_meaning_yet() -> Tested {
    let kit = Kit::new()?;
    let held = [
        "boat harbor garnet",
        "ferry garnet",
        "gamma ember harbor ember",
        "ember gamma garnet",
        "ferry fjord gamma garnet",
        "boat ember fjord",
    ];
    for (number, text) in held.iter().enumerate() {
        kit.tree.put(&format!("d{number}.txt"), text);
    }
    kit.sync()?;
    let encoder = aliased();
    encode(&kit, &encoder, EVERY)?;
    let later = [
        "harbor ferry boat boat",
        "ferry harbor gamma delta",
        "ember ferry delta ferry harbor ferry",
        "delta delta boat ember garnet",
        "harbor boat harbor",
    ];
    for (number, text) in later.iter().enumerate() {
        kit.tree.put(&format!("e{number}.txt"), text);
    }
    kit.sync()?;
    assert_eq!(places(&kit, "garnet gamma", &encoder)?, ["d4", "d3", "d1", "d5", "d2", "e1", "d0", "e3"]);
    Ok(())
}

#[test]
fn equal_word_scores_leave_the_order_to_meaning() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "ferry alpha beta");
    kit.tree.put("b.txt", "ferry gamma delta");
    kit.tree.put("z.txt", "ferry boat zeta");
    kit.sync()?;
    let encoder = aliased();
    encode(&kit, &encoder, EVERY)?;
    assert_eq!(places(&kit, "ferry", &encoder)?, ["z", "b", "a"]);
    Ok(())
}
