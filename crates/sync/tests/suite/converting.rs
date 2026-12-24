use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_convert::Converter;
use sift_sync::report::Skipped;
use sift_sync::source::Source;
use sift_sync::{Heard, Plan, watched};
use sift_testkit::clock::until;
use sift_testkit::converter::{ConverterFake, Trouble, change, entered};
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn converted() -> Arc<ConverterFake> {
    let fake = Arc::new(ConverterFake::new());
    fake.supporting("aa", "alpha", 1);
    fake.supporting("bb", "beta", 1);
    fake
}

fn kit(fake: &Arc<ConverterFake>) -> Result<Kit, Box<dyn std::error::Error>> {
    let mut kit = Kit::new()?;
    let held = Arc::clone(fake);
    let converter: Arc<dyn Converter> = held;
    kit.converter = Some(converter);
    Ok(kit)
}

#[test]
fn a_converted_file_is_found_by_its_words_and_read_by_lines() -> Tested {
    let fake = converted();
    let kit = kit(&fake)?;
    kit.tree.put("doc.aa", "granite ferry\nsecond line");
    kit.tree.put("note.txt", "granite text");
    kit.tree.put("note.md", "# granite markdown");
    kit.tree.put("rows.jsonl", "{\"id\": \"a\", \"text\": \"granite record\"}\n");
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (4, 0));
    assert_eq!(fake.calls(), ["doc.aa"]);
    assert_eq!(kit.found("granite")?.len(), 4);
    assert_eq!(kit.found("ferry")?, ["kit/doc.aa:1-2"]);
    let lines = kit.read("kit/doc.aa:1-2", 4_000)?;
    assert_eq!(lines.text, "granite ferry\nsecond line");
    Ok(())
}

#[test]
fn a_content_is_converted_once_across_files_of_a_kind() -> Tested {
    let fake = converted();
    let kit = kit(&fake)?;
    kit.tree.put("one.aa", "the same note");
    kit.tree.put("two.aa", "the same note");
    let report = kit.sync()?;
    assert_eq!((report.added, report.passages, report.failures), (2, 1, 0));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    let first = calls.first().ok_or("a converter call")?;
    assert!(["one.aa", "two.aa"].contains(&first.as_str()));
    assert_eq!(kit.search("note", 4_000)?.hits.len(), 1);
    assert_eq!(kit.collection.snapshot().manifest().documents, 2);
    Ok(())
}

#[test]
fn a_converter_that_fails_leaves_a_failed_row_tried_again_only_when_the_file_changes() -> Tested {
    let fake = converted();
    let kit = kit(&fake)?;
    kit.tree.put("bad.aa", "granite broken");
    kit.tree.put("good.txt", "granite good");
    fake.behaving(Trouble::Fails("this file was refused".to_owned()));
    let report = kit.sync()?;
    assert_eq!(report.failed, [Skipped { path: "bad.aa".to_owned(), reason: "this file was refused".to_owned() }]);
    assert_eq!((report.failed.len(), report.failures, report.added), (1, 1, 1));
    assert_eq!(fake.calls(), ["bad.aa"]);
    let again = kit.sync()?;
    assert_eq!((again.failed, again.failures, again.unchanged), (report.failed, 1, 1));
    assert_eq!(fake.calls(), ["bad.aa"]);
    fake.behaving(Trouble::None);
    kit.tree.put("bad.aa", "granite repaired");
    let repaired = kit.sync()?;
    assert_eq!((repaired.added, repaired.failures), (1, 0));
    assert_eq!(kit.found("repaired")?, ["kit/bad.aa:1-1"]);
    Ok(())
}

#[test]
fn a_converter_that_hangs_dies_answers_garbage_or_a_gigabyte_ends_the_worker_twice() -> Tested {
    for trouble in [Trouble::Hangs, Trouble::Dies, Trouble::Garbage, Trouble::Gigabyte] {
        let fake = converted();
        let kit = kit(&fake)?;
        kit.tree.put("bad.aa", "granite broken");
        fake.behaving(trouble.clone());
        let report = kit.sync()?;
        assert_eq!(report.failures, 1, "{trouble:?}");
        let failed = report.failed.first().ok_or("a failed row")?;
        assert_eq!(failed.path, "bad.aa");
        let wanted = match trouble {
            Trouble::Hangs => "the convert worker did not answer within 30 s: it is ended",
            Trouble::Dies => "the convert worker ended without an answer: run it by hand to see why",
            Trouble::Garbage => "a message arrived damaged: the bytes end early or hold a value out of range",
            Trouble::Gigabyte
            | Trouble::None
            | Trouble::Missing
            | Trouble::Fails(_)
            | Trouble::EndsOnce
            | Trouble::Overtaken(_) => "a message larger than 256 MiB was announced",
        };
        assert_eq!(failed.reason, wanted, "{trouble:?}");
        assert_eq!(fake.calls(), ["bad.aa", "bad.aa"], "{trouble:?}");
        let again = kit.sync()?;
        assert_eq!((again.failed, again.failures, again.unchanged), (report.failed, 1, 0));
        assert_eq!(fake.calls().len(), 2, "{trouble:?}");
    }
    Ok(())
}

