use std::sync::Arc;
use std::time::Duration;

use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_sync::marks::Marks;
use sift_sync::source::{Extract, Listed, Listing, Source};
use sift_sync::sync;
use sift_testkit::kit::Kit;

use crate::support::{plan, run};

type Tested = Result<(), Box<dyn std::error::Error>>;

const RECORDS: u64 = 6_000;
const ONCE: &str = "one note";
const ONE_RECORD: &str = "{\"id\": \"a\", \"text\": \"first granite\"}\n";

struct Twice {
    bytes: Vec<u8>,
}

impl Source for Twice {
    fn list(&self, _folder: &str) -> Result<Listing, Failure> {
        let listed = Listed { name: "twice.txt".to_owned(), size: 1, changed: 8 };
        Ok(Listing { files: vec![listed.clone(), listed], ..Listing::default() })
    }

    fn read(&self, _path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        let from = usize::try_from(from).unwrap_or(usize::MAX);
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        let bytes = self.bytes.iter().skip(from).take(most).copied().collect();
        Ok(Extract { bytes, stamp: Stamp { size: 1, changed: 8 } })
    }
}

#[test]
fn marks_keep_one_bit_for_each_row_of_each_layer() {
    let mut marks = Marks::new(&[70, 130]);
    assert_eq!((marks.bytes(), marks.marked()), (40, 0));
    let added = [marks.insert(0, 0), marks.insert(0, 0), marks.insert(0, 69), marks.insert(0, 70)];
    assert_eq!(added, [true, false, true, false]);
    let further = [marks.insert(1, 129), marks.insert(1, 130), marks.insert(2, 0)];
    assert_eq!(further, [true, false, false]);
    let present = [marks.contains(0, 69), marks.contains(0, 70), marks.contains(1, 130)];
    assert_eq!(present, [true, false, false]);
    let absent = [marks.contains(2, 0), marks.contains(1, 0)];
    assert_eq!(absent, [false, false]);
    assert_eq!(marks.marked(), 3);
    let empty = Marks::new(&[]);
    assert_eq!((empty.bytes(), empty.marked()), (0, 0));
}

#[test]
fn ten_million_rows_take_one_bit_each() {
    let rows = 10_000_000_usize;
    let marks = Marks::new(&[10_000_000]);
    assert_eq!(marks.bytes(), 1_250_000);
    assert_eq!(marks.bytes() * 8, rows);
}

#[test]
fn a_second_sync_of_an_unchanged_record_file_counts_its_documents() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("rows.jsonl", &format!("{ONE_RECORD}{{\"id\": \"b\", \"text\": \"second basalt\"}}\n"));
    let first = kit.sync()?;
    assert_eq!((first.added, first.unchanged), (2, 0));
    let reads = kit.tree.reads();
    let second = kit.sync()?;
    assert_eq!((second.added, second.changed, second.removed, second.unchanged), (0, 0, 0, 2));
    assert_eq!(kit.tree.reads(), reads);
    Ok(())
}

#[test]
fn a_second_sync_walks_the_catalog_of_a_large_record_file_in_reads_of_64_kibibytes() -> Tested {
    let kit = Kit::new()?;
    let rows: Vec<String> = (0..RECORDS).map(|id| format!("{{\"id\": \"{id}\", \"text\": \"tide {id}\"}}\n")).collect();
    kit.tree.put("rows.jsonl", &rows.concat());
    kit.sync()?;
    let catalog = kit.collection.snapshot().manifest().catalogs.clone();
    let bytes: u64 = catalog.iter().map(|layer| layer.imprint.length).sum();
    let before = kit.files.faults.reads();
    let second = kit.sync()?;
    let reads = kit.files.faults.reads().saturating_sub(before);
    assert_eq!((second.unchanged, catalog.len()), (RECORDS, 1));
    assert_eq!((bytes, reads), (627_577, 8));
    Ok(())
}

#[test]
fn a_catalog_path_listed_twice_is_counted_unchanged_once() -> Tested {
    let kit = Kit::new()?;
    let source: Arc<dyn Source> = Arc::new(Twice { bytes: ONCE.as_bytes().to_vec() });
    let first = sync(&kit.pool, &kit.collection, Arc::clone(&source), plan(3, Duration::from_secs(60)))?;
    assert_eq!((first.added, first.failures), (1, 0));
    let second = sync(&kit.pool, &kit.collection, source, plan(3, Duration::from_secs(60)))?;
    assert_eq!((second.added, second.changed, second.removed, second.unchanged, second.failures), (0, 0, 0, 1, 0));
    assert_eq!(kit.collection.snapshot().manifest().documents, 1);
    Ok(())
}

#[test]
fn a_path_holding_a_hash_is_remembered_beside_record_addresses() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("notes#1.txt", "granite note");
    let first = kit.sync()?;
    assert_eq!((first.added, first.failures), (1, 0));
    let second = kit.sync()?;
    assert_eq!((second.added, second.changed, second.unchanged, second.failures), (0, 0, 1, 0));
    assert_eq!(kit.found("granite")?, ["kit/notes#1.txt:1-1"]);
    Ok(())
}

#[test]
fn rows_across_a_block_boundary_are_marked_and_found() -> Tested {
    let kit = Kit::new()?;
    for number in 0..130 {
        kit.tree.put(&format!("docs/d{number:03}.txt"), &format!("granite note {number}"));
    }
    let seeded = run(&kit, plan(1000, Duration::from_secs(60)))?;
    assert_eq!((seeded.added, kit.collection.snapshot().catalog().layers().len()), (130, 1));
    kit.tree.remove("docs/d000.txt");
    kit.tree.remove("docs/d129.txt");
    let changed = run(&kit, plan(1000, Duration::from_secs(60)))?;
    assert_eq!((changed.added, changed.changed, changed.removed, changed.unchanged), (0, 0, 2, 128));
    assert_eq!(kit.found("granite")?.len(), 128);
    Ok(())
}

#[test]
fn every_layer_marks_its_own_rows() -> Tested {
    let kit = Kit::new()?;
    for name in ["a.txt", "b.txt", "c.txt"] {
        kit.tree.put(name, &format!("granite note {name}"));
    }
    assert_eq!(kit.sync()?.added, 3);
    for name in ["d.txt", "e.txt"] {
        kit.tree.put(name, &format!("granite note {name}"));
    }
    assert_eq!(kit.sync()?.added, 2);
    assert_eq!(kit.collection.snapshot().catalog().layers().len(), 2);
    kit.tree.remove("b.txt");
    kit.tree.remove("e.txt");
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.unchanged), (0, 0, 2, 3));
    assert_eq!(kit.found("granite")?.len(), 3);
    Ok(())
}
