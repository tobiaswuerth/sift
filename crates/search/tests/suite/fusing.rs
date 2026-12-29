use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};

use crate::buried::one_segment_of;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);

const HELD: [&str; 6] = [
    "boat harbor garnet",
    "ferry garnet",
    "gamma ember harbor ember",
    "ember gamma garnet",
    "ferry fjord gamma garnet",
    "boat ember fjord",
];

fn places(kit: &Kit, query: &str, encoder: &Arc<dyn Encoder>) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let answer = meant(kit, query, 100_000, Some(encoder))?;
    Ok(answer.hits.iter().map(|hit| hit.at.replace("kit/", "").replace(".txt:1-1", "")).collect())
}

fn aliased() -> Arc<dyn Encoder> {
    Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"], ["fjord", "gamma"]])))
}

struct Mixed {
    kit: Kit,
    encoder: Arc<dyn Encoder>,
}

fn mixed() -> Result<Mixed, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for (number, text) in HELD.iter().enumerate() {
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
    Ok(Mixed { kit, encoder })
}

#[test]
fn words_and_meaning_are_fused_by_standardised_scores_when_part_of_the_passages_has_no_meaning_yet() -> Tested {
    let Mixed { kit, encoder } = mixed()?;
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

#[test]
fn several_questions_pin_how_words_and_meaning_weigh_against_each_other() -> Tested {
    let Mixed { kit, encoder } = mixed()?;
    let expected = [("garnet", "d1 d0 d3 d4 e3 d5 d2"), ("harbor delta", "d0 d2 e1 e2 e3 d1 e4 e0 d4 d5 d3")];
    for (query, order) in expected {
        let first = order.split(' ').count();
        assert_eq!(
            places(&kit, query, &encoder)?.into_iter().take(first).collect::<Vec<_>>().join(" "),
            order,
            "{query}"
        );
    }
    Ok(())
}

const ALIKE: usize = 200;
const SIZES: usize = 4;

fn found_by_meaning_alone(kit: &Kit, encoder: &Arc<dyn Encoder>) -> Result<usize, Box<dyn std::error::Error>> {
    let answer = meant(kit, "ferry", 1_000_000, Some(encoder))?;
    Ok(answer.hits.iter().filter(|hit| hit.at.starts_with("kit/m")).count())
}

#[test]
fn word_hits_of_one_score_weigh_the_same_whatever_else_the_collection_holds() -> Tested {
    let kit = Kit::new()?;
    for number in 0..ALIKE {
        kit.tree.put(&format!("w{number}.txt"), &format!("ferry sails far along coast w{number}"));
        kit.tree.put(&format!("m{number}.txt"), &format!("boat rows near under cliff m{number}"));
    }
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"]])));
    let mut found = Vec::new();
    for other in 0..SIZES {
        kit.tree.put(&format!("z{other}.txt"), &format!("quiet stone lantern z{other}"));
        one_segment_of(&kit, 1_000)?;
        encode(&kit, &encoder, EVERY)?;
        found.push(found_by_meaning_alone(&kit, &encoder)?);
    }
    assert_eq!(found, vec![119; SIZES]);
    Ok(())
}
