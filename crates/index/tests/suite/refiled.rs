use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use sift_core::num::at;
use sift_core::rows::RowSet;
use sift_index::collection::Collection;
use sift_index::merge::{Merged, Target, join, merged};
use sift_index::snapshot::{Part, vectorless};
use sift_index::stream::Allowance;
use sift_index::vectors::{Clustering, Extent, Vectors, coded};
use sift_store::container::Imprint;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{Attached, vector_name};
use sift_testkit::seeded::Seeded;

use crate::clustered::{Laid, laid, positive};
use crate::rig::{FOLDER, Rig, Tested, segment};

const SHEET_ROWS: usize = 128;

#[derive(Clone, Copy)]
pub(crate) enum Arrangement {
    Plain,
    Clustered,
}

#[derive(Clone, Copy)]
pub(crate) struct Stocking<'a> {
    pub(crate) sizes: &'a [u32],
    pub(crate) cuts: &'a [u32],
    pub(crate) width: u32,
    pub(crate) arrangement: Arrangement,
}

pub(crate) struct Stock {
    pub(crate) rig: Rig,
    pub(crate) collection: Collection,
    pub(crate) parts: Vec<Part>,
    pub(crate) codes: Vec<Vec<u8>>,
}

fn sheets(part: usize, rows: u32) -> Vec<String> {
    let headed: Vec<String> = (0..rows).map(|row| format!("# p{part}r{row}\n\nword\n\n")).collect();
    headed.chunks(SHEET_ROWS).map(<[String]>::concat).collect()
}

fn filed(rig: &Rig, name: &str, held: &Laid<'_>, arrangement: Arrangement) -> Result<Imprint, Failure> {
    let path = Path::new(FOLDER).join(name);
    match arrangement {
        Arrangement::Plain => {
            let packed = coded(held.span, held.codes);
            rig.files.write(&path, &packed.bytes)?;
            Ok(packed.imprint)
        }
        Arrangement::Clustered => laid(rig, &path, held),
    }
}

fn stocked(stocking: Stocking<'_>) -> Result<Stock, Box<dyn std::error::Error>> {
    let mut seeded = Seeded::new(31);
    let drawn = |size: &u32| seeded.bytes(at(*size).saturating_mul(at(stocking.width)));
    let codes = stocking.sizes.iter().map(drawn).collect();
    stocked_with(stocking, codes)
}

pub(crate) fn stocked_with(stocking: Stocking<'_>, codes: Vec<Vec<u8>>) -> Result<Stock, Box<dyn std::error::Error>> {
    let Stocking { sizes, cuts, width, arrangement } = stocking;
    let rig = Rig::new();
    let collection = rig.collection()?;
    let mut manifest = collection.snapshot().manifest().clone();
    for ((number, size), bytes) in sizes.iter().enumerate().zip(&codes) {
        let texts = sheets(number, *size);
        let mut held = segment(&collection, &texts.iter().map(String::as_str).collect::<Vec<&str>>())?;
        let ends = cuts.iter().copied().chain([*size]);
        for (first, end) in std::iter::once(0).chain(cuts.iter().copied()).zip(ends) {
            let id = collection.fresh();
            let span = Extent { first, rows: end.saturating_sub(first), width };
            let slice =
                bytes.get(at(first).saturating_mul(at(width))..at(end).saturating_mul(at(width))).ok_or("codes")?;
            let lay = Laid { collection: &collection, span, codes: slice, allowance: Allowance::default() };
            let imprint = filed(&rig, &vector_name(held.id, id), &lay, arrangement)?;
            held.parts.push(Attached { id, first, rows: span.rows, imprint });
        }
        manifest.segments.push(held);
    }
    let parts = collection.turn().publish(manifest)?.parts().to_vec();
    Ok(Stock { rig, collection, parts, codes })
}

pub(crate) fn thinned(part: &Part, dead: impl Fn(u32) -> bool) -> Part {
    let mut gone = RowSet::empty(part.opened.rows.count());
    for row in (0..part.opened.rows.count()).filter(|row| dead(*row)) {
        gone.insert(row);
    }
    Part { dead: Arc::new(gone), ..part.clone() }
}

fn living(codes: &[u8], width: u32, dead: impl Fn(u32) -> bool) -> Vec<u8> {
    let rows = (0_u32..).zip(codes.chunks(at(width)));
    rows.filter(|(row, _)| !dead(*row)).flat_map(|(_, code)| code.iter().copied()).collect()
}

struct Merging {
    opened: Vectors,
    done: Merged,
}

fn folded(stock: &Stock, parts: &[&Part]) -> Result<Merging, Box<dyn std::error::Error>> {
    let into = Target { segment: stock.collection.fresh(), vectors: stock.collection.fresh() };
    let done = merged(&stock.collection, parts, into, &BTreeSet::new())?;
    let path = Path::new(FOLDER).join(vector_name(into.segment, into.vectors));
    Ok(Merging { opened: Vectors::open(stock.rig.io(), &path, 1)?, done })
}

