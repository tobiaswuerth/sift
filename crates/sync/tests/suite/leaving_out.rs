use std::sync::Arc;
use std::time::Duration;

use sift_convert::{Allotment, ConvertFault};
use sift_proto::readout::Readout;
use sift_store::catalog::{State, Trial};
use sift_store::manifest::Conversion;
use sift_sync::report::Skipped;
use sift_testkit::converter::{ConverterFake, Trouble, allot, pass, stop_on};
use sift_testkit::kit::Kit;

use crate::nested::{Tested, inner, outer, pack, rig, skipped};

const USUAL: Allotment = Allotment { memory: 64 << 20, patience: Duration::from_secs(30) };
const ENDED: &str = "the convert worker ended";
const LATE: &str = "the convert worker did not answer within 30 s: it is ended";
const MOST_LEFT_OUT: usize = 8;

fn ended() -> ConvertFault {
    ConvertFault::Ended(ENDED.to_owned())
}

fn packed(
    readouts: Vec<Readout>,
    stops: &[(&str, ConvertFault)],
) -> Result<(Arc<ConverterFake>, Kit), Box<dyn std::error::Error>> {
    let (fake, kit) = rig()?;
    allot(&fake, USUAL);
    pack(&fake, &kit, readouts);
    for (path, fault) in stops {
        stop_on(&fake, path, fault.clone());
    }
    Ok((fake, kit))
}

fn three() -> Vec<Readout> {
    vec![outer("granite outer"), inner("a", "basalt first"), inner("b", "quartz second"), inner("c", "marble third")]
}

fn many(count: usize) -> Vec<Readout> {
    let files = (0..count).map(|number| inner(&format!("{number}"), "slate"));
    std::iter::once(outer("granite outer")).chain(files).chain([inner("last", "marble last")]).collect()
}

#[test]
fn a_file_that_stops_the_worker_is_left_out_alone_and_named() -> Tested {
    for (fault, reason) in [(ended(), ENDED), (ConvertFault::Late(USUAL.patience), LATE)] {
        let (fake, kit) = packed(three(), &[("b", fault)])?;
        let report = kit.sync()?;
        assert_eq!((report.added, report.failed), (3, vec![skipped("pack.aa#b", reason)]));
        assert_eq!(fake.calls(), ["pack.aa", "pack.aa"]);
        for (word, place) in [("granite", "pack.aa"), ("basalt", "pack.aa#a"), ("marble", "pack.aa#c")] {
            assert_eq!(kit.found(word)?, [format!("kit/{place}:1-1")]);
        }
        assert_eq!(kit.found("quartz")?, Vec::<String>::new());
    }
    Ok(())
}

fn stopping(count: usize) -> Vec<String> {
    (0..count).map(|number| number.to_string()).collect()
}

fn all_ended(names: &[String]) -> Vec<(&str, ConvertFault)> {
    names.iter().map(|name| (name.as_str(), ended())).collect()
}

#[test]
fn eight_files_that_stop_the_worker_are_left_out_and_the_rest_is_found() -> Tested {
    let names = stopping(MOST_LEFT_OUT);
    let (fake, kit) = packed(many(MOST_LEFT_OUT), &all_ended(&names))?;
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures, fake.calls().len()), (2, 8, 9));
    assert_eq!(kit.found("marble")?, ["kit/pack.aa#last:1-1"]);
    Ok(())
}

#[test]
fn a_ninth_file_that_stops_the_worker_ends_the_reading_there_until_a_limit_is_raised() -> Tested {
    let names = stopping(MOST_LEFT_OUT + 1);
    let mut held = many(MOST_LEFT_OUT + 1);
    held.insert(1, inner("first", "basalt first"));
    let (fake, kit) = packed(held, &all_ended(&names))?;
    let reason = format!(
        "holds `8`, which stops the convert worker as 8 other files in it did, and no more are left out ({ENDED}): \
         unpack it"
    );
    let left_out = names.iter().take(MOST_LEFT_OUT).map(|name| skipped(&format!("pack.aa#{name}"), ENDED));
    let expected: Vec<Skipped> = std::iter::once(skipped("pack.aa", &reason)).chain(left_out).collect();
    assert_eq!(kit.sync()?.failed, expected);
    assert_eq!((fake.calls().len(), kit.found("marble")?.len()), (9, 0));
    assert_eq!((kit.found("granite")?.len(), kit.found("basalt")?.len()), (1, 1));
    let again = kit.sync()?;
    assert_eq!(
        (again.failed, fake.calls().len()),
        (vec![skipped("pack.aa", &format!("{reason}; 9 refusals in this file"))], 9)
    );
    allot(&fake, Allotment { memory: USUAL.memory * 2, ..USUAL });
    for name in &names {
        pass(&fake, name);
    }
    assert_eq!((kit.sync()?.failures, kit.found("marble")?.len()), (0, 1));
    Ok(())
}

