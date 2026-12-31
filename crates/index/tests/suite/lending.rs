use std::path::Path;
use std::sync::Arc;

use sift_core::query::MOST_TERMS;
use sift_core::rows::RowSet;
use sift_index::best::{Found, Seeking, Wanted, best_read};
use sift_index::words::{Survey, Words};
use sift_store::cache::{BlockKey, Cache};
use sift_store::container::{BLOCK, Container, Grain, Packer};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_testkit::clock::until;
use sift_testkit::memory::stalled_read;

use crate::leaving::{Asked, Terms, asked, plainly, ranged, rated, stored, terms};
use crate::narrowed_stores::{Drawn, SPREAD, WEIGHTS, drawn};
use crate::rig::{LEX_TAGS, Rig, Tested};
use crate::searching::pairs;
use crate::sweeping::bounded;

type Counted = Result<u64, Box<dyn std::error::Error>>;

const RANGE_ROWS: u32 = 128;
const RANGE_BYTES: u64 = 256;
const LONG_RANGES: u32 = 600;
const LONG_ROWS: u32 = LONG_RANGES * RANGE_ROWS;
const BLOCK_RANGES: u32 = 256;
const MAGIC_BYTES: u64 = 8;
const CACHE_AND_TEST: usize = 2;
const BOTH: [Asked; 2] = [asked("alpha", 4.0), asked("beta", 1.0)];

const fn one_and_all(range: u32, offset: u32) -> Terms {
    if range == 0 && offset == 0 { &[("alpha", 9), ("beta", 7)] } else { &[("beta", 7)] }
}

fn long(rig: &Rig, path: &str, held: &dyn Fn(u32, u32) -> Terms) -> Result<Words, Failure> {
    stored(rig, path, LONG_RANGES, &|range, offset| held(range, offset).to_vec())
}

#[test]
fn a_ranking_copies_no_entries_out_of_the_cache_but_those_of_a_range_that_lies_in_two_blocks() -> Tested {
    let rig = Rig::new();
    let words = long(&rig, "long.lex", &one_and_all)?;
    let answered = ranged(&rig, &words, &BOTH, &RowSet::empty(LONG_ROWS), usize::MAX)?;
    let read = answered.read;
    assert_eq!((answered.found.len(), read.postings), (76_800, 76_801));
    assert_eq!((read.copied, read.reads), (2 * RANGE_BYTES, 1 + 5));
    Ok(())
}

#[test]
fn ranges_that_end_and_begin_at_the_edge_of_a_block_are_decoded_where_they_lie() -> Tested {
    let rig = Rig::new();
    let words = long(&rig, "even.lex", &|range, _| if range % 2 == 0 { &[("alpha", 9)] } else { &[("alpha", 3)] })?;
    let (question, barred) = ([asked("alpha", 1.0)], RowSet::empty(LONG_ROWS));
    let answered = ranged(&rig, &words, &question, &barred, usize::MAX)?;
    let plain = plainly(&rig, &words, &question, &barred, usize::MAX)?;
    assert_eq!(pairs(&answered.found), pairs(&plain));
    assert_eq!((answered.read.copied, answered.read.postings), (0, u64::from(LONG_ROWS)));
    Ok(())
}

#[test]
fn a_list_of_one_entry_is_found_in_the_last_and_in_the_first_bytes_of_a_block() -> Tested {
    let rig = Rig::new();
    let words = stored(&rig, "single.lex", BLOCK_RANGES, &|range, offset| match (range, offset) {
        (0, 5) => vec![("beta", 7)],
        (9, 9) => vec![("alpha", 1), ("gamma", 8)],
        _ => vec![("alpha", 1)],
    })?;
    let question = [asked("beta", 1.0), asked("gamma", 1.0)];
    let answered = ranged(&rig, &words, &question, &RowSet::empty(BLOCK_RANGES * RANGE_ROWS), 10)?;
    assert_eq!(pairs(&answered.found), [(9 * RANGE_ROWS + 9, 8.0_f64.to_bits()), (5, 7.0_f64.to_bits())]);
    assert_eq!((answered.read.copied, answered.read.reads, answered.read.postings), (0, 2, 2));
    let hits = rig.sections("single.lex", &["hits"])?.pop().ok_or("the entries")?.1;
    let edge = usize::try_from(BLOCK)?;
    assert_eq!(hits.get(edge - 2..edge + 2), Some(&[5, 7, 9, 8][..]));
    Ok(())
}

