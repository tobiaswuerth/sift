use sift_core::hash::ContentHash;
use sift_core::page::{PageToRead, ReadingCause};
use sift_core::text::Kind;
use sift_core::wire::Writer;
use sift_proto::readout::Readout;
use sift_store::manifest::{Manifest, Segment};
use sift_testkit::converter::{Trouble, nest};
use sift_testkit::kit::Kit;

use crate::nested::{Tested, field, inner, outer, pack, refused, rig, skipped};

const TAKEN: &str = "its address is also another document's: rename the file or give the record another id";

fn held(kit: &Kit, path: &str) -> Result<bool, Box<dyn std::error::Error>> {
    let entry = kit.collection.snapshot().catalog().get(kit.collection.working(), path)?;
    Ok(entry.is_some_and(|entry| entry.state.content().is_some()))
}

fn three() -> Vec<Readout> {
    vec![outer("granite outer"), inner("a", "basalt first"), inner("b", "quartz second")]
}

#[test]
fn a_second_sync_of_unchanged_files_converts_nothing_and_counts_every_document_unchanged() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, three());
    kit.sync()?;
    let again = kit.sync()?;
    assert_eq!((again.added, again.changed, again.removed, again.unchanged, again.failures), (0, 0, 0, 3, 0));
    assert_eq!(fake.calls(), ["pack.aa"]);
    assert_eq!(kit.found("basalt")?, ["kit/pack.aa#a:1-1"]);
    assert_eq!(kit.found("quartz")?, ["kit/pack.aa#b:1-1"]);
    Ok(())
}

#[test]
fn an_inner_document_of_which_only_the_pages_to_read_changed_is_stored_anew() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, three());
    kit.sync()?;
    let scanned = Readout { to_read: vec![PageToRead::whole(2, ReadingCause::Unseen)], ..inner("a", "basalt first") };
    nest(&fake, "pack.aa", vec![outer("granite outer"), scanned, inner("b", "quartz second")]);
    kit.tree.put("pack.aa", "other bytes of the pack");
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.unchanged, report.failures), (0, 2, 0, 1, 0));
    Ok(())
}

#[test]
fn the_content_of_an_inner_document_is_its_fields_its_body_its_own_bytes_and_its_waiting_pages_and_not_its_name()
-> Tested {
    let (fake, kit) = rig()?;
    let own = ContentHash::of(b"the bytes of a");
    let named = Readout {
        fields: vec![field("author", "Ada")],
        to_read: vec![PageToRead::whole(2, ReadingCause::Unseen)],
        source: Some(own),
        ..inner("a", "basalt first")
    };
    pack(&fake, &kit, vec![outer("granite outer"), named]);
    kit.sync()?;
    let mut hashed = Writer::default();
    hashed.number(1);
    hashed.text("");
    hashed.number(1);
    hashed.text("author");
    hashed.text("Ada");
    hashed.byte(0);
    hashed.number(1);
    hashed.byte(Kind::Paragraph.tag());
    hashed.text("basalt first");
    hashed.byte(0);
    hashed.byte(0);
    hashed.byte(1);
    hashed.raw(own.bytes());
    hashed.number(1);
    hashed.number(2);
    hashed.number(0);
    hashed.byte(ReadingCause::Unseen.tag());
    hashed.number(0);
    let entry = kit.collection.snapshot().catalog().get(kit.collection.working(), "pack.aa#a")?;
    let held = entry.and_then(|entry| entry.state.content().copied());
    assert_eq!(held, Some(ContentHash::of(&hashed.finish())));
    Ok(())
}

#[test]
fn a_changed_file_that_loses_one_inner_document_changes_one_and_keeps_one() -> Tested {
    let (fake, kit) = rig()?;
    let first = vec![
        outer("granite outer"),
        inner("a", "basalt first"),
        inner("b", "quartz second"),
        inner("c", "gneiss third"),
    ];
    pack(&fake, &kit, first);
    kit.sync()?;
    nest(&fake, "pack.aa", vec![outer("granite outer"), inner("a", "basalt first"), inner("b", "marble revised")]);
    kit.tree.put("pack.aa", "other bytes of the pack");
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.unchanged, report.failures), (0, 2, 1, 1, 0));
    assert_eq!(fake.calls(), ["pack.aa", "pack.aa"]);
    assert_eq!(kit.found("basalt")?, ["kit/pack.aa#a:1-1"]);
    assert_eq!(kit.found("marble")?, ["kit/pack.aa#b:1-1"]);
    assert_eq!(kit.found("quartz")?, Vec::<String>::new());
    assert_eq!(kit.found("gneiss")?, Vec::<String>::new());
    assert!(!held(&kit, "pack.aa#c")?);
    Ok(())
}

