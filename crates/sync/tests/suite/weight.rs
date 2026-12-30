use std::collections::BTreeSet;
use std::time::Duration;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::num::wide;
use sift_core::passages::Policy;
use sift_core::text::Block;
use sift_index::segment::{Cut, Derived};
use sift_index::wording::Wording;
use sift_store::catalog::Entry;
use sift_sync::convert::drafted;
use sift_sync::{Plan, SEGMENT_BYTES};

use crate::space::{space, spaced};
use crate::support::{plan, put, run, segments};

type Tested = Result<(), Box<dyn std::error::Error>>;

const TEXT: &str = "ferry qab cargo ferry\nwharf";
const TEXT_BYTES: usize = 27;
const LINES: usize = 2;
const TERM_BYTES: usize = 35;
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

fn waiting(path: &str, text: &str) -> u64 {
    held(text, &[]).saturating_add(wide(size_of::<Entry>())).saturating_add(wide(path.len()))
}

#[test]
fn a_crowded_store_seals_a_batch_once_it_holds_the_bytes_of_a_segment_all_of_a_document_counted() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    put(&kit, 0, 400);
    let three = waiting("docs/d000.txt", "ferry qa cargo") * 3;
    let report = run(&kit, Plan { segment_bytes: three, ..plan(3, Duration::from_secs(60)) })?;
    assert_eq!((report.added, report.passages, segments(&kit)), (400, 400, 134));
    Ok(())
}

#[test]
fn a_batch_of_few_rows_is_sealed_once_it_holds_the_bytes_of_a_segment() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    put(&kit, 0, 40);
    let three = waiting("docs/d000.txt", "ferry qa cargo") * 3;
    let report = run(&kit, Plan { segment_bytes: three, ..plan(1_000, Duration::from_secs(60)) })?;
    assert_eq!((report.added, report.passages, segments(&kit)), (40, 40, 14));
    Ok(())
}

#[test]
fn files_of_white_space_alone_are_sealed_by_their_bytes_though_they_add_no_row() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    (10..50).for_each(|number| kit.tree.put(&format!("blank/{number}.txt"), &" ".repeat(number)));
    let three = waiting("blank/10.txt", &" ".repeat(10)) * 3;
    let report = run(&kit, Plan { segment_bytes: three, ..plan(1_000, Duration::from_secs(60)) })?;
    assert_eq!((report.added, report.passages, segments(&kit)), (40, 0, 14));
    Ok(())
}

const SHIPPED_ROWS: u64 = 32_768;
const FEW_ROWS: usize = 16;
const TIER_BITS: u32 = 3;

fn abstracted(number: usize) -> String {
    let words: Vec<String> = (0..150).map(|place| format!("w{place:04}")).collect();
    format!("{number:03} {}", words.join(" "))
}

const fn tier(rows: u32) -> u32 {
    rows.bit_width() / TIER_BITS
}

#[test]
fn a_crowded_store_of_abstracts_seals_by_bytes_in_the_tier_of_the_segments_before() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    (0..720).for_each(|number| kit.tree.put(&format!("a/{number:04}.txt"), &abstracted(number)));
    let bytes = SEGMENT_BYTES / SHIPPED_ROWS * wide(FEW_ROWS);
    let report = run(&kit, Plan { segment_bytes: bytes, ..plan(FEW_ROWS, Duration::from_secs(60)) })?;
    let snapshot = kit.collection.snapshot();
    let mut rows: Vec<u32> = snapshot.manifest().segments.iter().map(|segment| segment.rows).collect();
    rows.sort_unstable();
    let sealed = [vec![10], vec![16; 32], vec![18; 11]].concat();
    let tiers: BTreeSet<u32> = rows.iter().skip(1).map(|rows| tier(*rows)).collect();
    assert_eq!((report.added, rows, tiers), (720, sealed, BTreeSet::from([1])));
    assert_eq!(tier(16 * 8), 2);
    Ok(())
}
