use std::mem::needs_drop;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_store::failure::Failure;
use sift_sync::addresses::{AddressHash, Addresses, Owner};
use sift_sync::source::{Listed, Listing, Source};
use sift_sync::sync;
use sift_testkit::kit::Kit;

use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

const MIB: u64 = 1 << 20;

fn address(number: u32) -> u128 {
    ContentHash::of(&number.to_le_bytes()).short()
}

#[test]
fn an_address_is_held_by_whoever_took_it_last_and_a_file_is_known_by_one_number() {
    let addresses = Addresses::default();
    let (first, second) = (addresses.owner("first.jsonl"), addresses.owner("second.jsonl"));
    assert_eq!(addresses.owner("first.jsonl"), first);
    assert_eq!([first == second, first == Owner::FILE, second == Owner::FILE], [false; 3]);
    addresses.hold(address(1), first);
    addresses.hold(address(2), Owner::FILE);
    addresses.hold(address(3), first);
    addresses.hold(address(3), second);
    let held: Vec<Option<Owner>> = (0..4).map(|number| addresses.held_by(address(number))).collect();
    assert_eq!(held, [None, Some(first), Some(Owner::FILE), Some(second)]);
}

#[test]
fn a_record_is_remembered_in_a_slot_of_20_bytes_that_refers_to_no_path() {
    assert_eq!(size_of::<(AddressHash, Owner)>(), 20);
    assert!(!needs_drop::<(AddressHash, Owner)>());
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

    fn read(&self, _path: &str, from: u64, most: u64) -> Result<Vec<u8>, Failure> {
        locked(&self.spans).push(most);
        let from = usize::try_from(from).unwrap_or(usize::MAX);
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        Ok(self.bytes.iter().skip(from).take(most).copied().collect())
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