#[derive(Debug, PartialEq)]
struct Sizing {
    rows: u32,
    clustered: bool,
}

fn sizing(opened: &Vectors) -> Sizing {
    Sizing { rows: opened.rows(), clustered: opened.clustering() != Clustering::default() }
}

#[test]
fn parts_with_8192_live_rows_merge_into_a_clustered_file_in_merged_row_order() -> Tested {
    let plain = Stocking { sizes: &[6_000, 2_692], cuts: &[], width: 8, arrangement: Arrangement::Plain };
    let stock = stocked(plain)?;
    let dead = |row: u32| row % 12 == 7;
    let first = thinned(stock.parts.first().ok_or("part")?, dead);
    let second = stock.parts.get(1).ok_or("part")?;
    let merging = folded(&stock, &[&first, second])?;
    assert_eq!(sizing(&merging.opened), Sizing { rows: 8_192, clustered: true });
    assert_eq!(merging.done.segment.rows, 8_192);
    let mut expected = living(stock.codes.first().ok_or("codes")?, 8, dead);
    expected.extend_from_slice(stock.codes.get(1).ok_or("codes")?);
    assert_eq!(merging.opened.codes(stock.rig.io(), 0..8_192)?, expected);
    Ok(())
}

#[test]
fn the_dead_rows_of_every_file_of_a_part_stay_out_of_a_merge() -> Tested {
    let plain = Stocking { sizes: &[9_000], cuts: &[100, 3_000], width: 8, arrangement: Arrangement::Plain };
    let stock = stocked(plain)?;
    let dead = |row: u32| [99, 150, 3_100, 8_300].contains(&row);
    let part = thinned(stock.parts.first().ok_or("part")?, dead);
    let merging = folded(&stock, &[&part])?;
    assert_eq!(sizing(&merging.opened), Sizing { rows: 8_996, clustered: true });
    let expected = living(stock.codes.first().ok_or("codes")?, 8, dead);
    assert_eq!(merging.opened.codes(stock.rig.io(), 0..8_996)?, expected);
    Ok(())
}

#[test]
fn parts_with_one_live_row_too_few_merge_into_a_plain_file() -> Tested {
    let plain = Stocking { sizes: &[5_000, 3_191], cuts: &[], width: 8, arrangement: Arrangement::Plain };
    let stock = stocked(plain)?;
    let borrowed: Vec<&Part> = stock.parts.iter().collect();
    let merging = folded(&stock, &borrowed)?;
    assert_eq!(sizing(&merging.opened), Sizing { rows: 8_191, clustered: false });
    let expected = stock.codes.concat();
    assert_eq!(merging.opened.codes(stock.rig.io(), 0..8_191)?, expected);
    assert_eq!(merging.opened.bits(stock.rig.io(), 0..8_191)?, positive(&expected));
    Ok(())
}

fn assert_mostly_dead(width: u32) -> Tested {
    let stock = stocked(Stocking { sizes: &[384], cuts: &[], width, arrangement: Arrangement::Clustered })?;
    let dead = |row: u32| at(row) / SHEET_ROWS != 1;
    let part = thinned(stock.parts.first().ok_or("part")?, dead);
    let merging = folded(&stock, &[&part])?;
    assert_eq!(sizing(&merging.opened), Sizing { rows: 128, clustered: false });
    let expected = living(stock.codes.first().ok_or("codes")?, width, dead);
    assert_eq!(merging.opened.codes(stock.rig.io(), 0..128)?, expected);
    let signs: Vec<u8> = expected.chunks(at(width)).flat_map(positive).collect();
    assert_eq!(merging.opened.bits(stock.rig.io(), 0..128)?, signs);
    Ok(())
}

#[test]
fn a_clustered_source_that_is_mostly_dead_merges_into_a_plain_file_with_its_signs() -> Tested {
    assert_mostly_dead(16)
}

#[test]
fn a_clustered_source_whose_width_is_no_multiple_of_8_still_merges_into_a_plain_file() -> Tested {
    assert_mostly_dead(20)
}

struct Selection {
    skip: usize,
    take: usize,
}

fn joined(stock: &Stock, chosen: &Selection, span: Extent) -> Result<Vectors, Box<dyn std::error::Error>> {
    let part = stock.parts.first().ok_or("part")?;
    let files = part.vectors.iter().skip(chosen.skip).take(chosen.take);
    let name = vector_name(part.opened.id, stock.collection.fresh());
    join(&stock.collection, &part.holding(files.cloned().collect()), &name, span)?;
    Ok(Vectors::open(stock.rig.io(), &Path::new(FOLDER).join(&name), 1)?)
}