fn trial_of(kit: &Kit) -> Result<Option<Trial>, Box<dyn std::error::Error>> {
    let entry = kit.collection.snapshot().catalog().get(kit.collection.working(), "pack.aa#")?.ok_or("a row")?;
    let State::Failed { trial, .. } = entry.state else { return Err("a failed row".into()) };
    Ok(trial)
}

#[test]
fn a_raised_limit_reads_the_whole_file_again_for_what_was_left_out_under_it() -> Tested {
    let more = Duration::from_millis(1);
    let (memory, patience) = (USUAL.memory, USUAL.patience);
    let raised = [Allotment { memory: memory + 1, patience }, Allotment { memory, patience: patience + more }];
    let lowered = Allotment { memory: memory - 1, patience: patience.saturating_sub(more) };
    let both = [("a", ended()), ("c", ConvertFault::Late(patience))];
    let converter = Conversion { name: "alpha".to_owned(), version: 1 };
    for allotment in raised {
        let (fake, kit) = packed(three(), &both)?;
        assert_eq!((kit.sync()?.failures, fake.calls().len()), (2, 3));
        let trial = Trial { converter: converter.clone(), memory: Some(memory), millis: Some(30_000) };
        assert_eq!(trial_of(&kit)?, Some(trial));
        for name in ["a", "c"] {
            pass(&fake, name);
        }
        for unraised in [USUAL, lowered] {
            allot(&fake, unraised);
            assert_eq!((kit.sync()?.added, fake.calls().len()), (0, 3), "{unraised:?}");
        }
        allot(&fake, allotment);
        let report = kit.sync()?;
        assert_eq!((report.added, report.failures, fake.calls().len()), (2, 0, 4), "{allotment:?}");
        assert_eq!((kit.found("basalt")?.len(), kit.found("marble")?.len()), (1, 1));
    }
    Ok(())
}

#[test]
fn a_file_left_out_for_one_limit_is_not_read_again_when_the_other_is_raised() -> Tested {
    let (memory, patience) = (USUAL.memory, USUAL.patience);
    let cases = [
        (ended(), Allotment { memory, patience: patience * 2 }),
        (ConvertFault::Late(patience), Allotment { memory: memory * 2, patience }),
    ];
    for (fault, allotment) in cases {
        let (fake, kit) = packed(three(), &[("b", fault)])?;
        assert_eq!((kit.sync()?.failures, fake.calls().len()), (1, 2));
        allot(&fake, allotment);
        assert_eq!((kit.sync()?.added, fake.calls().len()), (0, 2), "{allotment:?}");
    }
    Ok(())
}

#[test]
fn a_file_refused_inside_for_what_it_holds_is_no_matter_of_a_limit() -> Tested {
    let (fake, kit) = packed(vec![outer("granite outer"), crate::nested::refused("a", "is damaged")], &[])?;
    assert_eq!((kit.sync()?.failures, trial_of(&kit)?), (1, None));
    allot(&fake, Allotment { memory: USUAL.memory * 2, patience: USUAL.patience * 2 });
    assert_eq!((kit.sync()?.added, fake.calls().len()), (0, 1));
    Ok(())
}

#[test]
fn a_file_the_worker_never_took_up_since_it_ended_on_another_is_asked_for_again() -> Tested {
    for (overtaken, added) in [(63, 1), (64, 0)] {
        let (fake, kit) = rig()?;
        kit.tree.put("note.aa", "granite harbor");
        fake.behaving(Trouble::Overtaken(overtaken));
        let report = kit.sync()?;
        assert_eq!((report.added, report.failures, fake.calls().len()), (added, 1 - added, 64), "{overtaken}");
        fake.behaving(Trouble::None);
        assert_eq!(kit.sync()?.failures, 0);
        assert_eq!(kit.found("granite")?, ["kit/note.aa:1-1"], "{overtaken}");
    }
    Ok(())
}
