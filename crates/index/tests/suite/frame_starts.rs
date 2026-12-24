use std::fmt::Write;

use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::passages::Policy;
use sift_index::segment::built;
use sift_testkit::kit::drafted;

use crate::rig::{Rig, Tested};

#[test]
fn lines_late_in_a_large_document_are_read_from_their_own_frame_once_the_way_there_is_known() -> Tested {
    const LINES: u32 = 12_000;
    let rig = Rig::new();
    let collection = rig.collection()?;
    let id = collection.fresh();
    let mut large = String::new();
    for line in 1..=LINES {
        writeln!(large, "line {line} of a large text that fills many frames")?;
    }
    let drafts = ["short\nother\n", &large, "last\nones\n"]
        .map(|text| drafted(ContentHash::of(text.as_bytes()), plain(text), &[], Policy::STANDARD));
    built(&collection, id, drafts.into())?;
    let texts = rig.texts(id)?;
    let said = |line: u32| format!("line {line} of a large text that fills many frames");
    let counted = |first: u32, last: u32| -> Result<u64, Box<dyn std::error::Error>> {
        let before = rig.files.faults.reads();
        let held = texts.lines(rig.io(), 1, first, last)?;
        assert_eq!(held, (first..=last).map(said).collect::<Vec<_>>());
        Ok(rig.files.faults.reads().saturating_sub(before))
    };
    let whole = counted(LINES, LINES)?;
    assert!(whole > 15, "{whole}");
    let mut most = 0;
    for step in 1..=100_u32 {
        let first = LINES.saturating_sub(step.saturating_mul(113));
        most = most.max(counted(first, first.saturating_add(3))?);
    }
    assert!(most <= 6, "{most} reads for four lines of {whole} for all before them");
    assert_eq!(texts.lines(rig.io(), 0, 1, 9)?, ["short", "other"]);
    assert_eq!(texts.lines(rig.io(), 2, 2, 9)?, ["ones"]);
    assert_eq!(texts.lines(rig.io(), 1, 1, LINES)?.join("\n"), large.trim_end());
    Ok(())
}
