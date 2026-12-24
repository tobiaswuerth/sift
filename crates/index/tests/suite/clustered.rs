use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use sift_core::num::{at, thin};
use sift_core::rows::RowSet;
use sift_core::wire::Writer;
use sift_index::clustered::clusterable;
use sift_index::collection::Collection;
use sift_index::scan::{Near, Sought};
use sift_index::stream::{Allowance, Pouring, Sink, write};
use sift_index::vectors::{Clustering, Extent, Vectors, alike, code};
use sift_store::container::Imprint;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::seeded::Seeded;

use crate::rig::{FOLDER, Rig, Tested, nearest};
use crate::vectors::unit;

const SCRATCH: &str = "scratch.vec";
const LEAF: u32 = 64;
const MEMBER: usize = 12;
const CLUSTERED_TAGS: [&str; 6] = ["head", "centres", "starts", "members", "signs", "codes"];

pub(crate) struct Laid<'a> {
    pub(crate) collection: &'a Collection,
    pub(crate) span: Extent,
    pub(crate) codes: &'a [u8],
    pub(crate) allowance: Allowance,
}

pub(crate) fn laid(rig: &Rig, path: &Path, laid: &Laid<'_>) -> Result<Imprint, Failure> {
    let collection = laid.collection;
    let files = collection.files();
    let width = at(laid.span.width).max(1);
    let pour = |mut sink: &mut Sink<'_>| laid.codes.chunks_exact(width).try_for_each(&mut sink);
    let pouring = Pouring { collection, io: rig.io(), name: SCRATCH, span: laid.span, allowance: laid.allowance };
    let imprint = write(&pouring, &pour)?.imprint;
    files.promote(SCRATCH)?;
    rig.files.rename(&Path::new(FOLDER).join(SCRATCH), path)?;
    Ok(imprint)
}

pub(crate) fn clustered_in(
    rig: &Rig,
    collection: &Collection,
    name: &str,
    vectors: &[Vec<f32>],
) -> Result<(), Failure> {
    let width = thin(vectors.first().map_or(1, Vec::len));
    let codes: Vec<u8> = vectors.iter().flat_map(|vector| code(vector)).map(i8::cast_unsigned).collect();
    let span = Extent { first: 0, rows: thin(vectors.len()), width };
    laid(rig, Path::new(name), &Laid { collection, span, codes: &codes, allowance: Allowance::default() }).map(|_| ())
}

pub(crate) fn clustered(rig: &Rig, name: &str, vectors: &[Vec<f32>]) -> Result<Vectors, Failure> {
    clustered_in(rig, &rig.collection()?, name, vectors)?;
    Vectors::open(rig.io(), Path::new(name), 1)
}

pub(crate) fn topical(seeded: &mut Seeded, rows: usize, width: usize) -> Vec<Vec<f32>> {
    let topics: Vec<Vec<f32>> = (0..40).map(|_| unit(seeded, width)).collect();
    let near =
        |topic: &Vec<f32>, noise: Vec<f32>| topic.iter().zip(noise).map(|(base, off)| base + off / 3.0).collect();
    (0..rows).map(|row| near(topics.get(row % 40).unwrap_or(&Vec::new()), unit(seeded, width))).collect()
}

fn numbers(bytes: &[u8]) -> Vec<u32> {
    bytes.as_chunks::<4>().0.iter().map(|four| u32::from_le_bytes(*four)).collect()
}

fn section(rig: &Rig, name: &str, tag: &str) -> Result<Vec<u8>, Failure> {
    Ok(rig.sections(name, &[tag])?.into_iter().next().map_or_default(|held| held.1))
}

#[test]
fn every_row_lies_in_exactly_one_cluster_of_at_most_64_rows() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(11);
    let all: Vec<Vec<f32>> = (0..3_000).map(|_| unit(&mut seeded, 32)).collect();
    let opened = clustered(&rig, "many", &all)?;
    let Clustering { clusters, short } = opened.clustering();
    let starts = numbers(&section(&rig, "many", "starts")?);
    let sizes: Vec<u32> = starts.iter().zip(starts.iter().skip(1)).map(|(start, end)| end - start).collect();
    assert_eq!((short, thin(sizes.len()), sizes.iter().sum::<u32>()), (32, clusters, 3_000));
    assert_eq!(sizes.iter().filter(|size| **size == 0 || **size > LEAF).count(), 0);
    assert_eq!(section(&rig, "many", "centres")?.len(), sizes.len().saturating_mul(32));
    let members = section(&rig, "many", "members")?;
    let rows: BTreeSet<u32> =
        members.chunks(MEMBER).map(|record| numbers(record).first().copied().unwrap_or(0)).collect();
    assert_eq!((members.len(), rows.len(), rows.last().copied()), (3_000 * MEMBER, 3_000, Some(2_999)));
    Ok(())
}

