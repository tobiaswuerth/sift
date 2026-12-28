use std::sync::Arc;
use std::time::Duration;

use sift_convert::{Allotment, ConvertFault, Converter, ConverterKind, TurnEnd, Unfolding};
use sift_proto::converting::Sent;
use sift_proto::inside::InnerPlace;
use sift_store::catalog::State;
use sift_sync::report::Skipped;
use sift_testkit::clock::until;
use sift_testkit::converter::{ConverterFake, Trouble, nest, pass, stop_on};
use sift_testkit::kit::{Kit, synced_in_order};
use sift_testkit::tree::Tree;

use crate::nested::{Tested, inner, outer, pack, rig, skipped};
use crate::turns::state_of;

const STAYS: &str = "; what an earlier sync read of it is still found";
const UNREACHED: &str = "the convert worker could not be reached";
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
fn the_documents_of_a_changed_archive_stay_found_while_no_converter_takes_it() -> Tested {
    let reasons = [UNREACHED, "the convert worker ended on another file"];
    for (trouble, reason) in [Trouble::Missing, Trouble::Overtaken(usize::MAX)].into_iter().zip(reasons) {
        let (fake, kit) = rig()?;
        pack(&fake, &kit, vec![outer("granite outer"), inner("note.md", "basalt note"), inner("two", "quartz two")]);
        kit.sync()?;
        kit.tree.touch("pack.aa");
        fake.behaving(trouble);
        for _ in 0..2 {
            let report = kit.sync()?;
            let told = skipped("pack.aa", &format!("{reason}{STAYS}"));
            assert_eq!((report.removed, report.changed, report.failed), (0, 0, vec![told]));
            assert_eq!(kit.found("granite")?, ["kit/pack.aa:1-1"]);
            assert_eq!(kit.found("basalt")?, ["kit/pack.aa#note.md:1-1"]);
            assert_eq!(kit.found("quartz")?, ["kit/pack.aa#two:1-1"]);
            assert_eq!(kit.collection.snapshot().manifest().documents, 3);
        }
        fake.behaving(Trouble::None);
        nest(&fake, "pack.aa", vec![outer("granite outer"), inner("note.md", "slate note")]);
        let report = kit.sync()?;
        assert_eq!((report.changed, report.removed, report.failures), (1, 1, 0));
        assert_eq!((kit.found("slate")?.len(), kit.found("basalt quartz")?.len()), (1, 0));
    }
    Ok(())
}

struct OwnTextLast {
    fake: Arc<ConverterFake>,
}

impl Converter for OwnTextLast {
    fn kind(&self, name: &str) -> Option<ConverterKind> {
        self.fake.kind(name)
    }

    fn allotment(&self) -> Allotment {
        self.fake.allotment()
    }

    fn convert(&self, _: &str, _: &Sent, unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
        let place = InnerPlace::default().inner(1);
        if place.done_by(&unfolding.terms().after) {
            return Err(ConvertFault::Unreachable(UNREACHED.to_owned()));
        }
        unfolding.enters("note.md".to_owned(), place);
        Err(unfolding.stopped(ConvertFault::Ended("the convert worker ended".to_owned())))
    }
}

#[test]
fn a_changed_archive_that_is_cut_off_before_its_own_text_keeps_all_that_was_read() -> Tested {
    let (fake, mut kit) = rig()?;
    pack(&fake, &kit, vec![outer("granite outer"), inner("note.md", "basalt note")]);
    kit.sync()?;
    kit.tree.touch("pack.aa");
    kit.converter = Some(Arc::new(OwnTextLast { fake }));
    let report = kit.sync()?;
    let left_out = skipped("pack.aa#note.md", "the convert worker ended");
    assert_eq!(report.failed, [skipped("pack.aa", &format!("{UNREACHED}{STAYS}")), left_out]);
    assert_eq!((report.removed, kit.found("granite")?.len(), kit.found("basalt")?.len()), (0, 1, 1));
    Ok(())
}

#[test]
fn two_equal_files_that_no_converter_takes_keep_what_was_read_of_them() -> Tested {
    let (fake, kit) = rig()?;
    for path in ["one.aa", "two.aa"] {
        kit.tree.put(path, &format!("granite {path}"));
    }
    kit.sync()?;
    for path in ["one.aa", "two.aa", "new.aa"] {
        kit.tree.put(path, "basalt");
    }
    let unreached = ConvertFault::Unreachable(UNREACHED.to_owned());
    let paths = ["new.aa", "one.aa", "two.aa"];
    for path in paths {
        stop_on(&fake, path, unreached.clone());
    }
    let report = kit.sync()?;
    let stays = format!("{unreached}{STAYS}");
    let told = [skipped("new.aa", &unreached.to_string()), skipped("one.aa", &stays), skipped("two.aa", &stays)];
    assert_eq!((report.removed, report.failed), (0, told.to_vec()));
    assert_eq!(kit.found("granite")?.len(), 2);
    for path in paths {
        pass(&fake, path);
    }
    let next = kit.sync()?;
    assert_eq!((next.added, next.changed, next.failures), (1, 2, 0));
    assert_eq!((kit.found("granite")?.len(), kit.collection.snapshot().manifest().documents), (0, 3));
    assert_eq!(kit.found("basalt")?, ["kit/new.aa:1-1"]);
    Ok(())
}

#[test]
fn of_two_equal_archives_the_one_that_is_late_costs_the_other_nothing() -> Tested {
    let late = ConvertFault::Late(Duration::from_secs(30));
    for (stopped, read) in [("one.aa", "two.aa"), ("two.aa", "one.aa")] {
        let (fake, kit) = rig()?;
        for path in ["one.aa", "two.aa"] {
            nest(&fake, path, vec![outer("granite outer"), inner("note.md", "basalt note")]);
            kit.tree.put(path, "the same bytes");
        }
        stop_on(&fake, stopped, late.clone());
        let mut calls = Vec::new();
        for _ in 0..2 {
            let source: Arc<Tree> = Arc::clone(&kit.tree);
            let report = synced_in_order(&kit, source)?;
            assert_eq!(report.failed, [skipped(stopped, &late.to_string())]);
            assert_eq!(kit.found("granite")?, [format!("kit/{read}:1-1")]);
            assert_eq!(kit.found("basalt")?, [format!("kit/{read}#note.md:1-1")]);
            assert!(matches!(state_of(&kit, read)?, State::Unfolded { size, .. } if size < u64::MAX));
            calls.push(fake.calls().len());
        }
        assert_eq!(calls, [3, 3]);
    }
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
