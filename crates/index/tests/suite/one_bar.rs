use std::panic::resume_unwind;
use std::sync::Barrier;

use sift_core::rows::RowSet;
use sift_index::bar::Bar;
use sift_index::best::{Found, Seeking, Wanted, best_above};
use sift_index::words::Survey;
use sift_store::failure::Failure;

use crate::leaving::{Asked, Terms, asked, plainly, rated, stored, terms};
use crate::narrowed_stores::{Drawn, SPREAD, WEIGHTS, drawn};
use crate::rig::{Rig, Tested};
use crate::searching::pairs;
use crate::sweeping::bounded;

const MOSTS: [usize; 3] = [1, 10, 200];
const RACES: usize = 60;
const RANGE_ROWS: u32 = 128;

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Placed {
    lack: u64,
    segment: usize,
    row: u32,
}

struct Shard<'a> {
    wanted: Vec<Wanted>,
    barred: &'a RowSet,
    every: Vec<Found>,
}

fn filled(rig: &Rig, path: &str, ranges: u32, held: &dyn Fn(u32, u32) -> Terms) -> Result<Drawn, Failure> {
    let words = stored(rig, path, ranges, &|range, offset| held(range, offset).to_vec())?;
    let rows = ranges.saturating_mul(RANGE_ROWS);
    Ok(Drawn { rows, words, barred: RowSet::empty(rows) })
}

fn store(rig: &Rig, seed: u64, impacts: u32) -> Result<Vec<Drawn>, Failure> {
    let mut full = filled(rig, "full.lex", 2, &|_, _| &[("alpha", 2), ("beta", 1), ("gamma", 3), ("zeta", 2)])?;
    (100..150).for_each(|row| full.barred.insert(row));
    let first = drawn(rig, seed, 9, impacts)?;
    let (again, barred) = (rig.opened(&format!("{seed}.lex"))?.1, first.barred.clone());
    let twin = Drawn { rows: first.rows, words: again, barred };
    let none = filled(rig, "none.lex", 1, &|_, _| &[("omega", 255)])?;
    let (long, short) = (seed.saturating_add(1), seed.saturating_add(2));
    Ok(vec![first, none, drawn(rig, long, 70, impacts)?, full, twin, drawn(rig, short, 1, impacts)?])
}

fn shards<'a>(rig: &Rig, store: &'a [Drawn], question: &[Asked]) -> Result<Vec<Shard<'a>>, Failure> {
    let shard = |one: &'a Drawn| {
        let held = |asked: &&Asked| one.words.held(rig.io(), asked.term) != Ok(0);
        let own: Vec<Asked> = question.iter().filter(held).copied().collect();
        let lists = bounded(&one.words, one.rows, rig.io(), &terms(&own), &Survey::default())?;
        let every = plainly(rig, &one.words, &own, &one.barred, usize::MAX)?;
        Ok(Shard { wanted: rated(lists, &own), barred: &one.barred, every })
    };
    store.iter().map(shard).collect()
}

fn above(rig: &Rig, shard: &Shard<'_>, bar: &Bar, survey: &Survey) -> Result<Vec<Found>, Failure> {
    best_above(&Seeking { io: rig.io(), survey }, &shard.wanted, shard.barred, bar)
}

fn merged<'a>(found: impl Iterator<Item = &'a Vec<Found>>, most: usize) -> Vec<Placed> {
    let placed = |segment: usize, one: &Found| Placed { lack: !one.score.to_bits(), segment, row: one.row };
    let mut all: Vec<Placed> =
        found.enumerate().flat_map(|(segment, rows)| rows.iter().map(move |one| placed(segment, one))).collect();
    all.sort_unstable();
    all.truncate(most);
    all
}