#[test]
fn a_probe_that_may_read_every_cluster_finds_what_the_codes_rank_best() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(5);
    let all = topical(&mut seeded, 3_000, 128);
    let query = all.get(1_234).ok_or("a row")?.clone();
    let opened = clustered(&rig, "small", &all)?;
    let mut reference: Vec<Near> =
        (0_u32..).zip(&all).map(|(row, vector)| Near { row, score: alike(&query, &code(vector)) }).collect();
    reference.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.row.cmp(&other.row)));
    let nothing = RowSet::empty(3_000);
    let found = nearest(rig.io(), &opened, &Sought { query: &query, keep: 10, barred: &nothing }, &mut || false)?;
    assert!(found.whole);
    assert_eq!(found.found, reference.get(..10).unwrap_or_default());
    Ok(())
}

#[test]
fn a_probe_of_9000_rows_finds_the_20_planted_near_the_question() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(23);
    let query = unit(&mut seeded, 16);
    let mut all: Vec<Vec<f32>> = (0..9_000).map(|_| unit(&mut seeded, 16)).collect();
    let planted: Vec<u32> = (0..20).map(|number| 449 * number + 17).collect();
    for row in &planted {
        let near: Vec<f32> =
            query.iter().zip(unit(&mut seeded, 16)).map(|(asked, noise)| asked + noise / 16.0).collect();
        all.get_mut(usize::try_from(*row)?).ok_or("a row")?.clone_from(&near);
    }
    let opened = clustered(&rig, "large", &all)?;
    let nothing = RowSet::empty(9_000);
    let found = nearest(rig.io(), &opened, &Sought { query: &query, keep: 20, barred: &nothing }, &mut || false)?;
    let mut rows: Vec<u32> = found.found.iter().map(|near| near.row).collect();
    rows.sort_unstable();
    assert_eq!(rows, planted);
    Ok(())
}

#[derive(Debug, PartialEq)]
struct Roster {
    sizes: Vec<u32>,
    rows: Vec<u32>,
    centres: usize,
}

fn roster(rig: &Rig, name: &str) -> Result<Roster, Failure> {
    let starts = numbers(&section(rig, name, "starts")?);
    let sizes = starts.iter().zip(starts.iter().skip(1)).map(|(start, end)| end.saturating_sub(*start)).collect();
    let members = section(rig, name, "members")?;
    let mut rows: Vec<u32> =
        members.chunks(MEMBER).map(|record| numbers(record).first().copied().unwrap_or(0)).collect();
    rows.sort_unstable();
    Ok(Roster { sizes, rows, centres: section(rig, name, "centres")?.len() })
}

#[test]
fn a_clustered_file_of_no_rows_opens_as_an_empty_plain_file() -> Tested {
    let rig = Rig::new();
    let opened = clustered(&rig, "none", &[])?;
    assert_eq!((opened.rows(), opened.clustering()), (0, Clustering::default()));
    assert_eq!(opened.codes(rig.io(), 0..0)?, Vec::<u8>::new());
    assert_eq!(opened.bits(rig.io(), 0..0)?, Vec::<u8>::new());
    Ok(())
}

#[test]
fn up_to_64_rows_make_one_cluster() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(3);
    for rows in [1_u32, LEAF] {
        let all: Vec<Vec<f32>> = (0..rows).map(|_| unit(&mut seeded, 16)).collect();
        let name = format!("one-{rows}");
        let opened = clustered(&rig, &name, &all)?;
        assert_eq!(opened.clustering(), Clustering { clusters: 1, short: 16 }, "{rows} rows");
        let expected = Roster { sizes: vec![rows], rows: (0..rows).collect(), centres: 16 };
        assert_eq!(roster(&rig, &name)?, expected, "{rows} rows");
    }
    Ok(())
}

