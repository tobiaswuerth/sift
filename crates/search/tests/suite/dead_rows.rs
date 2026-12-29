use std::sync::Arc;
use std::time::Duration;

use sift_core::passages::Policy;
use sift_sync::{Plan, sync};
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn one_segment(kit: &Kit) -> Result<(), Box<dyn std::error::Error>> {
    let plan = Plan {
        policy: Policy::STANDARD,
        segment_rows: 100,
        segment_bytes: u64::MAX,
        every: Duration::from_secs(600),
        rooms: [2, 1, 1, 1, 1, 1],
        source: "tree".to_owned(),
        converter: None,
        encoder: None,
        dimensions: None,
        readers: None,
        left_out: sift_sync::LeftOutPassages::Stay,
    };
    sync(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), plan)?;
    Ok(())
}

fn deleted_harbours() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("a1.txt", "ferry alpha");
    kit.tree.put("a2.txt", "ferry beta gamma delta epsilon");
    kit.tree.put("b1.txt", "harbor zeta");
    for number in 0..2 {
        kit.tree.put(&format!("x{number}.txt"), &format!("harbor harbor eta{number}"));
    }
    for number in 0..25 {
        kit.tree.put(&format!("f{number:02}.txt"), &format!("filler{number} words{number}"));
    }
    one_segment(&kit)?;
    for number in 0..2 {
        kit.tree.remove(&format!("x{number}.txt"));
    }
    one_segment(&kit)?;
    Ok(kit)
}

#[test]
fn a_word_held_only_by_deleted_passages_is_as_rare_as_if_they_never_were() -> Tested {
    let kit = deleted_harbours()?;
    let dead: u32 = kit.collection.snapshot().parts().iter().map(|part| part.dead.count()).sum();
    assert_eq!(dead, 2);
    let found: Vec<String> =
        kit.found("ferry harbor")?.iter().map(|at| at.replace("kit/", "").replace(".txt:1-1", "")).collect();
    assert_eq!(found, ["b1", "a1", "a2"]);
    Ok(())
}
