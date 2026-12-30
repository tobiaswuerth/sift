use std::sync::Arc;
use std::time::Duration;

use sift_core::num::{at, thin};
use sift_encode::Encoder;
use sift_index::residue::residue;
use sift_index::vectors::{Clustering, Extent, code, coded, head, stride};
use sift_sched::pool::Pool;
use sift_search::answer::{Answer, Learned, Offer, Request, Scope};
use sift_search::search;
use sift_store::container::{Packed, Tagged, packed};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;

use crate::clustering::{Plain, refiled};

type Tested = Result<(), Box<dyn std::error::Error>>;

const WIDE: u32 = 8;
const NARROW: u32 = 4;
const CROWDED_ROWS: u32 = 600_000;
const MOST_RESCORED: u32 = 3_200;

pub(crate) struct Filing {
    pub(crate) width: u32,
    pub(crate) short: u32,
    pub(crate) own: f32,
    pub(crate) codes: Vec<u8>,
    pub(crate) centres: Vec<u8>,
    pub(crate) starts: Vec<u32>,
}

pub(crate) fn aliasing() -> Arc<dyn Encoder> {
    Arc::new(Fake::with("model", Manner::aliased(&[["automobile", "car"]])))
}

pub(crate) fn beginning(codes: &[u8], width: u32) -> Vec<u8> {
    let kept: Vec<f32> = codes.iter().take(at(width)).map(|value| f32::from(value.cast_signed())).collect();
    code(&kept).into_iter().map(i8::cast_unsigned).collect()
}

fn whole(codes: &[u8], width: u32, short: u32) -> Filing {
    let codes = beginning(codes, width);
    let own = residue(&codes, &codes, at(short)).own;
    Filing { width, short, own, centres: codes.clone(), codes, starts: vec![0, 1] }
}

fn blank(rows: u32, width: u32, nearness: f32, centre: Vec<u8>) -> Filing {
    let codes = vec![0; at(rows).saturating_mul(at(width))];
    Filing { width, short: width, own: nearness.recip(), codes, centres: centre, starts: vec![0, rows] }
}

pub(crate) fn held(kit: Kit, filing: impl Fn(&[u8]) -> Filing) -> Result<Kit, Box<dyn std::error::Error>> {
    rewritten(kit, |codes| {
        let Filing { width, short, own, codes, centres, starts } = filing(codes);
        let rows = thin(codes.len().checked_div(at(width)).unwrap_or_default());
        let clusters = thin(starts.len()).saturating_sub(1);
        let head = head(Extent { first: 0, rows, width }, Clustering { clusters, short });
        let starts: Vec<u8> = starts.into_iter().flat_map(u32::to_le_bytes).collect();
        let member = |row: u32| [row.to_le_bytes(), 0.0_f32.to_le_bytes(), own.to_le_bytes()].concat();
        let members: Vec<u8> = (0..rows).flat_map(member).collect();
        let signs = vec![0; at(rows).saturating_mul(stride(short))];
        let sections = [
            Tagged { tag: "head", bytes: &head },
            Tagged { tag: "centres", bytes: &centres },
            Tagged { tag: "starts", bytes: &starts },
            Tagged { tag: "members", bytes: &members },
            Tagged { tag: "signs", bytes: &signs },
            Tagged { tag: "codes", bytes: &codes },
        ];
        packed(&sections)
    })
}

fn rewritten(kit: Kit, written: impl Fn(&[u8]) -> Packed) -> Result<Kit, Box<dyn std::error::Error>> {
    kit.tree.put("car.md", "car");
    kit.sync()?;
    encode(&kit, &aliasing(), Duration::from_secs(60))?;
    refiled(&kit, |Plain { collection, name, codes, .. }| {
        let packed = written(codes);
        let mut draft = collection.files().draft(name)?;
        draft.append(&packed.bytes)?;
        draft.seal()?;
        Ok(packed.imprint)
    })?;
    Ok(kit)
}

fn across(pool: &Pool, kits: &[(&str, &Kit)]) -> Result<Answer, Box<dyn std::error::Error>> {
    let scopes: Vec<Scope> = kits
        .iter()
        .map(|(name, kit)| Scope { name: (*name).to_owned(), collection: Arc::clone(&kit.collection) })
        .collect();
    let learned = Learned { meaning: Offer::Ready(aliasing()), ranking: Offer::Off, ..Learned::default() };
    Ok(search(pool, &scopes, &Request::one("automobile", 2_000), &learned)?)
}

fn both(crowded: &Kit, best: &Kit) -> Result<Answer, Box<dyn std::error::Error>> {
    across(&best.pool, &[("crowded", crowded), ("best", best)])
}

