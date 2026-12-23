use std::time::Duration;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::num::wide;
use sift_core::passages::Policy;
use sift_core::text::Block;
use sift_index::segment::{Cut, Derived};
use sift_index::wording::Wording;
use sift_sync::Plan;
use sift_sync::convert::drafted;

use crate::space::{space, spaced};
use crate::support::{plan, put, run, segments};

type Tested = Result<(), Box<dyn std::error::Error>>;

const TEXT: &str = "ferry qab cargo ferry\nwharf";
const TEXT_BYTES: usize = 27;
const LINES: usize = 2;
const TERM_BYTES: usize = 26;
const FIELD_BYTES: usize = 11;

fn held(text: &str, fields: &[FieldValue]) -> u64 {
    drafted(ContentHash::of(text.as_bytes()), plain(text), fields, Policy::STANDARD).held()
}

#[test]
fn a_draft_holds_itself_its_text_with_lines_and_blocks_its_fields_and_its_cuts_with_their_terms() {
    let field = FieldValue { name: "place".to_owned(), value: "harbor".to_owned() };
    let block = TEXT_BYTES + LINES * size_of::<u32>() + size_of::<Block>();
    let cut = size_of::<Cut>() + TERM_BYTES;
    let own = size_of::<Derived>() + size_of::<FieldValue>() + FIELD_BYTES;
    assert_eq!(held(TEXT, &[field]), wide(own + block + cut));
}

#[test]
fn the_terms_of_a_cut_are_held_without_room_to_spare() {
    assert_eq!(size_of::<Wording>(), size_of::<Box<[u8]>>());
}

#[test]
fn a_crowded_store_seals_a_batch_once_it_holds_the_bytes_of_a_segment_all_of_a_draft_counted() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    put(&kit, 0, 400);
    let three = held("ferry qa cargo", &[]) * 3;
    let report = run(&kit, Plan { segment_bytes: three, ..plan(3, Duration::from_secs(60)) })?;
    assert_eq!((report.added, report.passages, segments(&kit)), (400, 400, 134));
    Ok(())
}
