use std::sync::Arc;

use sift_sync::Report;
use sift_sync::report::Skipped;
use sift_testkit::converter::nest;
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;

use crate::nested::{INSIDE_TWICE, Tested, inner, outer, pack, refused, rig, skipped};

const FILE: &str = "rows.jsonl#a.txt";
const TAKEN: &str = "its address is also another document's: rename the file or give the record another id";
const STAYS: &str = "; what an earlier sync read of it is still found";
const DAMAGED: &str = "the picture is damaged";
const ROWS: &str =
    "{\"id\": \"a\", \"text\": \"granite sound\"}\nnot json\n[1]\n{\"id\": \"a\", \"text\": \"basalt\"}\n";

#[derive(Debug, PartialEq, Eq)]
struct Counted {
    added: u64,
    changed: u64,
    removed: u64,
    unchanged: u64,
}

const fn counted(report: &Report) -> Counted {
    let Report { added, changed, removed, unchanged, .. } = *report;
    Counted { added, changed, removed, unchanged }
}

fn assert_told(report: &Report, told: &[Skipped]) {
    assert_eq!(report.failed, told);
    assert_eq!(report.failures, u64::try_from(told.len()).unwrap_or(u64::MAX));
}

#[test]
fn a_record_refused_for_the_address_of_a_file_is_found_once_that_file_is_gone_with_no_file_touched() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put(FILE, "quartz file");
    kit.sync()?;
    kit.tree.put("rows.jsonl", "{\"id\": \"a.txt\", \"text\": \"basalt record\"}\n");
    let refusal = [skipped("rows.jsonl", &format!("line 1: {TAKEN}"))];
    for _ in 0..3 {
        assert_told(&kit.sync()?, &refusal);
    }
    kit.tree.remove(FILE);
    let leaving = kit.sync()?;
    assert_told(&leaving, &refusal);
    assert_eq!(leaving.removed, 1);
    let given = kit.sync()?;
    assert_told(&given, &[]);
    assert_eq!((given.added, kit.found("basalt")?), (1, vec!["kit/rows.jsonl#a.txt:1-1".to_owned()]));
    let last = kit.sync()?;
    assert_told(&last, &[]);
    assert_eq!(counted(&last), Counted { added: 0, changed: 0, removed: 0, unchanged: 1 });
    Ok(())
}

#[test]
fn a_file_of_records_refused_for_a_line_and_for_an_address_is_read_again_until_the_address_is_free() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put(FILE, "quartz file");
    kit.sync()?;
    kit.tree.put("rows.jsonl", "not json\n{\"id\": \"a.txt\", \"text\": \"basalt record\"}\n");
    kit.tree.remove(FILE);
    assert_eq!(kit.sync()?.failures, 2);
    let given = kit.sync()?;
    let line = [skipped("rows.jsonl", "line 1 is not JSON: expected ident at line 1 column 2")];
    assert_told(&given, &line);
    assert_eq!((given.added, kit.found("basalt")?), (1, vec!["kit/rows.jsonl#a.txt:1-1".to_owned()]));
    let reads = kit.tree.reads();
    assert_told(&kit.sync()?, &line);
    assert_eq!(kit.tree.reads(), reads);
    Ok(())
}

#[test]
fn a_document_inside_a_file_refused_for_the_address_of_a_file_is_found_once_that_file_is_gone() -> Tested {
    let (fake, kit) = rig()?;
    kit.tree.put("pack.aa#one.md", "quartz literal");
    kit.sync()?;
    pack(&fake, &kit, vec![outer("granite outer"), inner("one.md", "basalt inner")]);
    let refusal = [skipped("pack.aa#one.md", TAKEN)];
    assert_told(&kit.sync()?, &refusal);
    assert_eq!(kit.found("granite")?, ["kit/pack.aa:1-1"]);
    kit.tree.remove("pack.aa#one.md");
    assert_told(&kit.sync()?, &refusal);
    let given = kit.sync()?;
    assert_told(&given, &[]);
    assert_eq!((given.added, kit.found("basalt")?), (1, vec!["kit/pack.aa#one.md:1-1".to_owned()]));
    let calls = fake.calls().len();
    assert_eq!(counted(&kit.sync()?), Counted { added: 0, changed: 0, removed: 0, unchanged: 2 });
    assert_eq!(fake.calls().len(), calls);
    Ok(())
}

#[test]
fn records_refused_for_their_lines_are_told_by_every_sync_without_reading_the_file_until_it_changes() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("rows.jsonl", ROWS);
    let first = kit.sync()?;
    assert_eq!((first.added, first.failures), (1, 3));
    let reads = kit.tree.reads();
    let told = "line 2 is not JSON: expected ident at line 1 column 2; 3 refusals in this file";
    for _ in 0..2 {
        let again = kit.sync()?;
        assert_told(&again, &[skipped("rows.jsonl", told)]);
        assert_eq!(counted(&again), Counted { added: 0, changed: 0, removed: 0, unchanged: 1 });
    }
    assert_eq!(kit.tree.reads(), reads);
    kit.tree.put("rows.jsonl", "{\"id\": \"a\", \"text\": \"granite sound\"}\n[1]\n");
    assert_told(&kit.sync()?, &[skipped("rows.jsonl", "line 2 is not a JSON object")]);
    assert_told(&kit.sync()?, &[skipped("rows.jsonl", "line 2 is not a JSON object")]);
    kit.tree.put("rows.jsonl", "{\"id\": \"a\", \"text\": \"granite sound\"}\n");
    for _ in 0..2 {
        let mended = kit.sync()?;
        assert_told(&mended, &[]);
        assert_eq!(counted(&mended), Counted { added: 0, changed: 0, removed: 0, unchanged: 1 });
    }
    assert_eq!(kit.collection.snapshot().manifest().documents, 1);
    Ok(())
}