#[test]
fn a_deleted_file_removes_the_file_and_all_its_inner_documents() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, three());
    kit.sync()?;
    kit.tree.put("left.bin", "");
    kit.tree.remove("pack.aa");
    let report = kit.sync()?;
    assert_eq!((report.added, report.removed, report.unchanged, report.failures), (0, 3, 0, 0));
    assert_eq!(kit.found("granite")?, Vec::<String>::new());
    assert_eq!(kit.found("basalt")?, Vec::<String>::new());
    for path in ["pack.aa", "pack.aa#a", "pack.aa#b"] {
        assert!(!held(&kit, path)?, "{path}");
    }
    Ok(())
}

#[test]
fn two_files_with_the_same_bytes_that_nest_are_both_converted() -> Tested {
    let (fake, kit) = rig()?;
    for name in ["one.aa", "two.aa"] {
        nest(&fake, name, three());
        kit.tree.put(name, "the same bytes");
    }
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (6, 0));
    assert_eq!(fake.calls().len(), 2);
    assert_eq!(kit.collection.snapshot().manifest().documents, 6);
    for pointer in ["kit/one.aa#a:1-1", "kit/two.aa#a:1-1", "kit/one.aa#b:1-1", "kit/two.aa#b:1-1"] {
        let expected = if pointer.ends_with("#a:1-1") { "basalt first" } else { "quartz second" };
        assert_eq!(kit.read(pointer, 4_000)?.text, expected, "{pointer}");
    }
    Ok(())
}

#[test]
fn an_answer_with_no_readout_gives_the_file_as_a_document_without_text() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, Vec::new());
    let report = kit.sync()?;
    assert_eq!((report.added, report.passages, report.failures), (1, 0, 0));
    assert!(held(&kit, "pack.aa")?);
    assert_eq!(kit.found("bytes")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_file_whose_own_readout_is_refused_is_failed_and_holds_no_inner_documents() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, three());
    kit.sync()?;
    nest(&fake, "pack.aa", vec![refused("", "the pack is damaged"), inner("a", "basalt first")]);
    kit.tree.put("pack.aa", "other bytes of the pack");
    let report = kit.sync()?;
    assert_eq!(report.failed, [skipped("pack.aa", "the pack is damaged")]);
    assert_eq!((report.added, report.failures, report.removed), (0, 1, 3));
    for path in ["pack.aa", "pack.aa#a", "pack.aa#b"] {
        assert!(!held(&kit, path)?, "{path}");
    }
    assert_eq!(kit.found("basalt")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_converter_that_fails_leaves_the_file_failed_with_no_inner_documents() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, three());
    kit.sync()?;
    kit.tree.put("pack.aa", "other bytes of the pack");
    fake.behaving(Trouble::Fails("the converter refused the pack".to_owned()));
    let report = kit.sync()?;
    assert_eq!(report.failed, [skipped("pack.aa", "the converter refused the pack")]);
    assert_eq!((report.added, report.failures, report.removed), (0, 1, 3));
    for path in ["pack.aa", "pack.aa#a", "pack.aa#b"] {
        assert!(!held(&kit, path)?, "{path}");
    }
    assert_eq!(kit.found("quartz")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn an_inner_address_that_a_real_file_already_has_fails_for_the_second_of_the_two() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, vec![outer("granite outer"), inner("one.md", "basalt inner")]);
    kit.tree.put("pack.aa#one.md", "quartz literal");
    let report = kit.sync()?;
    assert_eq!(report.failed, [skipped("pack.aa#one.md", TAKEN)]);
    assert_eq!((report.added, report.failures), (2, 1));
    assert_eq!(kit.collection.snapshot().manifest().documents, 2);
    assert_eq!(kit.found("granite")?, ["kit/pack.aa:1-1"]);
    let held_by_one = [kit.found("basalt")?, kit.found("quartz")?].concat();
    assert_eq!(held_by_one.len(), 1);
    Ok(())
}

#[test]
fn a_store_indexed_by_older_word_rules_is_rederived_with_its_inner_documents() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, three());
    kit.sync()?;
    let current = kit.collection.snapshot().manifest().clone();
    let aged: Vec<Segment> = current.segments.iter().map(|segment| Segment { rules: 0, ..segment.clone() }).collect();
    let older = Manifest { number: current.number.saturating_add(1), segments: aged, ..current };
    sift_store::publish::publish(kit.files.as_ref(), kit.collection.folder(), &older)?.settle()?;
    let mut reopened = kit.again(&kit.files)?;
    reopened.converter.clone_from(&kit.converter);
    let report = reopened.sync()?;
    assert_eq!((report.unchanged, report.failures), (3, 0));
    assert_eq!(fake.calls(), ["pack.aa", "pack.aa"]);
    assert_eq!(reopened.found("basalt")?, ["kit/pack.aa#a:1-1"]);
    assert_eq!(reopened.found("quartz")?, ["kit/pack.aa#b:1-1"]);
    Ok(())
}
