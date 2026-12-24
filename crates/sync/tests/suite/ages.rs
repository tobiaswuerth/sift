use std::collections::BTreeMap;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::num::at;
use sift_index::collection::Collection;
use sift_index::segment::Derived;
use sift_store::manifest::Manifest;
use sift_sync::merge::{Fold, folded};
use sift_testkit::converter::nest;
use sift_testkit::seeded::Seeded;

use crate::nested::{Tested, inner, outer};
use crate::paged::scan;
use crate::reading_rig::{ReadingRig, reading_rig};
use crate::rig::{Rig, sealed};

const ROOM: usize = 1 << 14;
const LINES: usize = 1 << 10;
const RUNS: u64 = 30;
const STEPS: u64 = 12;
const CONTENTS: u64 = 4;

fn segments(collection: &Collection) -> Vec<u64> {
    collection.snapshot().parts().iter().map(|part| part.opened.id).collect()
}

fn assert_merged(collection: &Arc<Collection>, ids: Vec<u64>) {
    let before = segments(collection);
    let last = before.iter().rposition(|id| ids.contains(id));
    let rest = |id: &u64| !ids.contains(id);
    let place = before.iter().take(last.unwrap_or(0)).filter(|id| rest(id)).count();
    let mut expected: Vec<u64> = before.iter().copied().filter(rest).collect();
    assert_eq!(folded(collection, &Fold::Merge(ids), &|_| false), Ok(true));
    let after = segments(collection);
    if after.len() > expected.len() {
        expected.insert(place, after.get(place).copied().unwrap_or(0));
    }
    assert_eq!(after, expected, "a merged segment takes the place of its last member");
}

fn packed(rig: &ReadingRig, name: &str, cover: &str) {
    let long = (0..LINES).map(|line| format!("marl of layer {line}")).collect::<Vec<_>>().join("\n\n");
    let within = vec![outer("granite"), scan(inner("one.md", cover), 2, &[1, 2]), inner("two.md", &long)];
    nest(&rig.converter, name, within);
    rig.kit.tree.put(name, "the bytes of the pack");
}

fn read_beside_an_older_segment(cover: &str) -> Tested<ReadingRig> {
    let rig = reading_rig(4)?;
    nest(&rig.converter, "early.aa", vec![outer("basalt")]);
    rig.kit.tree.put("early.aa", "the bytes of early.aa");
    rig.kit.sync()?;
    packed(&rig, "pack.aa", cover);
    rig.readable("pack.aa#one.md", 2)?;
    rig.kit.sync()?;
    rig.read()?;
    rig.kit.sync()?;
    Ok(rig)
}

#[test]
fn what_was_read_of_a_scan_stays_its_text_when_its_segment_is_merged_with_one_older_than_the_scan() -> Tested {
    for cover in ["cover of the scan", ""] {
        let rig = read_beside_an_older_segment(cover)?;
        let shown = |path: &str| rig.kit.read(&format!("kit/{path}#one.md"), ROOM).map(|lines| lines.text);
        let before = shown("pack.aa")?;
        assert_eq!(before.matches("pack.aa#one.md text").count(), 2, "{before}");
        let ids = segments(&rig.kit.collection);
        let [early, _, late] = ids.as_slice() else { return Err(format!("three segments: {ids:?}").into()) };
        assert_merged(&rig.kit.collection, vec![*early, *late]);
        assert_eq!(shown("pack.aa")?, before);
        rig.kit.tree.remove("pack.aa");
        packed(&rig, "moved.aa", cover);
        rig.kit.sync()?;
        assert_eq!(shown("moved.aa")?, before);
        let found = rig.kit.found("text")?;
        assert_eq!(found.iter().map(|at| at.split(':').next()).collect::<Vec<_>>(), [Some("kit/moved.aa#one.md")]);
    }
    Ok(())
}

fn textless(number: u64, version: u64) -> Derived {
    let hash = ContentHash::of(&number.to_le_bytes());
    let converted = plain(&format!("version {version}"));
    Derived { hash, converted, fields: Vec::new(), cuts: Vec::new(), convert: None }
}

fn assert_newest(rig: &Rig, versions: &BTreeMap<u64, u64>, drawn: &str) -> Tested {
    let (snapshot, io) = (rig.collection.snapshot(), rig.collection.working());
    for (number, version) in versions {
        let seat = snapshot.place(io, &textless(*number, 0).hash)?.ok_or("a place")?;
        let part = snapshot.parts().get(at(seat.part)).ok_or("a part")?;
        let held = part.opened.texts.lines(io, seat.content, 1, 1)?;
        assert_eq!(held, [format!("version {version}")], "{drawn}, content {number}");
    }
    Ok(())
}

#[test]
fn whatever_is_merged_the_newest_copy_of_a_text_stays_the_newest() -> Tested {
    for run in 0..RUNS {
        let (rig, mut seeded, mut versions) = (Rig::new()?, Seeded::new(run), BTreeMap::new());
        let empty = rig.collection.snapshot().manifest().clone();
        rig.collection.turn().publish(Manifest { lacking: true, ..empty })?;
        for step in 0..STEPS {
            let chosen: Vec<u64> = (0..CONTENTS).filter(|_| seeded.below(2) == 0).collect();
            sealed(&rig.collection, chosen.iter().map(|number| textless(*number, step)).collect())?;
            versions.extend(chosen.into_iter().map(|number| (number, step)));
            let mut ids = segments(&rig.collection);
            ids.retain(|_| seeded.below(3) == 0);
            if !ids.is_empty() {
                assert_merged(&rig.collection, ids);
            }
            assert_newest(&rig, &versions, &format!("run {run}, step {step}"))?;
        }
    }
    Ok(())
}

#[test]
fn a_merge_that_left_a_text_to_a_segment_beside_it_is_not_published_once_that_segment_is_gone() -> Tested {
    for (goes, published) in [(true, false), (false, true)] {
        let rig = Rig::new()?;
        let empty = rig.collection.snapshot().manifest().clone();
        rig.collection.turn().publish(Manifest { lacking: true, ..empty })?;
        let older = sealed(&rig.collection, vec![textless(1, 1), textless(2, 1)])?;
        let newer = sealed(&rig.collection, vec![textless(1, 2)])?;
        let collection = Arc::clone(&rig.collection);
        let hook = move || {
            let turn = collection.turn();
            let mut manifest = turn.snapshot().manifest().clone();
            manifest.segments.retain(|segment| !goes || segment.id != newer);
            turn.publish(manifest).map(drop)
        };
        rig.files.arm(".lex", 0, Box::new(hook));
        assert_eq!(folded(&rig.collection, &Fold::Merge(vec![older]), &|_| false), Ok(published), "goes: {goes}");
        let version = if goes { 1 } else { 2 };
        assert_newest(&rig, &BTreeMap::from([(1, version), (2, 1)]), &format!("goes: {goes}"))?;
    }
    Ok(())
}
