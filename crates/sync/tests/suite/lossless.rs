use std::sync::Arc;
use std::time::Duration;

use sift_sync::report::Skipped;
use sift_testkit::clock::until;
use sift_testkit::converter::nest;
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

use crate::nested::{Tested, inner, outer, pack, rig, skipped};

const DENIED: &str = "pack.aa: access is denied; what an earlier sync read of it is still found";

pub(crate) fn lines(texts: &[&str]) -> String {
    let row = |text: &&str| format!("{{\"text\": \"{text}\"}}");
    texts.iter().map(row).chain([String::new()]).collect::<Vec<String>>().join("\n")
}

fn segments(kit: &Kit) -> Vec<u64> {
    kit.collection.snapshot().parts().iter().map(|part| part.opened.id).collect()
}

#[test]
fn a_text_that_moved_to_another_file_is_found_though_segments_are_merged_before_it_is_published() -> Tested {
    let (fake, kit) = rig()?;
    let stay = lines(&["ferry five", "cargo six", "harbour seven", "anchor eight"]);
    let moved = ["granite one", "basalt two", "quartz three", "slate four"];
    kit.tree.put("log.jsonl", &lines(&moved));
    kit.sync()?;
    kit.tree.put("stay.jsonl", &stay);
    kit.sync()?;
    let kept = segments(&kit);
    let emptied = ["m1.jsonl", "m2.jsonl", "m3.jsonl"];
    for file in emptied {
        kit.tree.put(file, &lines(&moved.map(|text| format!("{file} {text}")).each_ref().map(String::as_str)));
    }
    kit.sync()?;
    let merged: Vec<u64> = segments(&kit).into_iter().filter(|id| !kept.contains(id)).collect();
    assert_eq!((kept.len(), merged.len()), (2, 3));
    for file in emptied.into_iter().chain(["log.jsonl"]) {
        kit.tree.put(file, &stay);
    }
    kit.tree.put("early.jsonl", &lines(&[moved.as_slice(), &["marl nine"]].concat()));
    nest(&fake, "zz.aa", vec![outer("tuff")]);
    kit.tree.put("zz.aa", "the bytes of the last");
    fake.hold();
    let report = std::thread::scope(|scope| {
        let sync = scope.spawn(|| kit.synced(Duration::from_micros(100)));
        until(|| segments(&kit).iter().all(|id| !merged.contains(id)));
        fake.release();
        sync.join().map_err(|_panicked| "the sync panicked")
    })??;
    assert_eq!((report.failures, report.changed), (0, 16));
    for (line, word) in (1..).zip(["granite", "basalt", "quartz", "slate"]) {
        assert_eq!(kit.found(word)?, [format!("kit/early.jsonl#{line}:1-1")]);
    }
    assert_eq!(kit.found("marl")?, ["kit/early.jsonl#5:1-1"]);
    Ok(())
}

#[test]
fn the_documents_of_an_archive_that_cannot_be_opened_stay_found_and_none_is_reported_removed() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, vec![outer("granite outer"), inner("note.md", "basalt note"), inner("two", "quartz two")]);
    kit.sync()?;
    kit.tree.touch("pack.aa");
    kit.tree.refuse(&["pack.aa"]);
    let report = kit.sync()?;
    let told: Vec<Skipped> = vec![skipped("pack.aa", DENIED)];
    assert_eq!((report.removed, report.failed), (0, told));
    assert_eq!(kit.found("granite")?, ["kit/pack.aa:1-1"]);
    assert_eq!(kit.found("basalt")?, ["kit/pack.aa#note.md:1-1"]);
    assert_eq!(kit.found("quartz")?, ["kit/pack.aa#two:1-1"]);
    assert_eq!(kit.collection.snapshot().manifest().documents, 3);
    Ok(())
}

#[test]
fn a_file_restored_with_its_old_time_after_a_sync_was_killed_at_any_write_is_read_again() -> Tested {
    let first = lines(&["granite one", "basalt two", "quartz three", "slate four"]);
    let mut crash = 0;
    loop {
        let kit = Kit::new()?;
        kit.tree.put("rows.jsonl", &first);
        kit.sync()?;
        kit.tree.put("rows.jsonl", &lines(&["ferry five", "cargo six", "harbour seven"]));
        kit.files.faults.crash_at(kit.files.faults.changes().saturating_add(crash));
        let ended = kit.synced(Duration::ZERO);
        let restored = Arc::new(Tree::default());
        restored.put("rows.jsonl", &first);
        let after = Kit::over(Arc::new(kit.files.faults.restarted()), restored, Arc::clone(&kit.clock))?;
        after.sync()?;
        for (line, word) in (1..).zip(["granite", "basalt", "quartz", "slate"]) {
            assert_eq!(after.found(word)?, [format!("kit/rows.jsonl#{line}:1-1")], "{word}, killed at write {crash}");
        }
        assert_eq!(after.found("ferry cargo harbour")?, Vec::<String>::new(), "killed at write {crash}");
        if ended.is_ok() {
            break;
        }
        crash = crash.saturating_add(1);
    }
    assert_ne!(crash, 0, "no write was refused");
    Ok(())
}