#[test]
fn a_file_that_ends_the_worker_once_is_converted_on_the_retry() -> Tested {
    let fake = converted();
    let kit = kit(&fake)?;
    kit.tree.put("once.aa", "granite once");
    fake.behaving(Trouble::EndsOnce);
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (1, 0));
    assert_eq!(fake.calls(), ["once.aa", "once.aa"]);
    assert_eq!(kit.found("once")?, ["kit/once.aa:1-1"]);
    Ok(())
}

#[test]
fn a_new_converter_version_derives_again_only_the_kind_it_changed_while_searches_answer() -> Tested {
    let fake = converted();
    let kit = Arc::new(kit(&fake)?);
    kit.tree.put("a.aa", "granite alpha");
    kit.tree.put("b.bb", "granite beta");
    assert_eq!(kit.sync()?.added, 2);
    assert_eq!(fake.calls().len(), 2);
    change(&fake, "aa", 2);
    fake.hold();
    let before = fake.calls().len();
    let running = Arc::clone(&kit);
    let synced = std::thread::scope(|scope| {
        let sync = scope.spawn(|| running.sync());
        until(|| entered(&fake));
        let answered = kit.search("granite", 4_000)?;
        assert_eq!(answered.hits.len(), 2);
        fake.release();
        sync.join().map_err(|_panicked| "the sync panicked")??;
        Ok::<_, Box<dyn std::error::Error>>(())
    });
    synced?;
    let calls = fake.calls();
    assert_eq!(calls.get(before..).unwrap_or_default(), ["a.aa"]);
    assert_eq!(kit.found("granite")?.len(), 2);
    let segments = kit.collection.snapshot().manifest().segments.clone();
    let alpha = segments
        .iter()
        .any(|segment| segment.converts.iter().any(|conversion| conversion.name == "alpha" && conversion.version == 2));
    assert!(alpha);
    Ok(())
}

#[test]
fn a_converter_version_of_one_kind_does_not_reconvert_an_unchanged_file() -> Tested {
    let fake = converted();
    let kit = kit(&fake)?;
    kit.tree.put("a.aa", "granite alpha");
    kit.tree.put("b.bb", "granite beta");
    kit.sync()?;
    change(&fake, "aa", 2);
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.failures), (0, 0, 0, 0));
    let mut calls = fake.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls.remove(2), "a.aa");
    calls.sort();
    assert_eq!(calls, ["a.aa", "b.bb"]);
    Ok(())
}

#[test]
fn every_file_of_a_content_that_cannot_be_converted_is_named_as_failed() -> Tested {
    let fake = converted();
    let kit = kit(&fake)?;
    kit.tree.put("one.aa", "the same broken note");
    kit.tree.put("two.aa", "the same broken note");
    fake.behaving(Trouble::Fails("this file was refused".to_owned()));
    let report = kit.sync()?;
    let named = |path: &str| Skipped { path: path.to_owned(), reason: "this file was refused".to_owned() };
    assert_eq!((report.failed, report.failures, report.added), (vec![named("one.aa"), named("two.aa")], 2, 0));
    assert_eq!(fake.calls().len(), 1);
    let again = kit.sync()?;
    assert_eq!((again.failed, again.added, fake.calls().len()), (vec![named("one.aa"), named("two.aa")], 0, 1));
    Ok(())
}

#[test]
fn a_content_shared_by_two_files_has_one_live_copy_after_its_converter_changed() -> Tested {
    let fake = converted();
    let kit = kit(&fake)?;
    kit.tree.put("one.aa", "the same note");
    kit.tree.put("two.aa", "the same note");
    assert_eq!(kit.sync()?.added, 2);
    change(&fake, "aa", 2);
    kit.sync()?;
    let snapshot = kit.collection.snapshot();
    let live: u32 = snapshot.parts().iter().map(|part| part.opened.rows.count() - part.dead.count()).sum();
    assert_eq!((live, snapshot.manifest().documents, fake.calls().len()), (1, 2, 2));
    assert_eq!(kit.search("note", 4_000)?.hits.len(), 1);
    Ok(())
}

#[test]
fn a_file_sharing_a_content_that_is_still_being_converted_waits_and_is_added_with_it() -> Tested {
    let fake = converted();
    let kit = kit(&fake)?;
    kit.tree.put("one.aa", "the same note");
    kit.tree.put("two.aa", "the same note");
    fake.hold();
    let rounds = AtomicU64::new(0);
    let hear = |heard: Heard| {
        let Heard::Stages(stages) = heard else { return };
        if stages.iter().any(|stage| stage.name == "read" && stage.tally.units == 2) {
            rounds.fetch_add(1, Ordering::SeqCst);
        }
    };
    let plan = Plan { converter: kit.converter.clone(), ..plan(3, Duration::from_millis(1)) };
    let source: Arc<dyn Source> = Arc::<Tree>::clone(&kit.tree);
    let ended = std::thread::scope(|scope| {
        let running = scope.spawn(|| watched(&kit.pool, &kit.collection, source, plan, &hear));
        until(|| rounds.load(Ordering::SeqCst) >= 3);
        let midway = kit.collection.snapshot().manifest().documents;
        fake.release();
        running.join().map(|report| (midway, report))
    });
    let (midway, report) = ended.map_err(|_panicked| "the sync panicked")?;
    let report = report?;
    assert_eq!((midway, report.added, report.passages), (0, 2, 1));
    assert_eq!(kit.collection.snapshot().manifest().documents, 2);
    Ok(())
}
