use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_sync::report::Skipped;
use sift_sync::source::{Listed, Listing, Source};
use sift_sync::{Report, sync};
use sift_testkit::kit::Kit;

use crate::support::{plan, put, reopened, run, sized, tag};

type Tested = Result<(), Box<dyn std::error::Error>>;

const ONE_RECORD: &str = "{\"id\": \"a\", \"text\": \"first granite\"}\n";
const MIB: usize = 1 << 20;

struct Fixed {
    files: Vec<Listed>,
    bytes: Vec<u8>,
}

impl Fixed {
    fn named(names: &[&str], bytes: Vec<u8>) -> Arc<Self> {
        let files = names.iter().map(|name| Listed { name: (*name).to_owned(), size: 1, changed: 1 }).collect();
        Arc::new(Self { files, bytes })
    }
}

impl Source for Fixed {
    fn list(&self, _folder: &str) -> Result<Listing, Failure> {
        Ok(Listing { files: self.files.clone(), ..Listing::default() })
    }

    fn read(&self, _path: &str, from: u64, most: u64) -> Result<Vec<u8>, Failure> {
        let from = usize::try_from(from).unwrap_or(usize::MAX);
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        Ok(self.bytes.iter().skip(from).take(most).copied().collect())
    }
}

struct Endless;

impl Source for Endless {
    fn list(&self, _folder: &str) -> Result<Listing, Failure> {
        Ok(Listing {
            files: vec![Listed { name: "endless.jsonl".to_owned(), size: 1, changed: 1 }],
            ..Listing::default()
        })
    }

    fn read(&self, _path: &str, _from: u64, most: u64) -> Result<Vec<u8>, Failure> {
        Ok(vec![b'x'; usize::try_from(most).unwrap_or(0)])
    }
}

struct Huge;

impl Source for Huge {
    fn list(&self, _folder: &str) -> Result<Listing, Failure> {
        Ok(Listing { files: vec![Listed { name: "huge.txt".to_owned(), size: 1, changed: 1 }], ..Listing::default() })
    }

    fn read(&self, _path: &str, _from: u64, most: u64) -> Result<Vec<u8>, Failure> {
        Ok(vec![b'x'; usize::try_from(most).unwrap_or(0)])
    }
}

fn reason(result: Result<Report, Failure>) -> String {
    result.err().map_or_else(String::new, |failure| failure.to_string())
}

#[test]
fn a_folder_that_cannot_be_listed_is_named_and_what_it_held_is_kept() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("ok.txt", "a readable note");
    kit.tree.put("bad/x.txt", "a held note");
    kit.tree.put("bad/y.jsonl", ONE_RECORD);
    assert_eq!(kit.sync()?.added, 3);
    kit.tree.refuse(&["bad"]);
    let report = kit.sync()?;
    assert_eq!(report.failed, [Skipped { path: "bad".to_owned(), reason: "bad: access is denied".to_owned() }]);
    assert_eq!((report.removed, report.unchanged), (0, 1));
    assert_eq!(kit.collection.snapshot().manifest().documents, 3);
    Ok(())
}

#[test]
fn a_root_that_cannot_be_listed_fails_the_sync_and_changes_nothing() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("ok.txt", "a readable note");
    kit.sync()?;
    kit.tree.refuse(&[""]);
    let failed = reason(kit.sync());
    assert!(failed.ends_with("its folder could not be listed, so nothing was changed: : access is denied"), "{failed}");
    assert_eq!(kit.collection.snapshot().manifest().documents, 1);
    Ok(())
}

#[test]
fn a_source_that_unwinds_fails_the_sync_with_why() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("boom.txt", "never indexed");
    kit.tree.breaks(&["boom.txt"]);
    let failed = reason(kit.sync());
    assert!(failed.ends_with("the sync stopped on an internal error: the source broke reading boom.txt"), "{failed}");
    Ok(())
}

#[test]
fn folders_wait_their_turn_when_the_listing_stage_is_full() -> Tested {
    let kit = Kit::new()?;
    for folder in ["a", "b", "c"] {
        kit.tree.put(&format!("{folder}/note.txt"), &format!("note of {folder}"));
    }
    let mut full = plan(3, Duration::from_secs(60));
    full.rooms = [0, 1, 1, 1, 1, 1];
    let report = run(&kit, full)?;
    assert_eq!((report.added, report.failures), (3, 0));
    Ok(())
}

#[test]
fn files_of_unknown_formats_are_counted_as_skipped() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("ok.txt", "a readable note");
    kit.tree.put("skip.bin", "not read");
    let report = kit.sync()?;
    assert_eq!((report.added, report.skipped), (1, 1));
    assert_eq!(
        report.skipped_files,
        [Skipped {
            path: "skip.bin".to_owned(),
            reason: "is not a format sift reads: convert it to Markdown, text or JSON Lines".to_owned()
        }]
    );
    Ok(())
}

