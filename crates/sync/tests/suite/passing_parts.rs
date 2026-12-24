use sift_convert::ConvertFault;
use sift_proto::readout::{Body, Readout};
use sift_testkit::converter::{nest, stop_on};
use sift_testkit::kit::Kit;

use crate::nested::{Tested, inner, outer, pack, refused, rig, skipped};

const NO_LIBRARY: &str = "cannot be read without its library";
const HALF_WRITTEN: &str = "ends before its last byte";

fn unread(name: &str) -> Readout {
    Readout { body: Body::Unread(NO_LIBRARY.to_owned()), ..inner(name, "") }
}

fn three() -> Vec<Readout> {
    vec![outer("granite outer"), inner("a", "basalt first"), inner("b", "quartz second"), inner("c", "marble third")]
}

fn found(kit: &Kit, words: &[&str]) -> Tested<Vec<usize>> {
    words.iter().map(|word| Ok(kit.found(word)?.len())).collect()
}

#[test]
fn a_file_inside_another_that_cannot_be_read_just_now_is_left_out_alone_and_tried_by_every_sync() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, vec![outer("granite outer"), unread("a"), inner("b", "quartz second")]);
    for calls in 1..=2 {
        let report = kit.sync()?;
        assert_eq!(report.failed.first(), Some(&skipped("pack.aa#a", NO_LIBRARY)));
        assert_eq!((report.failures, fake.calls().len()), (1, calls));
        assert_eq!(found(&kit, &["granite", "basalt", "quartz"])?, [1, 0, 1]);
    }
    nest(&fake, "pack.aa", three());
    assert_eq!((kit.sync()?.failures, fake.calls().len()), (0, 3));
    assert_eq!(found(&kit, &["granite", "basalt", "quartz", "marble"])?, [1, 1, 1, 1]);
    assert_eq!((kit.sync()?.failures, fake.calls().len()), (0, 3));
    Ok(())
}

#[test]
fn a_file_inside_another_that_was_read_before_stays_while_it_cannot_be_read() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, three());
    kit.sync()?;
    nest(&fake, "pack.aa", vec![outer("granite outer"), unread("a"), inner("b", "slate second")]);
    kit.tree.put("pack.aa", "other bytes of the pack");
    let report = kit.sync()?;
    assert_eq!((report.failures, report.failed.first()), (1, Some(&skipped("pack.aa#a", NO_LIBRARY))));
    assert_eq!(found(&kit, &["granite", "basalt", "quartz", "slate", "marble"])?, [1, 1, 0, 1, 0]);
    Ok(())
}

#[test]
fn what_a_file_refused_before_it_was_found_changed_is_not_believed() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, three());
    kit.sync()?;
    nest(&fake, "pack.aa", vec![outer("granite outer"), refused("a", HALF_WRITTEN), inner("b", "slate second")]);
    stop_on(&fake, "b", ConvertFault::Changed("changed while it was read: sync again".to_owned()));
    kit.tree.put("pack.aa", "other bytes, half written");
    assert_eq!(kit.sync()?.failures, 2);
    assert_eq!(found(&kit, &["granite", "basalt", "quartz", "marble"])?, [1, 1, 1, 1]);
    Ok(())
}

#[test]
fn a_file_inside_a_changed_one_that_ends_the_worker_does_not_keep_what_was_read_before() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, three());
    kit.sync()?;
    stop_on(&fake, "b", ConvertFault::Ended("the convert worker ended".to_owned()));
    kit.tree.put("pack.aa", "other bytes of the pack");
    let report = kit.sync()?;
    assert_eq!(report.failed, [skipped("pack.aa#b", "the convert worker ended")]);
    assert_eq!(found(&kit, &["granite", "basalt", "quartz", "marble"])?, [1, 1, 0, 1]);
    Ok(())
}

#[test]
fn what_was_left_out_of_a_file_stays_told_while_it_is_unchanged_also_for_a_kind_that_holds_no_others() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, vec![outer("granite outer"), refused("a", HALF_WRITTEN), inner("b", "quartz second")]);
    let first = kit.sync()?;
    for kinds in 0..2 {
        let again = kit.sync()?;
        assert_eq!((again.failures, again.removed, again.unchanged), (1, 0, 2), "{kinds}");
        assert!(again.failed.iter().all(|told| told.reason.contains(HALF_WRITTEN)), "{:?}", again.failed);
        fake.supporting("aa", "alpha", 1);
    }
    assert_eq!((first.failures, found(&kit, &["granite", "quartz"])?), (1, vec![1, 1]));
    Ok(())
}
