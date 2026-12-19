use std::collections::BTreeMap;
use std::time::Duration;

use sift_search::answer::Lines;
use sift_sync::Report;
use sift_sync::merge::merges;
use sift_testkit::kit::Kit;
use sift_testkit::seeded::{Seeded, VOCABULARY};

type Tested = Result<(), Box<dyn std::error::Error>>;

const PATHS: u64 = 60;
const ROUNDS: usize = 24;

fn path(number: u64) -> String {
    format!("docs/p{number:02}.txt")
}

fn change(random: &mut Seeded, kit: &Kit, model: &mut BTreeMap<String, String>) {
    for _ in 0..12 {
        let at = path(random.below(PATHS));
        match random.below(4) {
            0 => {
                kit.tree.remove(&at);
                model.remove(&at);
            }
            1 => {
                let from = path(random.below(PATHS));
                if let Some(text) = model.get(&from).cloned() {
                    kit.tree.put(&at, &text);
                    model.insert(at, text);
                }
            }
            _ => {
                let text = format!("{} {}\n\nline {}", random.words(6), random.words(3), random.draw() % 1000);
                kit.tree.put(&at, &text);
                model.insert(at, text);
            }
        }
    }
}

fn merged(report: &Report) -> u64 {
    report.stages.iter().filter(|stage| stage.name == "merge").map(|stage| stage.tally.units).sum()
}

fn answers(kit: &Kit) -> Result<Vec<Vec<sift_search::answer::Hit>>, Box<dyn std::error::Error>> {
    let mut all = Vec::new();
    for word in VOCABULARY {
        let mut hits = kit.search(word, 1_000_000)?.hits;
        hits.sort_by(|one, other| one.at.cmp(&other.at));
        all.push(hits);
    }
    Ok(all)
}

fn reads(kit: &Kit, model: &BTreeMap<String, String>) -> Result<Vec<Lines>, Box<dyn std::error::Error>> {
    model.keys().map(|at| Ok(kit.read(&format!("kit/{at}"), 100_000)?)).collect()
}

fn fresh(model: &BTreeMap<String, String>) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for (at, text) in model {
        kit.tree.put(at, text);
    }
    kit.sync()?;
    Ok(kit)
}

#[test]
fn a_seeded_series_of_syncs_and_merges_answers_like_one_sync_of_the_final_tree() -> Tested {
    let mut random = Seeded::new(7);
    let kit = Kit::new()?;
    let mut model = BTreeMap::new();
    let mut folded = 0;
    for _ in 0..ROUNDS {
        change(&mut random, &kit, &mut model);
        folded += merged(&kit.synced(Duration::from_secs(60))?);
    }
    assert!(folded > 0, "the series never merged");
    let once = fresh(&model)?;
    assert_eq!(kit.collection.snapshot().manifest().documents, once.collection.snapshot().manifest().documents);
    assert!(answers(&once)?.iter().any(|hits| !hits.is_empty()), "no query found anything");
    assert_eq!(answers(&kit)?, answers(&once)?);
    assert_eq!(reads(&kit, &model)?, reads(&once, &model)?);
    Ok(())
}

#[test]
fn a_seeded_series_with_a_merge_only_at_the_end_answers_the_same_as_one_with_merges_throughout() -> Tested {
    let (throughout, late) = (Kit::new()?, Kit::new()?);
    let mut model = BTreeMap::new();
    let mut random = Seeded::new(8);
    for _ in 0..ROUNDS {
        change(&mut random, &throughout, &mut model);
        for (at, text) in &model {
            late.tree.put(at, text);
        }
        for number in 0..PATHS {
            if !model.contains_key(&path(number)) {
                late.tree.remove(&path(number));
            }
        }
        throughout.sync()?;
        merges(&throughout.collection)?;
        late.sync()?;
    }
    merges(&late.collection)?;
    assert_eq!(answers(&throughout)?, answers(&late)?);
    assert_eq!(throughout.collection.snapshot().manifest().documents, late.collection.snapshot().manifest().documents);
    Ok(())
}
