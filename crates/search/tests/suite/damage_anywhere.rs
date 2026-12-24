use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_store::files::Files;
use sift_testkit::kit::Kit;

use crate::healing::{reopened, two_segments};

type Tested = Result<(), Box<dyn std::error::Error>>;

const MANIFEST: &str = "MANIFEST-";
const CATALOG: &str = "catalog/";
const TEXT: &str = ".text";
const WORDS: &str = ".lex";
const KINDS: [&str; 4] = [MANIFEST, CATALOG, TEXT, WORDS];

struct Store {
    kit: Kit,
    whole: Vec<String>,
}

struct Tally {
    places: usize,
    healed: usize,
}

#[derive(Clone, Copy)]
struct Every {
    step: usize,
    first: usize,
}

const BYTE: Every = Every { step: 1, first: 0 };

const fn fourth_byte_from(first: usize) -> Every {
    Every { step: 4, first }
}

fn store() -> Result<Store, Box<dyn std::error::Error>> {
    let kit = two_segments()?;
    kit.tree.put("old/zebra.md", "# Zebra\n\nstripes in the tall grass");
    kit.tree.put("more/tern.md", "# Tern\n\nstripes of cloud over the pier");
    let sound = reopened(&kit)?;
    sound.sync()?;
    let mut whole = sound.found("stripes")?;
    whole.sort_unstable();
    assert_eq!(whole.len(), 3);
    Ok(Store { kit, whole })
}

fn kind(path: &Path) -> Option<&'static str> {
    let name = path.to_string_lossy().replace('\\', "/");
    KINDS.into_iter().find(|kind| name.contains(kind))
}

fn sorted(found: Vec<String>) -> Vec<String> {
    let mut found = found;
    found.sort_unstable();
    found
}

fn whole_again_after_damage_to(wanted: &str, every: Every) -> Result<Tally, Box<dyn std::error::Error>> {
    let Store { kit, whole } = store()?;
    let mut tally = Tally { places: 0, healed: 0 };
    for path in kit.files.faults.paths().into_iter().filter(|path| kind(path) == Some(wanted)) {
        for place in (every.first..usize::try_from(kit.files.length(&path)?)?).step_by(every.step) {
            let files = Arc::new(kit.files.faults.restarted());
            files.faults.damage(&path, place);
            tally.places = tally.places.saturating_add(1);
            let hurt = kit.again(&files)?;
            hurt.sync()?;
            let first = hurt.search("stripes", 100_000)?;
            tally.healed = tally.healed.saturating_add(usize::from(first.partial.is_some()));
            if first.partial.is_some() {
                hurt.sync()?;
            }
            let last = hurt.search("stripes", 100_000)?;
            let found = sorted(last.hits.into_iter().map(|hit| hit.at).collect());
            assert_eq!((found, last.partial), (whole.clone(), None), "{} byte {place}", path.display());
        }
    }
    Ok(tally)
}

#[test]
fn every_file_of_the_store_is_of_a_kind_the_tests_below_damage() -> Tested {
    let Store { kit, .. } = store()?;
    let paths = kit.files.faults.paths();
    let unclaimed: Vec<String> =
        paths.iter().filter(|path| kind(path).is_none()).map(|path| path.display().to_string()).collect();
    assert_eq!(unclaimed, Vec::<String>::new());
    let mut seen: Vec<&str> = paths.iter().filter_map(|path| kind(path)).collect();
    seen.sort_unstable();
    seen.dedup();
    let mut all = KINDS.to_vec();
    all.sort_unstable();
    assert_eq!(seen, all);
    Ok(())
}

#[test]
fn a_manifest_damaged_at_any_byte_leaves_a_store_whole_after_at_most_two_syncs() -> Tested {
    let tally = whole_again_after_damage_to(MANIFEST, BYTE)?;
    assert!(tally.places > 0, "no manifest was damaged");
    Ok(())
}

#[test]
fn a_store_whose_only_manifest_is_damaged_or_gone_says_that_it_lacks_a_part_until_the_next_sync() -> Tested {
    let Store { kit, whole } = store()?;
    let mut manifests: Vec<PathBuf> = kit.files.faults.paths();
    manifests.retain(|path| kind(path) == Some(MANIFEST));
    manifests.sort_unstable();
    let newest = manifests.pop().ok_or("a manifest")?;
    manifests.iter().try_for_each(|older| kit.files.remove(older))?;
    let length = usize::try_from(kit.files.length(&newest)?)?;
    for place in [Some(0), Some(length / 2), Some(length - 1), None] {
        let files = Arc::new(kit.files.faults.restarted());
        match place {
            Some(place) => files.faults.damage(&newest, place),
            None => files.remove(&newest)?,
        }
        let hurt = kit.again(&files)?;
        let before = hurt.search("stripes", 100_000)?;
        assert_eq!((before.hits.len(), before.partial.is_some()), (0, true), "{place:?}");
        hurt.sync()?;
        let after = hurt.search("stripes", 100_000)?;
        let found = sorted(after.hits.into_iter().map(|hit| hit.at).collect());
        assert_eq!((found, after.partial), (whole.clone(), None), "{place:?}");
    }
    Ok(())
}