#[test]
fn a_range_read_by_itself_is_counted_as_copied_and_a_list_held_whole_is_ranked_without_a_count() -> Tested {
    let rig = Rig::new();
    let words = long(&rig, "long.lex", &one_and_all)?;
    let (alone, ranking) = (Survey::default(), Survey::default());
    let list = words.bounds(rig.io(), "beta", &Survey::default())?.ok_or("the list")?;
    list.range(rig.io(), list.heads.first().ok_or("a range")?, &alone)?;
    let read = alone.surveyed();
    assert_eq!((read.copied, read.bytes, read.postings, read.reads), (RANGE_BYTES, RANGE_BYTES, 128, 1));
    let whole = [Wanted { list: words.list(rig.io(), "beta")?.ok_or("the list")?, rarity: 1.0 }];
    let found = best_read(&Seeking { io: rig.io(), survey: &ranking }, &whole, &RowSet::empty(LONG_ROWS), 10)?;
    let ranked = ranking.surveyed();
    let counted = [ranked.copied, ranked.bytes, ranked.postings, ranked.reads];
    assert_eq!((found.len(), counted), (10, [0; 4]));
    Ok(())
}

struct Shelf {
    cache: Cache,
    file: u64,
    hits: u64,
}

impl Shelf {
    fn holding(rig: &Rig, path: &str, blocks: u64) -> Result<Self, Failure> {
        let room = blocks.saturating_mul(BLOCK);
        let container = Container::open(rig.io(), Path::new(path))?;
        let hits = container.length("rows").saturating_add(MAGIC_BYTES);
        let shelf = Self { cache: Cache::new(room), file: container.imprint().identity, hits };
        container.read(Io { cache: &shelf.cache, ..rig.io() }, "hits", 0..room)?;
        Ok(shelf)
    }

    fn borrowers(&self) -> Vec<Option<usize>> {
        let key =
            |block: u64| BlockKey { file: self.file, block: self.hits.saturating_add(block.saturating_mul(BLOCK)) };
        let borrowers = |held: Arc<[u8]>| Arc::strong_count(&held).saturating_sub(CACHE_AND_TEST);
        (0..5).map(|block| self.cache.get(key(block)).map(borrowers)).collect()
    }

    fn crowd(&self) {
        let foreign = |block: u64| BlockKey { file: !self.file, block };
        (0..5).for_each(|block| self.cache.put(foreign(block), &vec![0; 64 << 10].into()));
    }
}

fn ranked_beside(
    rig: &Rig,
    shelf: &Shelf,
    wanted: &[Wanted],
    beside: impl FnOnce(),
) -> Result<Vec<Found>, Box<dyn std::error::Error>> {
    let stall = stalled_read(&rig.files.faults, "both.lex");
    let io = Io { cache: &shelf.cache, ..rig.io() };
    let rank = || best_read(&Seeking { io, survey: &Survey::default() }, wanted, &RowSet::empty(LONG_ROWS), usize::MAX);
    let found = std::thread::scope(|scope| {
        let ranking = scope.spawn(rank);
        until(|| stall.met() || ranking.is_finished());
        beside();
        stall.end();
        ranking.join()
    });
    Ok(found.map_err(|_broke| "the ranking broke off")??)
}

fn both_long(rig: &Rig) -> Result<Vec<Wanted>, Failure> {
    let words = long(rig, "both.lex", &|_, _| &[("alpha", 9), ("beta", 7)])?;
    Ok(rated(bounded(&words, LONG_ROWS, rig.io(), &terms(&BOTH), &Survey::default())?, &BOTH))
}

#[test]
fn a_ranking_borrows_one_block_for_each_word_at_a_time_and_gives_all_back_at_its_end() -> Tested {
    let rig = Rig::new();
    let wanted = both_long(&rig)?;
    let shelf = Shelf::holding(&rig, "both.lex", 4)?;
    let mut borrowed = Vec::new();
    let found = ranked_beside(&rig, &shelf, &wanted, || borrowed = shelf.borrowers())?;
    assert_eq!(borrowed, [Some(0), Some(1), Some(0), Some(1), None]);
    assert_eq!((found.len(), shelf.borrowers().into_iter().flatten().sum::<usize>()), (76_800, 0));
    assert_eq!(u64::try_from(MOST_TERMS)? * BLOCK, 4 << 20);
    Ok(())
}