#[test]
fn what_is_refused_inside_a_file_is_told_by_every_sync_and_the_file_is_converted_once() -> Tested {
    let (fake, kit) = rig()?;
    pack(
        &fake,
        &kit,
        vec![outer("granite outer"), refused("bad", DAMAGED), inner("a", "basalt"), inner("a", "quartz")],
    );
    assert_told(&kit.sync()?, &[skipped("pack.aa#a", INSIDE_TWICE), skipped("pack.aa#bad", DAMAGED)]);
    let told = format!("holds `bad`, which is left out: {DAMAGED}; 2 refusals in this file");
    for _ in 0..2 {
        let again = kit.sync()?;
        assert_told(&again, &[skipped("pack.aa", &told)]);
        assert_eq!(counted(&again), Counted { added: 0, changed: 0, removed: 0, unchanged: 2 });
    }
    assert_eq!(fake.calls(), ["pack.aa"]);
    kit.tree.put("left.bin", "");
    kit.tree.remove("pack.aa");
    let gone = kit.sync()?;
    assert_told(&gone, &[]);
    assert_eq!(counted(&gone), Counted { added: 0, changed: 0, removed: 2, unchanged: 0 });
    Ok(())
}

#[test]
fn a_document_inside_a_file_that_was_readable_and_is_now_refused_is_no_longer_found() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, vec![outer("granite outer"), inner("a", "basalt first"), inner("b", "quartz second")]);
    kit.sync()?;
    nest(&fake, "pack.aa", vec![outer("granite outer"), refused("a", DAMAGED), inner("b", "quartz second")]);
    kit.tree.put("pack.aa", "other bytes of the pack");
    let report = kit.sync()?;
    assert_told(&report, &[skipped("pack.aa#a", DAMAGED)]);
    assert_eq!(counted(&report), Counted { added: 0, changed: 1, removed: 1, unchanged: 1 });
    assert_eq!(kit.found("basalt")?, Vec::<String>::new());
    assert_eq!(kit.found("quartz")?, ["kit/pack.aa#b:1-1"]);
    assert_eq!(kit.collection.snapshot().manifest().documents, 2);
    Ok(())
}

#[test]
fn a_file_that_cannot_be_opened_says_that_its_earlier_text_is_still_found_and_only_if_it_has_one() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("folder/note.txt", "granite");
    kit.tree.put("note.txt", "basalt");
    kit.tree.put("new.txt#beside.txt", "slate");
    kit.tree.put("rows.jsonl", "{\"id\": \"a\", \"text\": \"quartz\"}\n");
    kit.sync()?;
    kit.tree.put("new.txt", "marble");
    kit.tree.put("new.jsonl", "{\"id\": \"a\", \"text\": \"marble\"}\n");
    kit.tree.touch("note.txt");
    kit.tree.touch("rows.jsonl");
    kit.tree.refuse(&["folder", "note.txt", "rows.jsonl", "new.txt", "new.jsonl"]);
    let denied = |path: &str, stays: &str| skipped(path, &format!("{path}: access is denied{stays}"));
    let told = [
        denied("folder", STAYS),
        denied("new.jsonl", ""),
        denied("new.txt", ""),
        denied("note.txt", STAYS),
        denied("rows.jsonl", STAYS),
    ];
    for _ in 0..2 {
        assert_told(&kit.sync()?, &told);
    }
    for word in ["granite", "basalt", "quartz"] {
        assert_eq!(kit.found(word)?.len(), 1, "{word}");
    }
    Ok(())
}

pub(crate) fn reopened(kit: &Kit, files: &Arc<Memory>) -> Result<Kit, Box<dyn std::error::Error>> {
    let mut again = kit.again(files)?;
    again.converter.clone_from(&kit.converter);
    Ok(again)
}

#[test]
fn a_sync_killed_at_any_write_never_makes_the_next_one_silent_about_what_was_refused() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, vec![outer("granite outer"), refused("bad", DAMAGED)]);
    kit.tree.put("rows.jsonl", ROWS);
    let mut crash = 0;
    loop {
        let files = Arc::new(kit.files.faults.restarted());
        files.faults.crash_at(files.faults.changes().saturating_add(crash));
        drop(reopened(&kit, &files)?.sync());
        let after = reopened(&kit, &Arc::new(files.faults.restarted()))?;
        for _ in 0..2 {
            let told: Vec<String> = after.sync()?.failed.into_iter().map(|skipped| skipped.path).collect();
            assert!(told.iter().any(|path| path.starts_with("pack.aa")), "crash {crash}: {told:?}");
            assert!(told.contains(&"rows.jsonl".to_owned()), "crash {crash}: {told:?}");
        }
        if !files.faults.crashed() {
            break;
        }
        crash += 1;
    }
    assert!(crash > 5, "only {crash} writes were killed");
    Ok(())
}