#[test]
fn a_file_listed_twice_is_read_once() -> Tested {
    let kit = Kit::new()?;
    let source = Fixed::named(&["twice.txt", "twice.txt"], b"one note".to_vec());
    let report = sync(&kit.pool, &kit.collection, source, plan(3, Duration::from_secs(60)))?;
    assert_eq!((report.added, report.failures), (1, 0));
    Ok(())
}

#[test]
fn files_and_records_with_the_same_text_are_indexed_once_and_both_kept() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("one.txt", "the same note");
    kit.tree.put("two.txt", "the same note");
    kit.tree.put("one.jsonl", ONE_RECORD);
    kit.tree.put("two.jsonl", ONE_RECORD);
    let report = kit.sync()?;
    assert_eq!((report.added, report.passages, report.failures), (4, 2, 0));
    assert_eq!(kit.collection.snapshot().manifest().documents, 4);
    Ok(())
}

#[test]
fn a_file_over_64_mib_is_named_as_failed_and_not_indexed() -> Tested {
    let kit = Kit::new()?;
    let report = sync(&kit.pool, &kit.collection, Arc::new(Huge), plan(3, Duration::from_secs(60)))?;
    assert_eq!(
        report.failed,
        [Skipped { path: "huge.txt".to_owned(), reason: "is larger than 64 MiB: split the file".to_owned() }]
    );
    assert_eq!((report.added, report.failures), (0, 1));
    assert_eq!(kit.collection.snapshot().manifest().documents, 0);
    Ok(())
}

#[test]
fn a_record_line_over_64_mib_is_named_as_failed() -> Tested {
    let kit = Kit::new()?;
    let report = sync(&kit.pool, &kit.collection, Arc::new(Endless), plan(3, Duration::from_secs(60)))?;
    let reason = "holds a line longer than 64 MiB: split it";
    assert_eq!(report.failed, [Skipped { path: "endless.jsonl".to_owned(), reason: reason.to_owned() }]);
    Ok(())
}

#[test]
fn a_record_line_longer_than_the_first_read_is_read_whole() -> Tested {
    let kit = Kit::new()?;
    let padding = " ".repeat(4 * MIB + MIB / 2);
    kit.tree.put(
        "long.jsonl",
        &format!("{{\"id\": \"x\",{padding}\"text\": \"ab ab\"}}\n{{\"id\": \"y\", \"text\": \"short\"}}\n"),
    );
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (2, 0));
    Ok(())
}

#[test]
fn a_records_file_over_the_first_read_is_read_in_parts_with_true_line_numbers() -> Tested {
    let kit = Kit::new()?;
    let text = "word ".repeat(2_000);
    let lines: Vec<String> =
        (0..500)
            .map(|number| {
                if number == 449 { "{".to_owned() } else { format!("{{\"id\": \"r{number}\", \"text\": \"{text}\"}}") }
            })
            .collect();
    kit.tree.put("many.jsonl", &lines.join("\n"));
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (499, 1));
    let failed = report.failed.first().ok_or("one failure")?;
    assert_eq!(failed.path, "many.jsonl");
    assert!(failed.reason.starts_with("line 450 is not JSON: "), "{}", failed.reason);
    Ok(())
}

#[test]
fn a_records_file_that_cannot_be_read_is_named_and_its_records_are_kept() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("rows.jsonl", ONE_RECORD);
    assert_eq!(kit.sync()?.added, 1);
    kit.tree.touch("rows.jsonl");
    kit.tree.refuse(&["rows.jsonl"]);
    let report = kit.sync()?;
    assert_eq!(
        report.failed,
        [Skipped { path: "rows.jsonl".to_owned(), reason: "rows.jsonl: access is denied".to_owned() }]
    );
    assert_eq!((report.removed, kit.collection.snapshot().manifest().documents), (0, 1));
    Ok(())
}

#[test]
fn a_touched_records_file_with_the_same_records_changes_nothing() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("rows.jsonl", &format!("{ONE_RECORD}{{\"id\": \"b\", \"text\": \"second basalt\"}}\n"));
    kit.sync()?;
    kit.tree.touch("rows.jsonl");
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.unchanged), (0, 0, 0, 2));
    Ok(())
}

#[test]
fn a_changed_file_is_counted_as_changed_and_an_unchanged_one_as_unchanged() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "first version");
    kit.tree.put("b.txt", "stable note");
    kit.sync()?;
    kit.tree.put("a.txt", "second version");
    let edited = kit.sync()?;
    assert_eq!((edited.added, edited.changed, edited.removed, edited.unchanged), (0, 1, 0, 1));
    kit.tree.remove("b.txt");
    let removed = kit.sync()?;
    assert_eq!((removed.changed, removed.removed, removed.unchanged), (0, 1, 1));
    let steady = kit.sync()?;
    assert_eq!((steady.added, steady.changed, steady.removed, steady.unchanged), (0, 0, 0, 1));
    Ok(())
}