#[test]
fn a_block_that_leaves_the_cache_while_a_ranking_decodes_it_changes_no_answer() -> Tested {
    let rig = Rig::new();
    let wanted = both_long(&rig)?;
    let calm = best_read(
        &Seeking { io: rig.io(), survey: &Survey::default() },
        &wanted,
        &RowSet::empty(LONG_ROWS),
        usize::MAX,
    )?;
    let shelf = Shelf::holding(&rig, "both.lex", 4)?;
    let mut left = Vec::new();
    let crowded = ranked_beside(&rig, &shelf, &wanted, || {
        shelf.crowd();
        left = shelf.borrowers();
    })?;
    assert_eq!(left, [None; 5]);
    assert_eq!(pairs(&crowded), pairs(&calm));
    Ok(())
}

#[test]
fn damage_in_a_block_that_a_ranking_decodes_in_place_is_told_as_damage() -> Tested {
    let rig = Rig::new();
    let words = long(&rig, "long.lex", &one_and_all)?;
    let container = Container::open(rig.io(), Path::new("long.lex"))?;
    let hits = usize::try_from(MAGIC_BYTES + container.length("rows"))?;
    let (edge, last) = (usize::try_from(BLOCK)?, usize::try_from(container.length("hits"))? - 1);
    let answer = || ranged(&rig, &words, &BOTH, &RowSet::empty(LONG_ROWS), 10).map(|answered| answered.found.len());
    for spot in [0, 3, edge - 1, edge, edge + 300, 2 * edge - 1, last] {
        rig.files.faults.damage(Path::new("long.lex"), hits + spot);
        assert_eq!(answer(), Err(Failure::Damaged("long.lex".into())), "byte {spot}");
        rig.files.faults.damage(Path::new("long.lex"), hits + spot);
        assert_eq!(answer(), Ok(10), "byte {spot}");
    }
    Ok(())
}

fn regrained(rig: &Rig, from: &str, grain: Grain) -> Result<Words, Failure> {
    let path = format!("{grain:?}-{from}");
    let mut packer = Packer::begin(rig.files.create(Path::new(&path))?, "before")?;
    for (tag, bytes) in rig.sections(from, &LEX_TAGS)? {
        packer.section_in(&tag, if tag == "hits" { grain } else { Grain::Coarse })?;
        packer.write(&bytes)?;
    }
    packer.finish()?;
    Ok(rig.opened(&path)?.1)
}

const GRAINS: [Grain; 3] = [Grain::Coarse, Grain::Fine, Grain::Scattered];

fn assert_ranked_alike(rig: &Rig, grained: &[Words], store: &Drawn, question: &[Asked], most: usize) -> Counted {
    let plain = pairs(&plainly(rig, &store.words, question, &store.barred, most)?);
    let mut read = Vec::new();
    for (words, grain) in grained.iter().zip(GRAINS) {
        let answered = ranged(rig, words, question, &store.barred, most)?;
        assert_eq!(pairs(&answered.found), plain, "{grain:?} most {most}");
        read.push(answered.read);
    }
    let [large, small, copies] = read.as_slice() else { return Err("a store of each grain".into()) };
    assert_eq!((small.postings, copies.postings), (large.postings, large.postings), "most {most}");
    assert_eq!((large.copied, copies.copied), (0, large.postings.saturating_mul(2)), "most {most}");
    Ok(small.copied)
}

#[test]
fn made_up_stores_rank_alike_decoded_in_large_blocks_in_small_ones_and_from_copies_alone() -> Tested {
    for (seed, impacts) in [(91, 3), (92, 60), (93, 200)] {
        let rig = Rig::new();
        let store = drawn(&rig, seed, 161, impacts)?;
        let regrained = |grain| regrained(&rig, &format!("{seed}.lex"), grain);
        let grained: Vec<Words> = GRAINS.into_iter().map(regrained).collect::<Result<_, _>>()?;
        let mut joined = Vec::new();
        for weights in WEIGHTS {
            let question: Vec<Asked> =
                SPREAD.iter().zip(weights).map(|((word, _), weight)| asked(word, weight)).collect();
            for most in [1, 10, 200, usize::MAX] {
                joined.push(assert_ranked_alike(&rig, &grained, &store, &question, most)?);
            }
        }
        let most_joined = joined.into_iter().max().ok_or("a ranking")?;
        assert!((1..=16 * RANGE_BYTES).contains(&most_joined), "seed {seed}: {most_joined}");
    }
    Ok(())
}
