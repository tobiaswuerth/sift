use std::collections::{BTreeMap, BTreeSet};

use std::sync::Arc;

use sift_search::refusal::Refusal;
use sift_testkit::kit::{Kit, filled};
use sift_testkit::seeded::{Seeded, VOCABULARY};

type Tested = Result<(), Box<dyn std::error::Error>>;

type Model = BTreeMap<String, String>;

fn path_of(number: u64) -> String {
    format!("d{}/f{number}.md", number % 3)
}

fn edit(kit: &Kit, model: &mut Model, seeded: &mut Seeded) {
    let path = path_of(seeded.below(24));
    match seeded.below(6) {
        0 | 1 => {
            let sections = seeded.below(2).saturating_add(1);
            let note = seeded.note(sections);
            kit.tree.put(&path, &note);
            model.insert(path, note);
        }
        2 => {
            kit.tree.remove(&path);
            model.remove(&path);
        }
        3 => {
            kit.tree.touch(&path);
        }
        _ => {
            let copy = model.values().nth(usize::try_from(seeded.below(24)).unwrap_or(0)).cloned();
            if let Some(text) = copy {
                kit.tree.put(&path, &text);
                model.insert(path, text);
            }
        }
    }
}

fn places(kit: &Kit, word: &str) -> Result<BTreeSet<String>, Refusal> {
    let mut places = BTreeSet::new();
    for hit in kit.search(word, 1_000_000)?.hits {
        for pointer in std::iter::once(hit.at).chain(hit.copies) {
            places.insert(pointer.split(':').next().unwrap_or_default().to_owned());
        }
    }
    Ok(places)
}

fn same_answers(kit: &Kit, model: &Model) -> Result<(), Box<dyn std::error::Error>> {
    let fresh = Kit::new()?;
    for (path, text) in model {
        fresh.tree.put(path, text);
    }
    fresh.sync()?;
    let documents = |held: &Kit| held.collection.snapshot().manifest().documents;
    assert_eq!((documents(kit), documents(&fresh)), (u64::try_from(model.len())?, u64::try_from(model.len())?));
    for word in VOCABULARY {
        assert_eq!(places(kit, word)?, places(&fresh, word)?, "{word}");
    }
    Ok(())
}

#[test]
fn many_seeded_syncs_end_as_a_fresh_sync_of_the_final_tree_and_fold_their_catalog() -> Tested {
    for seed in 0..3 {
        let (kit, mut seeded, mut model) = (Kit::new()?, Seeded::new(seed + 40), Model::new());
        let mut most = 0;
        for round in 0..30 {
            for _ in 0..=seeded.below(4) {
                edit(&kit, &mut model, &mut seeded);
            }
            kit.sync()?;
            let snapshot = kit.collection.snapshot();
            most = most.max(snapshot.catalog().layers().len());
            assert_eq!(snapshot.manifest().documents, u64::try_from(model.len())?, "seed {seed} round {round}");
        }
        assert!(kit.collection.snapshot().catalog().layers().len() < 30, "layers were folded");
        assert!(most >= 3, "layers piled up first: {most}");
        same_answers(&kit, &model)?;
    }
    Ok(())
}

#[test]
fn a_sync_of_a_folder_that_cannot_be_listed_changes_nothing() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    let before = kit.collection.snapshot().manifest().clone();
    kit.tree.refuse(&[""]);
    let refused = kit.sync().err().map_or_else(String::new, |failure| failure.to_string());
    assert!(refused.contains("its folder could not be listed, so nothing was changed"), "{refused}");
    assert_eq!(kit.collection.snapshot().manifest(), &before);
    kit.tree.refuse(&[]);
    assert_eq!(kit.found("wireguard")?, ["kit/notes/vpn.md:1-7"]);
    let again = kit.sync()?;
    assert_eq!((again.added, again.changed, again.removed), (0, 0, 0));
    Ok(())
}

#[test]
fn layers_that_fold_to_nothing_leave_a_catalog_without_layers() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("left.bin", "");
    for name in ["a.md", "b.md"] {
        kit.tree.put(name, &format!("# {name}\n\nonly {}", name.len()));
        kit.sync()?;
        kit.tree.remove(name);
        kit.sync()?;
    }
    let snapshot = kit.collection.snapshot();
    assert_eq!((snapshot.catalog().layers().len(), snapshot.manifest().documents), (0, 0));
    assert_eq!(kit.found("only")?, Vec::<String>::new());
    kit.tree.put("c.md", "back again");
    kit.sync()?;
    assert_eq!(kit.found("again")?, ["kit/c.md:1-1"]);
    Ok(())
}

#[test]
fn a_sync_over_a_damaged_catalog_row_leaves_the_layer_out_and_builds_the_catalog_anew() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    let whole = kit.found("wireguard")?;
    let documents = kit.collection.snapshot().manifest().documents;
    let catalog = kit
        .files
        .faults
        .paths()
        .into_iter()
        .find(|path| path.to_string_lossy().contains("catalog"))
        .ok_or("a layer")?;
    let files = Arc::new(kit.files.faults.restarted());
    files.faults.damage(&catalog, 9);
    let again = kit.again(&files)?;
    let report = again.sync()?;
    assert_eq!((report.added, report.passages, report.failures), (documents, 0, 0));
    let now = again.collection.snapshot();
    assert_eq!((now.manifest().documents, now.manifest().lacking, now.damaged().len()), (documents, false, 0));
    assert_eq!((whole.len(), again.found("wireguard")?), (1, whole));
    Ok(())
}