fn crowd(rows: u32) -> Result<Kit, Box<dyn std::error::Error>> {
    held(Kit::new()?, |codes| blank(rows, NARROW, 0.5, beginning(codes, NARROW)))
}

fn unranked(rows: u32) -> Result<Kit, Box<dyn std::error::Error>> {
    held(Kit::new()?, |_| blank(rows, NARROW, 0.5, vec![0; at(NARROW)]))
}

fn swept_whole(rows: u32) -> Result<Kit, Box<dyn std::error::Error>> {
    let span = Extent { first: 0, rows, width: NARROW };
    rewritten(Kit::new()?, |_| coded(span, &vec![0; at(rows).saturating_mul(at(NARROW))]))
}

fn assert_met(crowded: &Kit, other: &Kit) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let best = held(Kit::new()?, |codes| whole(codes, NARROW, NARROW))?;
    let answer = across(&best.pool, &[("crowded", crowded), ("best", &best), ("other", other)])?;
    assert_eq!(answer.partial, None);
    Ok(answer.hits.into_iter().map(|hit| hit.at).collect())
}

fn mostly(codes: &[u8]) -> Vec<u8> {
    let square = |value: u8| u32::from(value.cast_signed().unsigned_abs()).pow(2);
    let all: u32 = codes.iter().map(|value| square(*value)).sum();
    let mut strongest: Vec<u8> = codes.to_vec();
    strongest.sort_by_key(|value| std::cmp::Reverse(square(*value)));
    let mut sum = 0_u32;
    let least = strongest.into_iter().map(square).find(|value| {
        sum = sum.saturating_add(*value);
        sum.saturating_mul(10) >= all.saturating_mul(6)
    });
    codes.iter().map(|value| if Some(square(*value)) >= least { *value } else { 0 }).collect()
}

#[test]
fn the_nearest_cluster_is_read_first_whatever_the_width_of_its_vectors() -> Tested {
    let crowded = held(Kit::new()?, |codes| blank(CROWDED_ROWS, WIDE, 1.0, mostly(&beginning(codes, WIDE))))?;
    let best = held(Kit::new()?, |codes| whole(codes, NARROW, NARROW))?;
    let answer = both(&crowded, &best)?;
    let places: Vec<&str> = answer.hits.iter().map(|hit| hit.at.as_str()).collect();
    assert_eq!((places, answer.partial), (vec!["best/car.md:1-1"], None));
    Ok(())
}

#[test]
fn a_guess_from_the_beginning_of_a_vector_is_on_the_scale_of_one_from_a_whole_vector() -> Tested {
    let crowded = held(Kit::new()?, |codes| blank(MOST_RESCORED, NARROW, 0.95, beginning(codes, NARROW)))?;
    let best = held(Kit::new()?, |codes| whole(codes, WIDE, NARROW))?;
    let answer = both(&crowded, &best)?;
    let places: Vec<&str> = answer.hits.iter().map(|hit| hit.at.as_str()).collect();
    assert_eq!((places, answer.partial), (vec!["best/car.md:1-1"], None));
    Ok(())
}

#[test]
fn a_store_of_no_more_rows_than_the_entries_read_is_read_to_the_row_that_ranks_last() -> Tested {
    let best = held(Kit::new()?, |codes| whole(codes, NARROW, NARROW))?;
    let answer = both(&crowd(19_999)?, &best)?;
    let places: Vec<&str> = answer.hits.iter().map(|hit| hit.at.as_str()).collect();
    assert_eq!((places, answer.partial), (vec!["best/car.md:1-1"], None));
    Ok(())
}

#[test]
fn the_rows_of_all_segments_filed_by_clusters_are_counted_together_for_the_entries_read() -> Tested {
    let rest = |crowded: u32| unranked(249_000 - 1 - crowded);
    let within = assert_met(&crowd(35_214)?, &rest(35_214)?)?;
    let beyond = assert_met(&crowd(35_215)?, &rest(35_215)?)?;
    assert_eq!((within, beyond), (vec!["best/car.md:1-1".to_owned()], Vec::new()));
    Ok(())
}

#[test]
fn the_rows_of_a_segment_scanned_whole_are_not_counted_for_the_entries_read() -> Tested {
    let scanned = swept_whole(249_000)?;
    let within = assert_met(&crowd(19_999)?, &scanned)?;
    let beyond = assert_met(&crowd(20_000)?, &scanned)?;
    assert_eq!((within, beyond), (vec!["best/car.md:1-1".to_owned()], Vec::new()));
    Ok(())
}
