use std::sync::Arc;
use std::time::Duration;

use sift_convert::{Allotment, ConvertFault, MOST_LEFT_OUT};
use sift_store::catalog::State;
use sift_testkit::converter::{ConverterFake, allot, change, nest, pass, stop_on, tell_last, turn_after};
use sift_testkit::kit::Kit;

use crate::nested::{Tested, inner, outer, rig, skipped};
use crate::turns::state_of;

const BYTES: &str = "the bytes of the pack";
const TOO_MANY: &str = "holds more files than are read at once: unpack it";
const UNREACHED: &str = "the convert worker could not be reached";

fn late_teller(fault: &ConvertFault) -> Tested<(Arc<ConverterFake>, Kit)> {
    let (fake, kit) = rig()?;
    tell_last(&fake);
    hold(&fake, &kit, "pack.aa");
    stop_on(&fake, "two", fault.clone());
    Ok((fake, kit))
}

fn hold(fake: &ConverterFake, kit: &Kit, path: &str) {
    nest(fake, path, vec![outer("granite outer"), inner("one.md", "basalt first"), inner("two", "quartz second")]);
    kit.tree.put(path, BYTES);
}

fn documents(kit: &Kit) -> u64 {
    kit.collection.snapshot().manifest().documents
}

#[test]
fn an_archive_cut_off_before_its_own_text_holds_the_files_read_and_no_text_of_its_own() -> Tested {
    for files_a_turn in 1..=3 {
        let (fake, kit) = late_teller(&ConvertFault::Refused(TOO_MANY.to_owned()))?;
        turn_after(&fake, files_a_turn);
        let first = kit.sync()?;
        assert_eq!((first.added, first.failed), (1, vec![skipped("pack.aa", TOO_MANY)]), "{files_a_turn}");
        assert_eq!((documents(&kit), kit.found("granite")?.len()), (1, 0), "{files_a_turn}");
        assert_eq!(kit.found("basalt")?, ["kit/pack.aa#one.md:1-1"], "{files_a_turn}");
        assert!(matches!(state_of(&kit, "pack.aa")?, State::Entered { content: None, .. }), "{files_a_turn}");
        let calls = fake.calls().len();
        let again = kit.sync()?;
        assert_eq!((again.unchanged, again.failed), (1, vec![skipped("pack.aa", TOO_MANY)]), "{files_a_turn}");
        assert_eq!((again.added, again.removed, fake.calls().len()), (0, 0, calls), "{files_a_turn}");
    }
    Ok(())
}

#[test]
fn an_equal_archive_that_is_read_whole_has_its_own_text_beside_one_that_was_cut_off() -> Tested {
    for (cut, whole) in [("a.aa", "b.aa"), ("b.aa", "a.aa")] {
        let (fake, kit) = late_teller(&ConvertFault::Refused(TOO_MANY.to_owned()))?;
        kit.tree.remove("pack.aa");
        hold(&fake, &kit, cut);
        kit.sync()?;
        pass(&fake, "two");
        hold(&fake, &kit, whole);
        let report = kit.sync()?;
        assert_eq!((report.added, report.unchanged, documents(&kit)), (3, 1, 4), "{cut}");
        assert_eq!(kit.found("granite")?, [format!("kit/{whole}:1-1")]);
        kit.tree.touch(cut);
        let mended = kit.sync()?;
        assert_eq!((mended.added, mended.failures, documents(&kit)), (2, 0, 6), "{cut}");
    }
    Ok(())
}

#[test]
fn an_archive_cut_off_at_a_limit_gets_its_own_text_once_the_limit_is_raised_without_a_touch() -> Tested {
    let (fake, mut kit) = rig()?;
    tell_last(&fake);
    let names: Vec<String> = (0..=MOST_LEFT_OUT).map(|number| format!("{number}.md")).collect();
    let holds = names.iter().map(|name| inner(name, &format!("marl {name}")));
    nest(
        &fake,
        "pack.aa",
        [outer("granite outer"), inner("first.md", "basalt first")].into_iter().chain(holds).collect(),
    );
    kit.tree.put("pack.aa", BYTES);
    for name in &names {
        stop_on(&fake, name, ConvertFault::Ended("the convert worker ended".to_owned()));
    }
    let low = Allotment { memory: 1 << 20, patience: Duration::from_secs(30) };
    allot(&fake, low);
    kit.sync()?;
    assert_eq!((documents(&kit), kit.found("granite")?.len()), (1, 0));
    let calls = fake.calls().len();
    kit.sync()?;
    assert_eq!(fake.calls().len(), calls);
    for name in &names {
        pass(&fake, name);
    }
    allot(&fake, Allotment { memory: 2 << 20, ..low });
    let raised = kit.sync()?;
    assert_eq!((raised.failures, documents(&kit)), (0, 11));
    assert_eq!(kit.found("granite")?, ["kit/pack.aa:1-1"]);
    kit.converter = None;
    assert_eq!(kit.sync()?.unchanged, 0);
    Ok(())
}

