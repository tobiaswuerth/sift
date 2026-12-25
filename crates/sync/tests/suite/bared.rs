use std::sync::Arc;
use std::time::Duration;

use sift_store::failure::Failure;
use sift_store::manifest::Manifest;
use sift_sync::source::{Extract, Listing, Source};
use sift_sync::sync;
use sift_testkit::kit::Kit;

use crate::space::{space, spaced};
use crate::stages::reason;
use crate::support::{plan, put, segments};

type Tested = Result<(), Box<dyn std::error::Error>>;

const KEPT: &str = "its folder holds no file any more, so nothing was changed among its documents: bring its files back and sync again (a drive that is not connected can leave an empty folder), or run `sift remove` if they are meant to be gone";

#[derive(Clone, Copy)]
enum Odd {
    Unnamed,
    Endless,
}

impl Source for Odd {
    fn list(&self, _folder: &str) -> Result<Listing, Failure> {
        Ok(match self {
            Self::Unnamed => {
                let unnamed = ["a\u{fffd}", "b\u{fffd}"].map(str::to_owned).to_vec();
                Listing { unnamed, ..Listing::default() }
            }
            Self::Endless => Listing { folders: vec!["a".to_owned()], ..Listing::default() },
        })
    }

    fn read(&self, path: &str, _from: u64, _most: u64) -> Result<Extract, Failure> {
        Err(Failure::Missing(path.into()))
    }
}

fn documents(kit: &Kit) -> u64 {
    kit.collection.snapshot().manifest().documents
}

#[test]
fn a_folder_that_lists_empty_keeps_its_documents_and_says_the_way_out_until_a_file_is_back() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("ferry.txt", "the ferry leaves at noon");
    kit.tree.put("old/tram.txt", "the tram runs all night");
    kit.sync()?;
    let taken = ["ferry.txt", "old/tram.txt"].map(|path| (path, kit.tree.exchange(path, None)));
    for _ in 0..2 {
        let failed = reason(kit.sync());
        assert!(failed.ends_with(KEPT), "{failed}");
        assert_eq!((documents(&kit), kit.found("tram")?), (2, vec!["kit/old/tram.txt:1-1".to_owned()]));
    }
    for (path, leaf) in taken {
        kit.tree.exchange(path, leaf);
    }
    let back = kit.sync()?;
    assert_eq!((back.unchanged, back.added, back.removed, back.passages), (2, 0, 0, 0));
    Ok(())
}

#[test]
fn what_the_system_itself_leaves_in_a_folder_counts_as_no_file_and_any_other_file_does() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("ferry.txt", "the ferry leaves at noon");
    kit.tree.put("old/tram.txt", "the tram runs all night");
    kit.sync()?;
    let taken = ["ferry.txt", "old/tram.txt"].map(|path| (path, kit.tree.exchange(path, None)));
    for name in ["desktop.ini", "old/Thumbs.db", "old/.DS_Store", "AUTORUN.INF"] {
        kit.tree.put(name, "of the system");
    }
    let failed = reason(kit.sync());
    assert!(failed.ends_with(KEPT), "{failed}");
    assert_eq!((documents(&kit), kit.found("tram")?), (3, vec!["kit/old/tram.txt:1-1".to_owned()]));
    for (path, leaf) in taken {
        kit.tree.exchange(path, leaf);
    }
    let back = kit.sync()?;
    assert_eq!((back.unchanged, back.removed), (3, 0));
    for path in ["ferry.txt", "old/tram.txt"] {
        kit.tree.exchange(path, None);
    }
    kit.tree.put("old/desktop.ini.bak", "of a person");
    let gone = kit.sync()?;
    assert_eq!((gone.removed, documents(&kit)), (2, 1));
    Ok(())
}