#[test]
fn a_65th_row_makes_a_second_cluster() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(4);
    let all: Vec<Vec<f32>> = (0..65).map(|_| unit(&mut seeded, 16)).collect();
    let opened = clustered(&rig, "two", &all)?;
    let filed = roster(&rig, "two")?;
    assert_eq!(opened.clustering(), Clustering { clusters: 2, short: 16 });
    assert_eq!((filed.sizes.len(), filed.sizes.iter().sum::<u32>(), filed.centres), (2, 65, 32));
    assert_eq!(filed.sizes.iter().filter(|size| **size == 0 || **size > LEAF).count(), 0);
    assert_eq!(filed.rows, (0..65).collect::<Vec<u32>>());
    Ok(())
}

#[test]
fn the_short_signs_stop_at_512_bits_while_the_centres_keep_the_whole_width() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(6);
    let all: Vec<Vec<f32>> = (0..200).map(|_| unit(&mut seeded, 600)).collect();
    let opened = clustered(&rig, "broad", &all)?;
    let Clustering { clusters, short } = opened.clustering();
    let filed = roster(&rig, "broad")?;
    assert_eq!((short, filed.centres), (512, filed.sizes.len().saturating_mul(600)));
    assert_eq!(thin(filed.sizes.len()), clusters);
    assert_eq!(section(&rig, "broad", "signs")?.len(), 200 * 64);
    Ok(())
}

#[test]
fn a_whole_segment_is_clustered_from_8192_rows_on() {
    let asked = [0, 8_191, 8_192, 131_073, u32::MAX].map(clusterable);
    assert_eq!(asked, [false, false, true, true, true]);
}

pub(crate) fn positive(row: &[u8]) -> Vec<u8> {
    let byte = |eight: &[u8]| {
        let set = eight.iter().enumerate().filter(|(_, value)| value.cast_signed() > 0);
        set.fold(0_u8, |held, (place, _)| held | (1 << place))
    };
    row.chunks(8).map(byte).collect()
}

fn assert_stored(width: usize) -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(9);
    let all: Vec<Vec<f32>> = (0..100).map(|_| unit(&mut seeded, width)).collect();
    let opened = clustered(&rig, "stored", &all)?;
    let codes: Vec<u8> = all.iter().flat_map(|vector| code(vector)).map(i8::cast_unsigned).collect();
    assert_eq!(opened.codes(rig.io(), 0..100)?, codes);
    assert_eq!(
        opened.codes(rig.io(), 3..7)?,
        codes.get(width.saturating_mul(3)..width.saturating_mul(7)).ok_or("codes")?
    );
    for (row, own) in (0..).zip(codes.chunks(width)) {
        assert_eq!(opened.codes_of(rig.io(), &[row])?, own, "row {row}");
    }
    let signs: Vec<u8> = codes.chunks(width).flat_map(positive).collect();
    assert_eq!(opened.bits(rig.io(), 0..100)?, signs);
    let each = width.div_ceil(8);
    assert_eq!(opened.bits(rig.io(), 3..7)?, signs.get(each.saturating_mul(3)..each.saturating_mul(7)).ok_or("signs")?);
    Ok(())
}

#[test]
fn a_clustered_file_returns_its_codes_in_row_order_and_their_signs_as_bits() -> Tested {
    assert_stored(16)
}

#[test]
fn the_bits_of_a_clustered_file_are_cut_row_by_row_when_the_width_is_no_multiple_of_8() -> Tested {
    assert_stored(20)
}

fn five_numbers(numbers: [u64; 5]) -> Vec<u8> {
    let mut head = Writer::default();
    for number in numbers {
        head.number(number);
    }
    head.finish()
}

fn refusal(rig: &Rig, name: &str, sections: &[(String, Vec<u8>)]) -> Result<Option<Failure>, Failure> {
    rig.written(name, sections)?;
    Ok(Vectors::open(rig.io(), Path::new(name), 1).err())
}

fn replaced(sections: &[(String, Vec<u8>)], tag: &str, bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let swap = |held: &(String, Vec<u8>)| {
        let kept = if held.0 == tag { bytes.to_vec() } else { held.1.clone() };
        (held.0.clone(), kept)
    };
    sections.iter().map(swap).collect()
}

