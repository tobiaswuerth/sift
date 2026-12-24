use std::sync::Arc;
use std::time::Duration;

use sift_convert::ConvertFault;
use sift_store::manifest::{Manifest, Segment};
use sift_sync::Report;
use sift_testkit::converter::{ConverterFake, pass, stop_on, turn_after};
use sift_testkit::kit::Kit;

use crate::nested::{Tested, inner, outer, pack, rig};
use crate::support::tag;

const EVERY_DOCUMENT: u64 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Told {
    pub(crate) added: u64,
    pub(crate) changed: u64,
    pub(crate) removed: u64,
    pub(crate) unchanged: u64,
}

pub(crate) const fn told(report: &Report) -> Told {
    let Report { added, changed, removed, unchanged, .. } = *report;
    Told { added, changed, removed, unchanged }
}

pub(crate) fn aged(kit: &Kit) -> Result<Kit, Box<dyn std::error::Error>> {
    let current = kit.collection.snapshot().manifest().clone();
    let segments: Vec<Segment> =
        current.segments.iter().map(|segment| Segment { rules: 0, ..segment.clone() }).collect();
    let older = Manifest { number: current.number.saturating_add(1), segments, ..current };
    sift_store::publish::publish(kit.files.as_ref(), kit.collection.folder(), &older)?.settle()?;
    let mut reopened = kit.again(&kit.files)?;
    reopened.converter.clone_from(&kit.converter);
    Ok(reopened)
}

struct Every {
    fake: Arc<ConverterFake>,
    kit: Kit,
}

fn every_kind() -> Result<Every, Box<dyn std::error::Error>> {
    let (fake, kit) = rig()?;
    turn_after(&fake, 1);
    let held = (0..5).map(|number| inner(&format!("{number}.md"), &format!("basalt {}", tag(number))));
    pack(&fake, &kit, std::iter::once(outer("granite outer")).chain(held).collect());
    kit.tree.put("note.md", "a note about the ferry");
    kit.tree.put("twin.md", "a note about the ferry");
    kit.tree.put("data.jsonl", "{\"id\": \"a\", \"text\": \"marl\"}\n{\"id\": \"b\", \"text\": \"shale\"}\n");
    Ok(Every { fake, kit })
}

#[test]
fn a_file_read_again_with_the_same_text_is_counted_once_as_unchanged_whatever_its_kind() -> Tested {
    for every in [Duration::ZERO, Duration::from_secs(60)] {
        let Every { kit, .. } = every_kind()?;
        assert_eq!(told(&kit.synced(every)?), Told { added: EVERY_DOCUMENT, ..Told::default() });
        let steady = Told { unchanged: EVERY_DOCUMENT, ..Told::default() };
        assert_eq!(told(&kit.synced(every)?), steady, "passed over");
        for path in ["pack.aa", "note.md", "twin.md", "data.jsonl"] {
            kit.tree.touch(path);
        }
        assert_eq!(told(&kit.synced(every)?), steady, "touched");
    }
    Ok(())
}

#[test]
fn a_store_whose_words_are_made_anew_counts_its_documents_as_unchanged_but_for_the_changed() -> Tested {
    for every in [Duration::ZERO, Duration::from_secs(60)] {
        let Every { kit, .. } = every_kind()?;
        kit.sync()?;
        let old = aged(&kit)?;
        assert_eq!(told(&old.synced(every)?), Told { unchanged: EVERY_DOCUMENT, ..Told::default() });
        let older = aged(&old)?;
        older.tree.put("note.md", "a note about the quay");
        older.tree.put("new.md", "a note about the pier");
        older.tree.remove("twin.md");
        let mixed = Told { added: 1, changed: 1, removed: 1, unchanged: EVERY_DOCUMENT - 2 };
        assert_eq!(told(&older.synced(every)?), mixed);
    }
    Ok(())
}

#[test]
fn an_archive_whose_reading_was_cut_short_is_counted_once_when_it_is_read_again() -> Tested {
    let Every { fake, kit } = every_kind()?;
    kit.sync()?;
    stop_on(&fake, "3.md", ConvertFault::Unreachable("the convert worker could not be reached".to_owned()));
    kit.tree.touch("pack.aa");
    let cut = kit.synced(Duration::ZERO)?;
    assert_eq!((cut.failures, told(&cut)), (1, Told { unchanged: EVERY_DOCUMENT - 2, ..Told::default() }));
    pass(&fake, "3.md");
    let steady = Told { unchanged: EVERY_DOCUMENT, ..Told::default() };
    assert_eq!(told(&kit.synced(Duration::ZERO)?), steady, "read again");
    assert_eq!(told(&kit.synced(Duration::ZERO)?), steady, "passed over");
    Ok(())
}