#[test]
fn a_folder_that_never_gave_a_document_syncs_empty() -> Tested {
    let kit = Kit::new()?;
    assert_eq!((kit.sync()?.failures, documents(&kit)), (0, 0));
    kit.tree.put("tune.bin", "no text");
    assert_eq!(kit.sync()?.skipped, 1);
    kit.tree.remove("tune.bin");
    assert_eq!((kit.sync()?.failures, documents(&kit)), (0, 0));
    Ok(())
}

#[test]
fn one_file_that_is_left_shows_that_the_folder_is_there_and_the_others_are_removed() -> Tested {
    let kit = Kit::new()?;
    for name in ["ferry.txt", "tram.txt", "tune.bin"] {
        kit.tree.put(name, &format!("a note on {name}"));
    }
    kit.sync()?;
    kit.tree.remove("ferry.txt");
    kit.tree.remove("tram.txt");
    assert_eq!((kit.sync()?.removed, documents(&kit)), (2, 0));
    kit.tree.remove("tune.bin");
    assert_eq!((kit.sync()?.failures, documents(&kit)), (0, 0));
    Ok(())
}

#[test]
fn a_folder_inside_that_cannot_be_listed_keeps_its_own_documents_and_no_others() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("ferry.txt", "the ferry leaves at noon");
    kit.tree.put("locked/tram.txt", "the tram runs all night");
    kit.sync()?;
    kit.tree.remove("ferry.txt");
    kit.tree.refuse(&["locked"]);
    let report = kit.sync()?;
    assert_eq!((report.failures, report.removed, documents(&kit)), (1, 1, 1));
    Ok(())
}

#[test]
fn a_marked_store_that_holds_nothing_loses_its_mark_over_an_empty_folder() -> Tested {
    let kit = Kit::new()?;
    let marked = Manifest { lacking: true, ..kit.collection.snapshot().manifest().clone() };
    assert!(kit.collection.turn().publish(marked)?.manifest().lacking);
    assert_eq!(kit.sync()?.failures, 0);
    assert!(!kit.collection.snapshot().manifest().lacking);
    Ok(())
}

#[test]
fn segments_whose_documents_are_all_removed_keep_no_empty_folder_from_syncing() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    kit.tree.put("tune.bin", "no text");
    put(&kit, 0, 24);
    kit.sync()?;
    (0..24).for_each(|number| kit.tree.remove(&format!("docs/d{number:03}.txt")));
    kit.sync()?;
    assert_eq!((documents(&kit), segments(&kit)), (0, 8));
    kit.tree.remove("tune.bin");
    assert_eq!(kit.sync()?.failures, 0);
    Ok(())
}

#[test]
fn a_store_that_lost_its_catalog_keeps_its_segments_while_the_folder_lists_empty() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("ferry.txt", "the ferry leaves at noon");
    kit.sync()?;
    let catalog = |path: &std::path::PathBuf| path.to_string_lossy().contains("catalog");
    let layer = kit.files.faults.paths().into_iter().find(catalog).ok_or("a layer")?;
    let files = Arc::new(kit.files.faults.restarted());
    files.faults.damage(&layer, 9);
    let again = kit.again(&files)?;
    let taken = again.tree.exchange("ferry.txt", None);
    let failed = reason(again.sync());
    assert!(failed.ends_with(KEPT), "{failed}");
    again.tree.exchange("ferry.txt", taken);
    let back = again.sync()?;
    assert_eq!((back.added, back.passages, again.found("ferry")?), (1, 0, vec!["kit/ferry.txt:1-1".to_owned()]));
    Ok(())
}

#[test]
fn a_name_that_cannot_be_read_and_a_nesting_too_deep_show_that_the_folder_is_there() -> Tested {
    for (odd, failures) in [(Odd::Unnamed, 2), (Odd::Endless, 1)] {
        let kit = Kit::new()?;
        kit.tree.put("ferry.txt", "the ferry leaves at noon");
        kit.sync()?;
        let report = sync(&kit.pool, &kit.collection, Arc::new(odd), plan(3, Duration::from_secs(60)))?;
        assert_eq!((report.failures, report.removed, documents(&kit)), (failures, 1, 0));
    }
    Ok(())
}
