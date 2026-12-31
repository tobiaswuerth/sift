use std::ops::Range;

use sift_core::num::{at, far};
use sift_index::probe::{Nearby, Skimmed, compared, least, likely, ranked, skimmed};
use sift_index::sketch::{Hint, Sketches};
use sift_index::vectors::{Vectors, code};
use sift_testkit::seeded::Seeded;

use crate::clustered::{clustered, numbers, section, topical};
use crate::rig::{Rig, Tested};
use crate::vectors::unit;

const ROWS: usize = 3_000;
const WIDTH: usize = 128;

struct Told {
    hints: Vec<Hint>,
    sizes: Vec<u64>,
}

impl Told {
    fn of(rig: &Rig, name: &str, query: &[f32]) -> Result<Self, Box<dyn std::error::Error>> {
        let starts = numbers(&section(rig, name, "starts")?);
        let sizes: Vec<u64> = starts
            .iter()
            .zip(starts.iter().skip(1))
            .map(|(start, end)| u64::from(end.saturating_sub(*start)))
            .collect();
        let sketches = Sketches::of(&section(rig, name, "centres")?, query.len());
        let hints = sketches.hints(&(0..sizes.len()), &sketches.aim(&code(query)));
        Ok(Self { hints, sizes })
    }

    fn held(&self, least: u16) -> u64 {
        let above = self.hints.iter().filter(|hint| hint.likeness >= least);
        above.map(|hint| self.sizes.get(at(hint.cluster)).copied().unwrap_or(0)).sum()
    }

    fn bar(&self, wanted: u64) -> u16 {
        let levels = self.hints.iter().map(|hint| hint.likeness);
        levels.filter(|level| self.held(*level) >= wanted).max().unwrap_or(0)
    }

    fn above(&self, least: u16) -> Vec<u32> {
        self.hints.iter().filter(|hint| hint.likeness >= least).map(|hint| hint.cluster).collect()
    }
}

fn filed(rig: &Rig, name: &str, rows: &[Vec<f32>]) -> Result<(Vectors, Vec<f32>), Box<dyn std::error::Error>> {
    let opened = clustered(rig, name, rows)?;
    Ok((opened, unit(&mut Seeded::new(811), WIDTH)))
}

const fn lots(clusters: usize) -> [Range<usize>; 3] {
    let third = clusters.div_ceil(3);
    let twice = third.saturating_mul(2);
    [0..third, third..twice, twice..clusters]
}

#[test]
fn only_rows_of_more_than_four_times_the_entries_wanted_are_skimmed() {
    let asked = [(3_999, 1_000), (4_000, 1_000), (4_001, 1_000), (1, 0), (0, 0), (u64::MAX, u64::MAX)];
    assert_eq!(asked.map(|(rows, entries)| likely(rows, entries)), [None, None, Some(4_000), Some(0), None, None]);
}

#[test]
fn the_bar_is_the_highest_likeness_at_which_the_clusters_of_all_lots_hold_the_rows_wanted() -> Tested {
    let rig = Rig::new();
    let all = topical(&mut Seeded::new(812), ROWS, WIDTH);
    let (opened, query) = filed(&rig, "lots", &all)?;
    let told = Told::of(&rig, "lots", &query)?;
    let clusters = far(u64::from(opened.clustering().clusters));
    let cut: Vec<Skimmed> =
        lots(clusters).iter().map(|lot| skimmed(rig.io(), &opened, &query, lot)).collect::<Result<_, _>>()?;
    let whole = skimmed(rig.io(), &opened, &query, &(0..clusters))?;
    let best = told.held(told.bar(1));
    let steps = [1, best, best + 1, 500, 1_500, 2_999, 3_000, 3_001, u64::MAX];
    for wanted in steps {
        let bar = least(cut.iter(), wanted);
        assert_eq!((bar, least([&whole].into_iter(), wanted)), (told.bar(wanted), told.bar(wanted)), "{wanted}");
        let kept: Vec<u32> = cut.iter().flat_map(|lot| lot.likeliest(bar)).collect();
        assert_eq!((kept, whole.likeliest(bar)), (told.above(bar), told.above(bar)), "{wanted}");
    }
    assert!(told.bar(500) > told.bar(1_500) && told.bar(1_500) > 0, "{} {}", told.bar(500), told.bar(1_500));
    assert_eq!(told.above(least(cut.iter(), 3_001)).len(), clusters);
    Ok(())
}

#[test]
fn every_cluster_that_ties_at_the_bar_is_kept() -> Tested {
    let rig = Rig::new();
    let twin = unit(&mut Seeded::new(813), WIDTH);
    let (opened, query) = filed(&rig, "tied", &vec![twin; 600])?;
    let clusters = far(u64::from(opened.clustering().clusters));
    let lot = skimmed(rig.io(), &opened, &query, &(0..clusters))?;
    let bar = least([&lot].into_iter(), 1);
    assert!(clusters > 5 && bar > 0, "{clusters} clusters at {bar}");
    assert_eq!(lot.likeliest(bar), (0..opened.clustering().clusters).collect::<Vec<u32>>());
    assert_eq!(lot.likeliest(bar + 1), Vec::<u32>::new());
    Ok(())
}

#[test]
fn no_lot_at_all_sets_the_lowest_bar() {
    assert_eq!(least(std::iter::empty(), 5), 0);
}

#[test]
fn comparing_every_cluster_in_any_order_ranks_as_the_whole_range_does() -> Tested {
    let rig = Rig::new();
    let all = topical(&mut Seeded::new(814), ROWS, WIDTH);
    let (opened, query) = filed(&rig, "compared", &all)?;
    let count = opened.clustering().clusters;
    let backwards: Vec<u32> = (0..count).rev().collect();
    let range = 0..far(u64::from(count));
    for reach in [1, 700, u64::MAX] {
        let whole = ranked(rig.io(), &opened, &query, &range, reach)?;
        assert_eq!(compared(rig.io(), &opened, &query, &backwards, reach)?, whole, "reach {reach}");
    }
    let whole = ranked(rig.io(), &opened, &query, &range, u64::MAX)?;
    let odd: Vec<u32> = (1..count).step_by(2).collect();
    let expected: Vec<Nearby> = whole.iter().copied().filter(|near| near.cluster % 2 == 1).collect();
    assert_eq!(compared(rig.io(), &opened, &query, &odd, u64::MAX)?, expected);
    assert_eq!(compared(rig.io(), &opened, &query, &[], u64::MAX)?, Vec::new());
    assert_eq!(compared(rig.io(), &opened, &query, &[count], u64::MAX)?, Vec::new());
    Ok(())
}
