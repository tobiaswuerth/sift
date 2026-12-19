use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::passages::Policy;
use sift_index::segment::built;
use sift_search::answer::LACKING;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{catalog_name, text_name};
use sift_testkit::kit::{Kit, drafted};
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn two_segments() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("old/zebra.md", "# Zebra\n\nstripes in the grass");
    kit.sync()?;
    kit.tree.put("new/gull.md", "# Gull\n\nstripes of foam on the harbor");
    kit.sync()?;
    Ok(kit)
}

fn hurt(kit: &Kit, path: &Path) -> Result<Kit, Box<dyn std::error::Error>> {
    let files = Arc::new(kit.files.restarted());
    let size = usize::try_from(files.length(path)?)?;
    files.damage(path, size.saturating_sub(5));
    kit.again(&files)
}

fn stored(files: &Memory) -> Vec<String> {
    files.paths().iter().map(|path| path.to_string_lossy().replace('\\', "/")).collect()
}

#[test]
fn a_damaged_segment_costs_only_its_documents_until_the_next_sync_derives_them_again() -> Tested {
    let kit = two_segments()?;
    let whole = kit.found("stripes")?;
    assert_eq!(whole.len(), 2);
    let first = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    let path = PathBuf::from("store").join(text_name(first));
    let hurt = hurt(&kit, &path)?;
    let answer = hurt.search("stripes", 100_000)?;
    let found: Vec<String> = answer.hits.into_iter().map(|hit| hit.at).collect();
    let kept: Vec<String> = whole.iter().filter(|at| at.contains("gull")).cloned().collect();
    assert_eq!((found, answer.partial), (kept, Some(format!("kit {LACKING}: {}", path.display()))));
    let report = hurt.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.passages, report.failures), (0, 0, 0, 1, 0));
    let healed = hurt.search("stripes", 100_000)?;
    let again: Vec<String> = healed.hits.into_iter().map(|hit| hit.at).collect();
    assert_eq!((again, healed.partial), (whole, None));
    let now = hurt.collection.snapshot();
    assert_eq!((now.damaged().len(), now.manifest().lacking, now.manifest().documents), (0, false, 2));
    hurt.collection.files().sweep()?;
    let name = text_name(first);
    assert_eq!(stored(&hurt.files).iter().filter(|held| held.ends_with(&name)).count(), 0);
    Ok(())
}

#[test]
fn a_damaged_catalog_answers_nothing_and_says_so_and_the_next_sync_rebuilds_it_without_deriving_anew() -> Tested {
    let kit = two_segments()?;
    let whole = kit.found("stripes")?;
    let layer = kit.collection.snapshot().manifest().catalogs.first().map(|layer| layer.id).ok_or("a layer")?;
    let path = PathBuf::from("store").join(catalog_name(layer));
    let hurt = hurt(&kit, &path)?;
    let answer = hurt.search("stripes", 100_000)?;
    assert_eq!((answer.hits.len(), answer.partial), (0, Some(format!("kit {LACKING}: {}", path.display()))));
    let report = hurt.sync()?;
    assert_eq!((report.added, report.passages, report.failures), (2, 0, 0));
    assert_eq!(hurt.found("stripes")?, whole);
    let now = hurt.collection.snapshot();
    assert_eq!((now.damaged().len(), now.manifest().lacking, now.manifest().documents), (0, false, 2));
    Ok(())
}

#[test]
fn a_sync_that_finds_nothing_to_change_still_ends_the_lack_it_met() -> Tested {
    let kit = Kit::new()?;
    let draft = drafted(ContentHash::of(b"orphan"), plain("words no document holds"), &[], Policy::STANDARD);
    let orphan = built(&kit.collection, kit.collection.fresh(), vec![draft])?;
    let turn = kit.collection.turn();
    let mut manifest = turn.snapshot().manifest().clone();
    manifest.segments.push(orphan.clone());
    turn.publish(manifest)?;
    let path = PathBuf::from("store").join(text_name(orphan.id));
    let hurt = hurt(&kit, &path)?;
    let before = hurt.collection.snapshot().manifest().clone();
    assert_eq!((before.lacking, before.segments.len()), (true, 0));
    let report = hurt.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.passages), (0, 0, 0, 0));
    let after = hurt.collection.snapshot().manifest().clone();
    assert_eq!((after.lacking, after.number), (false, before.number.saturating_add(1)));
    let reopened = hurt.again(&Arc::new(hurt.files.restarted()))?.collection.snapshot();
    assert_eq!((reopened.damaged().len(), reopened.manifest().lacking), (0, false));
    Ok(())
}

#[test]
fn several_damaged_files_are_told_as_the_first_and_how_many_more() -> Tested {
    let kit = two_segments()?;
    let ids: Vec<u64> = kit.collection.snapshot().manifest().segments.iter().map(|segment| segment.id).collect();
    let [first, second] = ids.as_slice() else { return Err("two segments".into()) };
    let files = Arc::new(kit.files.restarted());
    for id in [first, second] {
        let path = PathBuf::from("store").join(text_name(*id));
        let size = usize::try_from(files.length(&path)?)?;
        files.damage(&path, size.saturating_sub(5));
    }
    let hurt = kit.again(&files)?;
    let answer = hurt.search("stripes", 100_000)?;
    let named = PathBuf::from("store").join(text_name(*first));
    let told = format!("kit {LACKING}: {} and 1 more", named.display());
    assert_eq!((answer.hits.len(), answer.partial), (0, Some(told)));
    Ok(())
}

#[test]
fn a_healing_sync_killed_at_any_write_is_finished_by_the_next() -> Tested {
    let kit = two_segments()?;
    for number in 0..6 {
        kit.tree.put(&format!("more/{number}.md"), &format!("# Note {number}\n\nstripes of kind {number}"));
    }
    kit.sync()?;
    let whole = kit.found("stripes")?;
    assert_eq!(whole.len(), 8);
    let first = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    let path = PathBuf::from("store").join(text_name(first));
    let damaged = hurt(&kit, &path)?.files;
    let mut crash = 0_u64;
    loop {
        let files = Arc::new(damaged.restarted());
        let dying = kit.again(&files)?;
        files.crash_at(files.changes().saturating_add(crash));
        let ended = dying.synced(Duration::ZERO);
        drop(dying);
        let after = kit.again(&Arc::new(files.restarted()))?;
        if files.crashed() {
            let reason = match ended {
                Err(Failure::Refused { reason, .. }) => Some(reason),
                Ok(_) | Err(_) => None,
            };
            assert_eq!(reason.as_deref(), Some("the process crashed"), "crash {crash}");
            after.sync()?;
        }
        assert_eq!(after.found("stripes")?, whole, "crash {crash}");
        let now = after.collection.snapshot();
        assert_eq!((now.damaged().len(), now.manifest().lacking), (0, false), "crash {crash}");
        if !files.crashed() {
            break;
        }
        crash = crash.saturating_add(1);
    }
    assert!(crash > 8, "only {crash} writes were killed");
    Ok(())
}