fn assert_in_turn(rig: &Rig, shards: &[Shard<'_>], most: usize, order: &[usize], case: &str) -> Tested {
    let bar = Bar::of(most);
    let mut found: Vec<Vec<Found>> = shards.iter().map(|_| Vec::new()).collect();
    for segment in order {
        let shard = shards.get(*segment).ok_or("a segment")?;
        *found.get_mut(*segment).ok_or("a place")? = above(rig, shard, &bar, &Survey::default())?;
    }
    assert_eq!(merged(found.iter(), most), merged(shards.iter().map(|shard| &shard.every), most), "{case}");
    Ok(())
}

fn assert_segments_in_any_order_answer_as_every_row(seed: u64, impacts: u32) -> Tested {
    let rig = Rig::new();
    let store = store(&rig, seed, impacts)?;
    for (round, weights) in WEIGHTS.iter().enumerate() {
        let question: Vec<Asked> = SPREAD.iter().zip(weights).map(|((word, _), weight)| asked(word, *weight)).collect();
        let shards = shards(&rig, &store, &question)?;
        for most in MOSTS {
            for order in [[0, 1, 2, 3, 4, 5], [5, 4, 3, 2, 1, 0], [3, 0, 5, 1, 4, 2]] {
                let case = format!("seed {seed} round {round} most {most} order {order:?}");
                assert_in_turn(&rig, &shards, most, &order, &case)?;
            }
        }
    }
    Ok(())
}

#[test]
fn segments_of_few_impacts_ranked_one_after_another_under_one_bar_answer_as_scoring_every_row() -> Tested {
    assert_segments_in_any_order_answer_as_every_row(61, 2)
}

#[test]
fn segments_of_many_impacts_ranked_one_after_another_under_one_bar_answer_as_scoring_every_row() -> Tested {
    assert_segments_in_any_order_answer_as_every_row(71, 90)
}

#[test]
fn a_segment_hands_back_a_row_that_ties_the_bar_and_none_that_stays_below_it() -> Tested {
    let rig = Rig::new();
    let first = filled(&rig, "first.lex", 1, &|_, offset| if offset < 2 { &[("alpha", 10)] } else { &[] })?;
    let second = filled(&rig, "second.lex", 2, &|range, offset| match (range, offset) {
        (0, 7) => &[("alpha", 10)],
        (_, 8) => &[("alpha", 9)],
        _ => &[],
    })?;
    let store = [first, second];
    let shards = shards(&rig, &store, &[asked("alpha", 2.0)])?;
    let (bar, survey) = (Bar::of(2), Survey::default());
    let mut found = Vec::new();
    for shard in &shards {
        found.push(pairs(&above(&rig, shard, &bar, &survey)?));
    }
    let tied = 20.0_f64.to_bits();
    assert_eq!(found, [vec![(0, tied), (1, tied)], vec![(7, tied)]]);
    assert_eq!(survey.surveyed().scored, 2 + 2);
    Ok(())
}

fn raced(rig: &Rig, shards: &[Shard<'_>], most: usize) -> Result<Vec<Vec<Found>>, Failure> {
    let (bar, start) = (Bar::of(most), Barrier::new(shards.len()));
    let ranked = |shard: &Shard<'_>| {
        let _first = start.wait();
        above(rig, shard, &bar, &Survey::default())
    };
    std::thread::scope(|scope| {
        let mut running = Vec::new();
        for shard in shards {
            running.push(scope.spawn(|| ranked(shard)));
        }
        running.into_iter().map(|one| one.join().unwrap_or_else(|broke| resume_unwind(broke))).collect()
    })
}

#[test]
fn segments_ranked_at_the_same_time_under_one_bar_give_the_same_answer_every_time() -> Tested {
    let rig = Rig::new();
    let store = store(&rig, 81, 4)?;
    let question = [asked("alpha", 8.0), asked("beta", 4.0), asked("gamma", 1.0), asked("zeta", 0.5)];
    let shards = shards(&rig, &store, &question)?;
    for most in MOSTS {
        let every = merged(shards.iter().map(|shard| &shard.every), most);
        for race in 0..RACES {
            let found = raced(&rig, &shards, most)?;
            assert_eq!(merged(found.iter(), most), every, "race {race} most {most}");
        }
    }
    Ok(())
}