#[test]
fn files_that_cover_a_whole_segment_of_8192_rows_join_into_a_clustered_file() -> Tested {
    let plain = Stocking { sizes: &[8_192], cuts: &[3_000], width: 8, arrangement: Arrangement::Plain };
    let stock = stocked(plain)?;
    let opened = joined(&stock, &Selection { skip: 0, take: 2 }, Extent { first: 0, rows: 8_192, width: 8 })?;
    assert_eq!(sizing(&opened), Sizing { rows: 8_192, clustered: true });
    assert_eq!(opened.codes(stock.rig.io(), 0..8_192)?, stock.codes.concat());
    Ok(())
}

#[test]
fn a_file_over_part_of_a_segment_is_joined_plain_however_many_rows_it_holds() -> Tested {
    let plain = Stocking { sizes: &[8_400], cuts: &[100], width: 8, arrangement: Arrangement::Plain };
    let stock = stocked(plain)?;
    let opened = joined(&stock, &Selection { skip: 1, take: 1 }, Extent { first: 100, rows: 8_300, width: 8 })?;
    assert_eq!(sizing(&opened), Sizing { rows: 8_300, clustered: false });
    assert_eq!(opened.first(), 100);
    let expected = stock.codes.concat();
    assert_eq!(opened.codes(stock.rig.io(), 0..8_300)?, expected.get(800..).ok_or("codes")?);
    Ok(())
}

pub(crate) fn blanked(seeded: &mut Seeded, rows: usize) -> Vec<u8> {
    let mut codes = seeded.bytes(rows.saturating_mul(8));
    codes.chunks_mut(8).skip(2).step_by(5).for_each(|code| code.fill(0));
    codes
}

pub(crate) fn zeros(codes: &[u8]) -> Vec<u32> {
    (0_u32..).zip(codes.chunks(8)).filter(|(_, code)| **code == [0; 8]).map(|(row, _)| row).collect()
}

fn blanks(stock: &Stock, opened: Vectors) -> Option<Vec<u32>> {
    Some(vectorless(&stock.parts.first()?.holding(vec![Arc::new(opened)])).collect())
}

fn assert_zeros_carried(sizes: [u32; 2], arrangement: Arrangement, merged: &Sizing) -> Tested {
    let mut seeded = Seeded::new(47);
    let codes: Vec<Vec<u8>> = sizes.iter().map(|rows| blanked(&mut seeded, at(*rows))).collect();
    let stock = stocked_with(Stocking { sizes: &sizes, cuts: &[], width: 8, arrangement }, codes)?;
    let merging = folded(&stock, &stock.parts.iter().collect::<Vec<&Part>>())?;
    let rows = merged.rows;
    assert_eq!(sizing(&merging.opened), *merged);
    assert_eq!(merging.opened.codes(stock.rig.io(), 0..rows)?, stock.codes.concat());
    assert_eq!(merging.opened.bits(stock.rig.io(), 0..rows)?, positive(&stock.codes.concat()));
    assert_eq!(blanks(&stock, merging.opened), Some(zeros(&stock.codes.concat())));
    Ok(())
}

#[test]
fn rows_of_zeros_are_carried_unchanged_by_a_merge_of_plain_files() -> Tested {
    assert_zeros_carried([300, 100], Arrangement::Plain, &Sizing { rows: 400, clustered: false })
}

#[test]
fn rows_of_zeros_are_carried_unchanged_by_a_merge_of_plain_files_into_a_clustered_one() -> Tested {
    assert_zeros_carried([5_000, 3_300], Arrangement::Plain, &Sizing { rows: 8_300, clustered: true })
}

#[test]
fn rows_of_zeros_are_carried_unchanged_by_a_merge_of_clustered_files() -> Tested {
    assert_zeros_carried([300, 100], Arrangement::Clustered, &Sizing { rows: 400, clustered: false })
}

#[test]
fn rows_of_zeros_are_carried_unchanged_by_a_merge_of_clustered_files_into_a_clustered_one() -> Tested {
    assert_zeros_carried([5_000, 3_300], Arrangement::Clustered, &Sizing { rows: 8_300, clustered: true })
}

#[test]
fn rows_of_zeros_are_carried_unchanged_by_a_join_of_two_halves() -> Tested {
    let codes = vec![blanked(&mut Seeded::new(48), 8_192)];
    let halves = Stocking { sizes: &[8_192], cuts: &[3_000], width: 8, arrangement: Arrangement::Plain };
    let stock = stocked_with(halves, codes)?;
    let opened = joined(&stock, &Selection { skip: 0, take: 2 }, Extent { first: 0, rows: 8_192, width: 8 })?;
    assert_eq!(opened.codes(stock.rig.io(), 0..8_192)?, stock.codes.concat());
    assert_eq!(blanks(&stock, opened), Some(zeros(&stock.codes.concat())));
    Ok(())
}