#[test]
fn a_document_deleted_and_added_back_is_found_again_without_being_indexed_twice() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 10);
    sized(&kit, 10)?;
    kit.tree.remove("docs/d000.txt");
    kit.tree.remove("docs/d001.txt");
    sized(&kit, 10)?;
    assert_eq!(kit.found(&tag(0))?, Vec::<String>::new());
    put(&kit, 0, 1);
    let report = sized(&kit, 10)?;
    assert_eq!((report.added, report.passages), (1, 0));
    assert_eq!(kit.found(&tag(0))?, ["kit/docs/d000.txt:1-1"]);
    assert_eq!(kit.collection.snapshot().manifest().documents, 9);
    Ok(())
}

#[test]
fn a_lost_store_file_met_by_a_sync_is_left_out_and_what_it_held_is_derived_again() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("old.txt", "an old note");
    kit.sync()?;
    let id = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    kit.files.remove(&Path::new("store").join(format!("seg/{id}.lex")))?;
    kit.tree.put("copy.txt", "an old note");
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.passages, report.failures), (1, 0, 1, 0));
    let now = kit.collection.snapshot();
    assert_eq!((now.manifest().documents, now.manifest().lacking, now.damaged().len()), (2, false, 0));
    let places: Vec<String> =
        kit.search("old", 4000)?.hits.into_iter().flat_map(|hit| [vec![hit.at], hit.copies].concat()).collect();
    assert_eq!(places, ["kit/copy.txt:1-1", "kit/old.txt"]);
    Ok(())
}

#[test]
fn a_lost_catalog_file_met_by_a_sync_is_left_out_and_the_catalog_built_anew() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("old.txt", "an old note");
    kit.sync()?;
    let lost =
        kit.files.faults.paths().into_iter().find(|path| path.to_string_lossy().contains("cat")).ok_or("a catalog")?;
    kit.files.remove(&lost)?;
    let report = kit.sync()?;
    assert_eq!((report.added, report.unchanged, report.passages, report.failures), (1, 0, 0, 0));
    let now = kit.collection.snapshot();
    assert_eq!((now.manifest().documents, now.manifest().lacking, now.damaged().len()), (1, false, 0));
    assert_eq!(kit.found("old")?, ["kit/old.txt:1-1"]);
    Ok(())
}

#[test]
fn many_small_syncs_fold_the_catalog_layers_and_lose_no_document() -> Tested {
    let kit = Kit::new()?;
    for number in 0..9 {
        kit.tree.put(&format!("n{number}.txt"), &format!("note number {number} granite"));
        kit.sync()?;
    }
    assert_eq!(kit.collection.snapshot().manifest().documents, 9);
    assert_eq!(kit.found("granite")?.len(), 9);
    assert_eq!(kit.collection.snapshot().manifest().catalogs.len(), 3);
    Ok(())
}

#[test]
fn a_sync_killed_at_any_write_leaves_a_state_the_next_sync_completes() -> Tested {
    let mut kit = Kit::new()?;
    put(&kit, 0, 24);
    let seed = Arc::new(kit.files.faults.restarted());
    kit.collection = reopened(&seed, &kit.clock)?;
    kit.sync()?;
    let changes = seed.faults.changes();
    assert!(changes > 40, "{changes}");
    for crash in 0..changes {
        let files = Arc::new(kit.files.faults.restarted());
        kit.collection = reopened(&files, &kit.clock)?;
        files.faults.crash_at(crash);
        let ended = kit.sync();
        if files.faults.crashed() {
            let failed = reason(ended);
            assert!(failed.ends_with("the process crashed"), "crash {crash}: {failed}");
        } else {
            assert_eq!(
                ended.map(|report| report.failures).ok(),
                Some(0),
                "crash {crash}: a sync that met no crash ends whole"
            );
        }
        let after = Arc::new(files.faults.restarted());
        kit.collection = reopened(&after, &kit.clock)?;
        kit.sync()?;
        assert_eq!(kit.found("ferry")?.len(), 24, "crash {crash}");
    }
    Ok(())
}

#[test]
fn a_file_touched_without_a_change_of_text_changes_nothing() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "a steady note");
    kit.sync()?;
    kit.tree.touch("a.txt");
    let touched = kit.sync()?;
    assert_eq!((touched.added, touched.changed, touched.removed, touched.passages), (0, 0, 0, 0));
    assert_eq!(kit.found("steady")?, ["kit/a.txt:1-1"]);
    Ok(())
}

#[test]
fn a_catalog_folded_down_to_nothing_leaves_an_empty_store() -> Tested {
    let kit = Kit::new()?;
    for name in ["a.txt", "b.txt"] {
        kit.tree.put(name, &format!("note {name}"));
        kit.sync()?;
        kit.tree.remove(name);
        kit.sync()?;
    }
    assert_eq!(kit.collection.snapshot().manifest().documents, 0);
    assert_eq!(kit.found("note")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_file_whose_path_became_failed_is_not_counted_as_removed() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("huge.txt", "a small note");
    assert_eq!(kit.sync()?.added, 1);
    let report = sync(&kit.pool, &kit.collection, Arc::new(Huge), plan(3, Duration::from_secs(60)))?;
    assert_eq!((report.failures, report.removed), (1, 0));
    Ok(())
}