fn sound(rig: &Rig) -> Result<Vec<(String, Vec<u8>)>, Failure> {
    let mut seeded = Seeded::new(12);
    let all: Vec<Vec<f32>> = (0..100).map(|_| unit(&mut seeded, 16)).collect();
    clustered(rig, "sound", &all)?;
    rig.sections("sound", &CLUSTERED_TAGS)
}

#[test]
fn a_section_of_a_clustered_file_that_is_a_byte_short_or_long_is_refused() -> Tested {
    let rig = Rig::new();
    let held = sound(&rig)?;
    for (tag, bytes) in &held {
        let mut longer = bytes.clone();
        longer.push(0);
        let shorter = bytes.get(..bytes.len().saturating_sub(1)).ok_or("bytes")?;
        for (name, changed) in [(format!("short-{tag}"), shorter), (format!("long-{tag}"), longer.as_slice())] {
            let refused = refusal(&rig, &name, &replaced(&held, tag, changed))?;
            assert_eq!(refused, Some(Failure::Damaged(PathBuf::from(&name))), "{name}");
        }
    }
    Ok(())
}

#[test]
fn a_clustered_head_whose_short_signs_or_first_row_cannot_be_is_refused() -> Tested {
    let rig = Rig::new();
    let held = sound(&rig)?;
    let clusters = u64::try_from(section(&rig, "sound", "centres")?.len() / 16)?;
    let kept = replaced(&held, "head", &five_numbers([0, 100, 16, clusters, 16]));
    assert_eq!(refusal(&rig, "kept", &kept)?, None);
    let moved = replaced(&held, "head", &five_numbers([1, 100, 16, clusters, 16]));
    assert_eq!(refusal(&rig, "moved", &moved)?, Some(Failure::Damaged(PathBuf::from("moved"))));
    let unsigned = replaced(&held, "head", &five_numbers([0, 100, 16, clusters, 0]));
    let emptied = replaced(&unsigned, "signs", &[]);
    assert_eq!(refusal(&rig, "emptied", &emptied)?, Some(Failure::Damaged(PathBuf::from("emptied"))));
    let wider = replaced(&held, "head", &five_numbers([0, 100, 16, clusters, 17]));
    let resized = replaced(&wider, "signs", &[0; 300]);
    assert_eq!(refusal(&rig, "wider", &resized)?, Some(Failure::Damaged(PathBuf::from("wider"))));
    Ok(())
}

#[test]
fn a_head_that_counts_short_signs_but_no_clusters_is_refused() -> Tested {
    let rig = Rig::new();
    for (name, short, refused) in [("plain", 0, false), ("signed", 8, true)] {
        let sections = [
            ("head".to_owned(), five_numbers([0, 2, 16, 0, short])),
            ("bits".to_owned(), vec![0; 4]),
            ("codes".to_owned(), vec![0; 32]),
        ];
        let expected = refused.then(|| Failure::Damaged(PathBuf::from(name)));
        assert_eq!(refusal(&rig, name, &sections)?, expected, "{name}");
    }
    Ok(())
}

#[test]
fn starts_and_members_that_point_outside_the_file_are_refused_as_damaged_by_a_probe() -> Tested {
    let rig = Rig::new();
    let held = sound(&rig)?;
    let starts = section(&rig, "sound", "starts")?;
    let past: Vec<u8> = starts.as_chunks::<4>().0.iter().flat_map(|_| 1_000_u32.to_le_bytes()).collect();
    let mut falling = past.clone();
    falling.last_chunk_mut::<4>().ok_or("starts")?.copy_from_slice(&0_u32.to_le_bytes());
    let mut strangers = section(&rig, "sound", "members")?;
    for record in strangers.chunks_mut(MEMBER) {
        record.get_mut(..4).ok_or("record")?.copy_from_slice(&u32::MAX.to_le_bytes());
    }
    let nothing = RowSet::empty(100);
    let sought = Sought { query: &[1.0; 16], keep: 5, barred: &nothing };
    for (name, tag, bytes) in [("past", "starts", past), ("falling", "starts", falling), ("far", "members", strangers)]
    {
        rig.written(name, &replaced(&held, tag, &bytes))?;
        let opened = Vectors::open(rig.io(), Path::new(name), 1)?;
        let probed = nearest(rig.io(), &opened, &sought, &mut || false).map(|found| found.found);
        assert_eq!(probed, Err(Failure::Damaged(PathBuf::from(name))), "{name}");
    }
    Ok(())
}
