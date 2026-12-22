use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::num::wide;
use sift_core::passages::Policy;
use sift_index::segment::Cut;
use sift_sync::Plan;
use sift_sync::convert::drafted;

use crate::space::{space, spaced};
use crate::support::{plan, put, run, segments};

type Tested = Result<(), Box<dyn std::error::Error>>;

const TEXT: &str = "ferry qab cargo ferry";
const TEXT_BYTES: u64 = 21;
const TERM_BYTES: u64 = 19;
const HELD_BY_THREE: u64 = 150;

#[test]
fn a_draft_holds_its_text_its_cuts_and_two_bytes_beside_each_term() {
    let draft = drafted(ContentHash::of(TEXT.as_bytes()), plain(TEXT), &[], Policy::STANDARD);
    let cut = wide(size_of::<Cut>());
    assert_eq!((draft.cuts.len(), draft.held()), (1, TEXT_BYTES.saturating_add(TERM_BYTES).saturating_add(cut)));
}

#[test]
fn a_crowded_store_seals_a_batch_once_it_holds_the_bytes_of_a_segment_its_terms_and_cuts_counted() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    put(&kit, 0, 400);
    let report = run(&kit, Plan { segment_bytes: HELD_BY_THREE, ..plan(3, Duration::from_secs(60)) })?;
    assert_eq!((report.added, report.passages, segments(&kit)), (400, 400, 134));
    Ok(())
}