#[test]
fn a_catalog_layer_damaged_at_every_fourth_byte_from_the_first_leaves_a_store_whole_after_at_most_two_syncs() -> Tested
{
    let tally = whole_again_after_damage_to(CATALOG, fourth_byte_from(0))?;
    assert!(tally.places > 0, "no catalog layer was damaged");
    Ok(())
}

#[test]
fn a_catalog_layer_damaged_at_every_fourth_byte_from_the_second_leaves_a_store_whole_after_at_most_two_syncs() -> Tested
{
    let tally = whole_again_after_damage_to(CATALOG, fourth_byte_from(1))?;
    assert!(tally.places > 0, "no catalog layer was damaged");
    Ok(())
}

#[test]
fn a_catalog_layer_damaged_at_every_fourth_byte_from_the_third_leaves_a_store_whole_after_at_most_two_syncs() -> Tested
{
    let tally = whole_again_after_damage_to(CATALOG, fourth_byte_from(2))?;
    assert!(tally.places > 0, "no catalog layer was damaged");
    Ok(())
}

#[test]
fn a_catalog_layer_damaged_at_every_fourth_byte_from_the_fourth_leaves_a_store_whole_after_at_most_two_syncs() -> Tested
{
    let tally = whole_again_after_damage_to(CATALOG, fourth_byte_from(3))?;
    assert!(tally.places > 0, "no catalog layer was damaged");
    Ok(())
}

#[test]
fn a_text_file_damaged_at_every_fourth_byte_from_the_first_leaves_a_store_whole_after_at_most_two_syncs() -> Tested {
    let tally = whole_again_after_damage_to(TEXT, fourth_byte_from(0))?;
    assert!(tally.healed > 0, "a search after the first sync met damage that the sync had not");
    Ok(())
}

#[test]
fn a_text_file_damaged_at_every_fourth_byte_from_the_second_leaves_a_store_whole_after_at_most_two_syncs() -> Tested {
    let tally = whole_again_after_damage_to(TEXT, fourth_byte_from(1))?;
    assert!(tally.healed > 0, "a search after the first sync met damage that the sync had not");
    Ok(())
}

#[test]
fn a_text_file_damaged_at_every_fourth_byte_from_the_third_leaves_a_store_whole_after_at_most_two_syncs() -> Tested {
    let tally = whole_again_after_damage_to(TEXT, fourth_byte_from(2))?;
    assert!(tally.healed > 0, "a search after the first sync met damage that the sync had not");
    Ok(())
}

#[test]
fn a_text_file_damaged_at_every_fourth_byte_from_the_fourth_leaves_a_store_whole_after_at_most_two_syncs() -> Tested {
    let tally = whole_again_after_damage_to(TEXT, fourth_byte_from(3))?;
    assert!(tally.healed > 0, "a search after the first sync met damage that the sync had not");
    Ok(())
}

#[test]
fn a_word_file_damaged_at_every_fourth_byte_from_the_first_leaves_a_store_whole_after_at_most_two_syncs() -> Tested {
    let tally = whole_again_after_damage_to(WORDS, fourth_byte_from(0))?;
    assert!(tally.places > 0, "no word file was damaged");
    Ok(())
}

#[test]
fn a_word_file_damaged_at_every_fourth_byte_from_the_second_leaves_a_store_whole_after_at_most_two_syncs() -> Tested {
    let tally = whole_again_after_damage_to(WORDS, fourth_byte_from(1))?;
    assert!(tally.places > 0, "no word file was damaged");
    Ok(())
}

#[test]
fn a_word_file_damaged_at_every_fourth_byte_from_the_third_leaves_a_store_whole_after_at_most_two_syncs() -> Tested {
    let tally = whole_again_after_damage_to(WORDS, fourth_byte_from(2))?;
    assert!(tally.places > 0, "no word file was damaged");
    Ok(())
}

#[test]
fn a_word_file_damaged_at_every_fourth_byte_from_the_fourth_leaves_a_store_whole_after_at_most_two_syncs() -> Tested {
    let tally = whole_again_after_damage_to(WORDS, fourth_byte_from(3))?;
    assert!(tally.places > 0, "no word file was damaged");
    Ok(())
}
