use std::collections::BTreeSet;
use std::path::Path;

use sift_core::num::{at, thin};
use sift_index::stream::{Allowance, Pouring, Sink, write};
use sift_index::vectors::{Extent, Vectors};
use sift_store::container::Packer;
use sift_store::failure::Failure;
use sift_testkit::seeded::Seeded;

use crate::clustered::{Laid, laid};
use crate::rig::{Rig, Tested};

const WIDTH: u32 = 16;
const TIGHT: Allowance = Allowance { sample_rows: 200, cell_rows: 256, run_rows: 300 };
const MEMBER: usize = 12;

struct Outcome {
    changes: u64,
    left: usize,
    whole: bool,
}

struct Census {
    sizes: Vec<u32>,
    rows: BTreeSet<u32>,
    codes: Vec<u8>,
}

fn census(rig: &Rig, name: &str) -> Result<Census, Failure> {
    let held = rig.sections(name, &["starts", "members", "codes"])?;
    let mut sections = held.into_iter().map(|section| section.1);
    let starts: Vec<u32> =
        sections.next().unwrap_or_default().as_chunks::<4>().0.iter().map(|four| u32::from_le_bytes(*four)).collect();
    let members = sections.next().unwrap_or_default();
    let rows = members
        .as_chunks::<MEMBER>()
        .0
        .iter()
        .map(|record| u32::from_le_bytes([record[0], record[1], record[2], record[3]]));
    let sizes = starts.iter().zip(starts.iter().skip(1)).map(|(start, end)| end.saturating_sub(*start)).collect();
    Ok(Census { sizes, rows: rows.collect(), codes: sections.next().unwrap_or_default() })
}

fn runs_left(rig: &Rig) -> usize {
    rig.files.faults.paths().iter().filter(|path| path.to_string_lossy().contains(".run-")).count()
}

#[test]
fn rows_sorted_through_several_runs_are_each_filed_once_and_their_codes_stay_in_row_order() -> Tested {
    let rig = Rig::new();
    let codes = Seeded::new(41).bytes(2_000 * 16);
    let span = Extent { first: 0, rows: 2_000, width: WIDTH };
    laid(&rig, Path::new("runs"), &Laid { collection: &rig.collection()?, span, codes: &codes, allowance: TIGHT })?;
    let opened = Vectors::open(rig.io(), Path::new("runs"), 1)?;
    let found = census(&rig, "runs")?;
    assert_eq!((opened.clustering().clusters, found.sizes.iter().sum::<u32>()), (thin(found.sizes.len()), 2_000));
    assert_eq!(found.sizes.iter().filter(|size| **size == 0 || **size > 64).count(), 0);
    assert_eq!((found.rows.len(), found.rows.last().copied(), runs_left(&rig)), (2_000, Some(1_999), 0));
    assert_eq!(found.codes, codes);
    Ok(())
}

#[test]
fn a_cell_that_holds_more_rows_than_a_run_is_clustered_in_pieces_and_loses_no_row() -> Tested {
    let rig = Rig::new();
    let codes: Vec<u8> = [7_u8; 16].repeat(1_500);
    let span = Extent { first: 0, rows: 1_500, width: WIDTH };
    laid(&rig, Path::new("twins"), &Laid { collection: &rig.collection()?, span, codes: &codes, allowance: TIGHT })?;
    let found = census(&rig, "twins")?;
    assert_eq!(
        (found.rows.len(), found.sizes.iter().sum::<u32>(), found.sizes.iter().max().copied()),
        (1_500, 1_500, Some(64))
    );
    assert_eq!(runs_left(&rig), 0);
    Ok(())
}

fn refused(change: Option<u64>) -> Result<Outcome, Failure> {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let codes = Seeded::new(43).bytes(700 * 16);
    let mut packer = Packer::begin(collection.files().draft("whole")?, "codes")?;
    let before = rig.files.faults.changes();
    if let Some(after) = change {
        rig.files.faults.refuse_at(before.saturating_add(after));
    }
    let width = at(WIDTH);
    let pour = |mut sink: &mut Sink<'_>| codes.chunks_exact(width).try_for_each(&mut sink);
    let span = Extent { first: 0, rows: 700, width: WIDTH };
    let pouring = Pouring { collection: &collection, io: rig.io(), name: "whole", span, allowance: TIGHT };
    let written = write(&pouring, &pour, &mut packer);
    let changes = rig.files.faults.changes().saturating_sub(before);
    Ok(Outcome { changes, left: runs_left(&rig), whole: written.is_ok() })
}

#[test]
fn a_write_refused_while_the_runs_are_made_leaves_no_run_behind() -> Tested {
    let sound = refused(None)?;
    assert_eq!((sound.left, sound.whole), (0, true));
    let removals = 3;
    for change in 0..sound.changes.saturating_sub(removals) {
        let broken = refused(Some(change))?;
        assert_eq!((broken.left, broken.whole), (0, false), "change {change}");
    }
    Ok(())
}
