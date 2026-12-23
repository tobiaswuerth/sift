use std::sync::Arc;
use std::time::Duration;

use sift_convert::Allotment;
use sift_store::catalog::{Exhausted, State, Trial};
use sift_store::manifest::Conversion;
use sift_testkit::converter::{ConverterFake, Trouble, allot, change, nest};
use sift_testkit::kit::Kit;

use crate::nested::{Tested, inner, outer, rig, skipped};

const MEMORY: u64 = 64 << 20;
const PATIENCE: Duration = Duration::from_secs(30);
const USUAL: Allotment = Allotment { memory: MEMORY, patience: PATIENCE };
const ENDED: &str = "the convert worker ended without an answer: run it by hand to see why";
const LATE: &str = "the convert worker did not answer within 30 s: it is ended";

fn failing(trouble: Trouble) -> Result<(Arc<ConverterFake>, Kit), Box<dyn std::error::Error>> {
    let (fake, kit) = rig()?;
    allot(&fake, USUAL);
    fake.behaving(trouble);
    kit.tree.put("bad.aa", "granite harbor");
    assert_eq!((kit.sync()?.failures, kit.found("granite")?.len()), (1, 0));
    fake.behaving(Trouble::None);
    Ok((fake, kit))
}

fn assert_left(fake: &ConverterFake, kit: &Kit, reason: &str) -> Tested {
    let before = fake.calls();
    let report = kit.sync()?;
    assert_eq!((report.failed, report.added), (vec![skipped("bad.aa", reason)], 0));
    assert_eq!(fake.calls(), before);
    Ok(())
}

fn assert_read(kit: &Kit) -> Tested {
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (1, 0));
    assert_eq!(kit.found("granite")?, ["kit/bad.aa:1-1"]);
    Ok(())
}

#[test]
fn a_file_that_ended_the_worker_is_read_once_the_memory_cap_is_raised_without_a_touch() -> Tested {
    let (fake, kit) = failing(Trouble::Dies)?;
    assert_left(&fake, &kit, ENDED)?;
    allot(&fake, Allotment { memory: MEMORY - 1, patience: PATIENCE * 2 });
    assert_left(&fake, &kit, ENDED)?;
    allot(&fake, Allotment { memory: MEMORY + 1, ..USUAL });
    assert_read(&kit)
}

#[test]
fn a_file_that_took_too_long_is_read_once_the_patience_is_raised_without_a_touch() -> Tested {
    let (fake, kit) = failing(Trouble::Hangs)?;
    assert_left(&fake, &kit, LATE)?;
    allot(&fake, Allotment { memory: MEMORY * 2, patience: PATIENCE.saturating_sub(Duration::from_millis(1)) });
    assert_left(&fake, &kit, LATE)?;
    allot(&fake, Allotment { patience: PATIENCE + Duration::from_millis(1), ..USUAL });
    assert_read(&kit)
}

#[test]
fn a_file_that_fails_under_the_raised_cap_too_waits_for_the_next_raise() -> Tested {
    let (fake, kit) = failing(Trouble::Dies)?;
    fake.behaving(Trouble::Dies);
    allot(&fake, Allotment { memory: MEMORY * 2, ..USUAL });
    assert_eq!((kit.sync()?.failures, fake.calls().len()), (1, 4));
    fake.behaving(Trouble::None);
    assert_left(&fake, &kit, ENDED)?;
    allot(&fake, Allotment { memory: MEMORY * 3, ..USUAL });
    assert_read(&kit)
}

#[test]
fn a_file_refused_for_its_content_is_not_converted_again_when_the_limits_rise() -> Tested {
    let (fake, kit) = failing(Trouble::Fails("this file was refused".to_owned()))?;
    allot(&fake, Allotment { memory: MEMORY * 2, patience: PATIENCE * 2 });
    assert_left(&fake, &kit, "this file was refused")
}

#[test]
fn a_file_refused_by_one_version_of_its_converter_is_read_by_the_next() -> Tested {
    let (fake, kit) = failing(Trouble::Fails("this file was refused".to_owned()))?;
    assert_left(&fake, &kit, "this file was refused")?;
    change(&fake, "aa", 2);
    assert_read(&kit)
}

#[test]
fn a_file_whose_name_now_belongs_to_another_converter_is_read_by_it() -> Tested {
    let (fake, kit) = failing(Trouble::Fails("this file was refused".to_owned()))?;
    fake.supporting("aa", "beta", 1);
    assert_read(&kit)
}

#[test]
fn a_file_no_converter_could_be_started_for_is_tried_by_every_sync() -> Tested {
    let (fake, kit) = failing(Trouble::Missing)?;
    fake.behaving(Trouble::Missing);
    let report = kit.sync()?;
    assert_eq!(report.failed, [skipped("bad.aa", "the convert worker could not be reached")]);
    assert_eq!(fake.calls().len(), 4);
    fake.behaving(Trouble::None);
    assert_read(&kit)
}

#[test]
fn every_file_of_a_content_that_failed_at_a_limit_is_read_once_it_is_raised() -> Tested {
    let (fake, kit) = rig()?;
    allot(&fake, USUAL);
    fake.behaving(Trouble::Dies);
    kit.tree.put("one.aa", "the same note");
    kit.tree.put("two.aa", "the same note");
    assert_eq!(kit.sync()?.failed, [skipped("one.aa", ENDED), skipped("two.aa", ENDED)]);
    fake.behaving(Trouble::None);
    allot(&fake, Allotment { memory: MEMORY * 2, ..USUAL });
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures, fake.calls().len()), (2, 0, 3));
    Ok(())
}

#[test]
fn what_a_file_holds_is_read_once_the_cap_it_failed_at_is_raised() -> Tested {
    let (fake, kit) = rig()?;
    nest(&fake, "pack.aa", vec![outer("granite outer"), inner("a", "basalt inner")]);
    kit.tree.put("pack.aa", "the bytes of the pack");
    allot(&fake, USUAL);
    fake.behaving(Trouble::Dies);
    assert_eq!(kit.sync()?.failed, [skipped("pack.aa", ENDED)]);
    fake.behaving(Trouble::None);
    allot(&fake, Allotment { memory: MEMORY * 2, ..USUAL });
    assert_eq!(kit.sync()?.failures, 0);
    assert_eq!(kit.found("basalt")?, ["kit/pack.aa#a:1-1"]);
    Ok(())
}

#[test]
fn a_failed_row_says_which_converter_and_which_limit_it_failed_under() -> Tested {
    let converter = Conversion { name: "alpha".to_owned(), version: 1 };
    let cases = [
        (Trouble::Dies, Some(Exhausted::Memory { bytes: MEMORY })),
        (Trouble::Hangs, Some(Exhausted::Patience { millis: 30_000 })),
        (Trouble::Fails("this file was refused".to_owned()), None),
    ];
    for (trouble, exhausted) in cases {
        let (_, kit) = failing(trouble.clone())?;
        let entry = kit.collection.snapshot().catalog().get(kit.collection.working(), "bad.aa")?.ok_or("a row")?;
        let State::Failed { trial, .. } = entry.state else { return Err("a failed row".into()) };
        assert_eq!(trial, Some(Trial { converter: converter.clone(), exhausted }), "{trouble:?}");
    }
    Ok(())
}
