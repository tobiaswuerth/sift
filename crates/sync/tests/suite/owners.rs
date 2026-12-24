use std::mem::needs_drop;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_sync::addresses::{Addresses, Owner, Owners};
use sift_sync::source::{Extract, Listed, Listing, Source};
use sift_sync::sync;
use sift_testkit::kit::Kit;

use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

type Slot = <Owners as IntoIterator>::Item;

const MIB: u64 = 1 << 20;

fn address(number: u32) -> u128 {
    ContentHash::of(&number.to_le_bytes()).short()
}

#[test]
fn an_address_stays_with_whoever_takes_it_first_and_a_file_is_known_by_one_number() -> Tested {
    let addresses = Addresses::default();
    let (first, second) = (addresses.owner("first.jsonl")?, addresses.owner("second.jsonl")?);
    assert_eq!(addresses.owner("first.jsonl")?, first);
    assert_eq!([first == second, first == Owner::FILE, second == Owner::FILE], [false; 3]);
    let taken = [(1, first), (2, Owner::FILE), (1, second), (1, first), (2, second)]
        .map(|(number, owner)| addresses.take(address(number), owner));
    assert_eq!(taken, [None, None, Some(first), Some(first), Some(Owner::FILE)]);
    Ok(())
}

#[test]
fn a_file_past_the_last_number_is_refused_rather_than_given_another_files_number() -> Tested {
    let addresses = Addresses::default();
    assert_eq!(Owner::numbered("rows.jsonl", 0)?, addresses.owner("rows.jsonl")?);
    let last = Owner::numbered("rows.jsonl", 4_294_967_294)?;
    assert_ne!(last, Owner::numbered("rows.jsonl", 4_294_967_293)?);
    let refused = Owner::numbered("rows.jsonl", 4_294_967_295).map_err(|failure| failure.to_string());
    let told = "rows.jsonl: one sync cannot tell more than 4,294,967,295 files that hold others apart: \
                divide the folder among several collections";
    assert_eq!(refused, Err(told.to_owned()));
    Ok(())
}

#[test]
fn a_record_is_remembered_in_a_slot_of_20_bytes_that_refers_to_no_path() {
    assert_eq!(size_of::<Slot>(), 20);
    assert!(!needs_drop::<Slot>());
}

struct Watched {
    bytes: Vec<u8>,
    spans: Mutex<Vec<u64>>,
}

impl Source for Watched {
    fn list(&self, _folder: &str) -> Result<Listing, Failure> {
        let size = u64::try_from(self.bytes.len()).unwrap_or(0);
        let files = vec![Listed { name: "rows.jsonl".to_owned(), size, changed: 1 }];
        Ok(Listing { files, ..Listing::default() })
    }

    fn read(&self, _path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        locked(&self.spans).push(most);
        let from = usize::try_from(from).unwrap_or(usize::MAX);
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        let stamp = Stamp { size: u64::try_from(self.bytes.len()).unwrap_or(0), changed: 1 };
        Ok(Extract { bytes: self.bytes.iter().skip(from).take(most).copied().collect(), stamp })
    }
}

#[test]
fn a_file_of_records_is_read_one_mebibyte_at_a_time() -> Tested {
    let kit = Kit::new()?;
    let padding = " ".repeat(1_000);
    let line = |number: u32| format!("{{\"id\": \"r{number}\", \"text\": \"granite {number}\"{padding}}}\n");
    let bytes = (0..3_000).map(line).collect::<String>().into_bytes();
    let source = Arc::new(Watched { bytes, spans: Mutex::default() });
    let watched: Arc<dyn Source> = Arc::<Watched>::clone(&source);
    let report = sync(&kit.pool, &kit.collection, watched, plan(10_000, Duration::from_secs(60)))?;
    assert_eq!((report.added, report.failures), (3_000, 0));
    assert_eq!(*locked(&source.spans), [MIB; 3]);
    Ok(())
}

#[test]
fn of_two_records_with_one_id_in_far_parts_of_a_file_one_is_read_and_the_other_is_named() -> Tested {
    for round in 0..6 {
        let kit = Kit::new()?;
        let padding = " ".repeat(1_000);
        let line = |number: u32| {
            format!("{{\"id\": \"r{}\", \"text\": \"granite {round} {number}\"{padding}}}\n", number % 1_500)
        };
        kit.tree.put("rows.jsonl", &(0..3_000).map(line).collect::<String>());
        let report = kit.sync()?;
        assert_eq!((report.added, report.failures), (1_500, 1_500), "round {round}");
    }
    Ok(())
}

const FILE: &str = "rows.jsonl#a.txt";
const RECORD: &str = "{\"id\": \"a.txt\", \"text\": \"basalt record\"}\n";

#[test]
fn a_record_gets_the_address_of_a_file_once_that_file_is_gone() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put(FILE, "quartz file");
    kit.sync()?;
    kit.tree.put(FILE, "quartz file changed");
    kit.tree.put("rows.jsonl", RECORD);
    let both = kit.sync()?;
    assert_eq!((both.changed, both.failures, kit.found("quartz")?.len()), (1, 1, 1));
    kit.tree.remove(FILE);
    kit.tree.touch("rows.jsonl");
    let refused = kit.sync()?;
    assert_eq!((refused.removed, refused.failures), (1, 1));
    kit.tree.touch("rows.jsonl");
    let given = kit.sync()?;
    assert_eq!((given.added, given.failures, kit.found("basalt")?.len()), (1, 0, 1));
    Ok(())
}

#[test]
fn a_file_gets_the_address_of_a_record_once_that_record_is_gone() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("rows.jsonl", RECORD);
    kit.sync()?;
    kit.tree.put(FILE, "quartz file");
    let both = kit.sync()?;
    assert_eq!((both.added, both.failures, kit.found("basalt")?.len()), (0, 1, 1));
    kit.tree.remove("rows.jsonl");
    let refused = kit.sync()?;
    assert_eq!((refused.added, refused.failures, kit.found("basalt")?.len()), (0, 1, 0));
    let given = kit.sync()?;
    assert_eq!((given.added, given.failures, kit.found("quartz")?.len()), (1, 0, 1));
    Ok(())
}

#[test]
fn a_file_that_is_gone_is_removed_though_its_name_lies_under_an_unchanged_file_of_records() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("rows.jsonl", &RECORD.replace("a.txt", "b.txt"));
    kit.tree.put(FILE, "quartz file");
    assert_eq!(kit.sync()?.added, 2);
    kit.tree.remove(FILE);
    let report = kit.sync()?;
    assert_eq!((report.removed, report.unchanged, kit.found("quartz")?.len()), (1, 1, 0));
    assert_eq!(kit.found("basalt")?, ["kit/rows.jsonl#b.txt:1-1"]);
    Ok(())
}