#[test]
fn an_archive_cut_off_under_one_version_of_its_converter_is_read_by_the_next() -> Tested {
    let (fake, kit) = late_teller(&ConvertFault::Refused(TOO_MANY.to_owned()))?;
    kit.sync()?;
    pass(&fake, "two");
    change(&fake, "aa", 2);
    let report = kit.sync()?;
    assert_eq!((report.failures, documents(&kit)), (0, 3));
    assert_eq!(kit.found("granite")?, ["kit/pack.aa:1-1"]);
    Ok(())
}

#[test]
fn a_changed_archive_whose_worker_is_lost_midway_keeps_its_earlier_text_until_it_is_read_whole() -> Tested {
    let (fake, kit) = rig()?;
    tell_last(&fake);
    hold(&fake, &kit, "pack.aa");
    kit.sync()?;
    nest(&fake, "pack.aa", vec![outer("tuff outer"), inner("one.md", "slate first"), inner("two", "marl second")]);
    kit.tree.put("pack.aa", "other bytes of the pack");
    stop_on(&fake, "two", ConvertFault::Unreachable(UNREACHED.to_owned()));
    for changed in [1, 0] {
        let report = kit.sync()?;
        assert_eq!((report.changed, report.removed), (changed, 0));
        assert_eq!((report.failed, documents(&kit)), (vec![skipped("pack.aa", UNREACHED)], 3));
        assert_eq!(kit.found("granite")?, ["kit/pack.aa:1-1"]);
        assert_eq!(kit.found("slate")?, ["kit/pack.aa#one.md:1-1"]);
        assert_eq!(kit.found("quartz")?, ["kit/pack.aa#two:1-1"]);
        assert_eq!((kit.found("tuff")?.len(), kit.found("marl")?.len()), (0, 0));
    }
    pass(&fake, "two");
    let report = kit.sync()?;
    assert_eq!((report.changed, report.failures, documents(&kit)), (2, 0, 3));
    assert_eq!((kit.found("tuff")?.len(), kit.found("marl")?.len(), kit.found("granite quartz")?.len()), (1, 1, 0));
    Ok(())
}

#[test]
fn a_new_archive_whose_worker_is_lost_midway_is_read_again_by_the_next_sync() -> Tested {
    let (fake, kit) = late_teller(&ConvertFault::Unreachable(UNREACHED.to_owned()))?;
    let first = kit.sync()?;
    assert_eq!((first.added, first.failed), (1, vec![skipped("pack.aa", UNREACHED)]));
    assert_eq!((documents(&kit), kit.found("granite")?.len(), kit.found("basalt")?.len()), (1, 0, 1));
    pass(&fake, "two");
    let next = kit.sync()?;
    assert_eq!((next.added, next.unchanged, next.failures, documents(&kit)), (2, 1, 0, 3));
    assert_eq!(kit.found("granite")?, ["kit/pack.aa:1-1"]);
    Ok(())
}

#[test]
fn a_changed_archive_that_is_cut_off_for_good_loses_the_text_it_had_and_says_so() -> Tested {
    let (fake, kit) = rig()?;
    tell_last(&fake);
    hold(&fake, &kit, "pack.aa");
    kit.sync()?;
    kit.tree.put("pack.aa", "other bytes of the pack");
    stop_on(&fake, "two", ConvertFault::Refused(TOO_MANY.to_owned()));
    let report = kit.sync()?;
    assert_eq!((report.removed, report.unchanged, report.failures), (2, 1, 1));
    assert_eq!((documents(&kit), kit.found("granite quartz")?.len()), (1, 0));
    assert_eq!(kit.found("basalt")?, ["kit/pack.aa#one.md:1-1"]);
    Ok(())
}
