use std::ops::Range;
use std::sync::Barrier;
use std::sync::atomic::{AtomicU64, Ordering};

use sift_core::num::{far, wide};
use sift_core::rows::RowSet;
use sift_index::probe::{
    ESTIMATED_LOT, Guess, Nearby, RANKED_LOT, RESCORED, RESCORED_LOT, chosen, even, guessed, leading, ranked,
};
use sift_index::scan::{Near, Sought, rescored};
use sift_index::vectors::Vectors;
use sift_store::cache::Cache;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_testkit::seeded::Seeded;

use crate::clustered::{clustered, topical};
use crate::rig::{Rig, Tested};
use crate::vectors::unit;

const ROWS: usize = 6_000;
const BATCH: usize = 64;
const CENTRE_READS: u64 = 2;

struct Scene {
    rig: Rig,
    opened: Vectors,
    uncached: Cache,
    query: Vec<f32>,
}

impl Scene {
    fn set(seed: u64) -> Result<Self, Failure> {
        let rig = Rig::new();
        let mut seeded = Seeded::new(seed);
        let opened = clustered(&rig, "lots", &topical(&mut seeded, ROWS, 16))?;
        Ok(Self { rig, opened, uncached: Cache::new(0), query: unit(&mut seeded, 16) })
    }

    fn io(&self) -> Io<'_> {
        Io { cache: &self.uncached, ..self.rig.io() }
    }

    fn clusters(&self) -> usize {
        far(u64::from(self.opened.clustering().clusters))
    }

    fn ranking(&self, lot: &Range<usize>, entries: u64) -> Result<Vec<Nearby>, Failure> {
        ranked(self.io(), &self.opened, &self.query, lot, entries)
    }

    fn guesses(&self, clusters: &[u32], barred: &RowSet) -> Result<Vec<Guess>, Failure> {
        let sought = Sought { query: &self.query, keep: RESCORED, barred };
        guessed(self.io(), &self.opened, &sought, clusters, &mut || false).map(|guessed| guessed.found)
    }
}

#[test]
fn a_lot_is_4096_clusters_ranked_128_estimated_or_64_rows_rescored() {
    assert_eq!((RANKED_LOT, ESTIMATED_LOT, RESCORED_LOT), (4_096, 128, 64));
}

#[test]
fn lots_are_as_few_as_their_bound_allows_and_differ_by_one_at_most() {
    let mut random = Seeded::new(83);
    let edges = [(0, 5), (1, 5), (5, 5), (6, 5), (10, 5), (11, 5), (7, 1), (7, 0), (7, usize::MAX), (0, 0)];
    let drawn = (0..500).map(|_| (far(random.below(9_000)), far(random.below(700))));
    for (count, most) in edges.into_iter().chain(drawn) {
        let lots = even(count, most);
        let places: Vec<usize> = lots.iter().cloned().flatten().collect();
        assert!(places.iter().copied().eq(0..count), "{count} by {most}: {lots:?}");
        let sizes = || lots.iter().map(ExactSizeIterator::len);
        let (least, largest) = (sizes().min().unwrap_or(0), sizes().max().unwrap_or(0));
        assert_eq!(lots.len(), count.div_ceil(most.max(1)), "{count} by {most}");
        assert!(largest <= most.max(1) && largest - least <= 1, "{count} by {most}: {lots:?}");
    }
}

#[test]
fn a_question_cut_into_lots_finds_what_one_job_finds() -> Tested {
    for seed in 0..2 {
        let scene = Scene::set(seed)?;
        let mut barred = RowSet::empty(u32::try_from(ROWS)?);
        for row in (0..u32::try_from(ROWS)?).filter(|row| row % 7 == u32::try_from(seed).unwrap_or(0)) {
            barred.insert(row);
        }
        let count = scene.clusters();
        for (entries, most) in [(3_000, 5), (9_000, 64), (u64::MAX, 33)] {
            let whole = scene.ranking(&(0..count), entries)?;
            let lots =
                even(count, most).iter().map(|lot| scene.ranking(lot, entries)).collect::<Result<Vec<_>, _>>()?;
            let lots: Vec<&[Nearby]> = lots.iter().map(Vec::as_slice).collect();
            let mut picked = chosen(&[&whole], entries).concat();
            let mut cut = chosen(&lots, entries).concat();
            picked.sort_unstable();
            cut.sort_unstable();
            assert_eq!(cut, picked, "seed {seed}, {entries} entries in lots of {most}");
            let one = leading(&[&scene.guesses(&picked, &barred)?], RESCORED);
            let shares = cut.chunks(most).map(|lot| scene.guesses(lot, &barred)).collect::<Result<Vec<_>, _>>()?;
            assert_eq!(leading(&[&shares.concat()], RESCORED), one, "seed {seed}, {entries} entries in lots of {most}");
            assert!(one.concat().len() > 1_000, "seed {seed}: the rows estimated are many");
        }
    }
    Ok(())
}

#[test]
fn rows_ranked_by_their_codes_in_lots_are_the_rows_and_scores_of_one_job() -> Tested {
    let scene = Scene::set(101)?;
    let rows: Vec<u32> = (0..u32::try_from(ROWS)?).collect();
    let ranking = |lot: &[u32]| rescored(scene.io(), &scene.opened, &scene.query, lot);
    let whole = ranking(&rows)?;
    for most in [RESCORED_LOT, 1_000] {
        let mut cut: Vec<Near> = rows.chunks(most).map(ranking).collect::<Result<Vec<_>, _>>()?.concat();
        cut.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.row.cmp(&other.row)));
        assert!(cut == whole, "in lots of {most}");
    }
    assert_eq!(whole.len(), ROWS);
    Ok(())
}

#[test]
fn the_clusters_of_a_probe_are_read_64_at_a_time_and_not_one_by_one() -> Tested {
    let scene = Scene::set(89)?;
    let nothing = RowSet::empty(u32::try_from(ROWS)?);
    scene.ranking(&(0..1), 1)?;
    let every: Vec<u32> = (0..scene.opened.clustering().clusters).collect();
    let second: Vec<u32> = every.iter().copied().step_by(2).collect();
    for clusters in [every, second] {
        let before = scene.rig.files.faults.reads();
        let found = scene.guesses(&clusters, &nothing)?.len();
        let batches = u64::try_from(clusters.len().div_ceil(BATCH))?;
        assert_eq!(scene.rig.files.faults.reads() - before, 2 * batches, "{} clusters", clusters.len());
        assert!(batches >= 2 && found > 2_000, "{found} rows of {batches} batches");
    }
    Ok(())
}

#[test]
fn many_lots_that_begin_at_once_read_the_centres_of_their_file_once() -> Tested {
    let scene = Scene::set(97)?;
    let (start, ranked) = (Barrier::new(8), AtomicU64::new(0));
    let before = scene.rig.files.faults.reads();
    let rank = |lot: Range<usize>| {
        start.wait();
        let ranking = scene.ranking(&lot, u64::MAX).unwrap_or_default();
        ranked.fetch_add(wide(ranking.len()), Ordering::SeqCst);
    };
    std::thread::scope(|scope| {
        for lot in 0..8 {
            let rank = &rank;
            scope.spawn(move || rank(lot * 9..lot * 9 + 9));
        }
    });
    let read = scene.rig.files.faults.reads() - before;
    assert_eq!((ranked.load(Ordering::SeqCst), read), (72, CENTRE_READS));
    Ok(())
}
