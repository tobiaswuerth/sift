use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::container::{BLOCK, Container, FINE, Grain, Packer};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::swaths::{BRIDGED, Swath, swaths};
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, bytes_read};
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

pub(crate) const LENGTH: usize = 400_000;
pub(crate) const NAMED: &str = "grained";

pub(crate) struct Scene {
    pub(crate) files: Memory,
    deadline: Deadline,
    pub(crate) cache: Cache,
    held: Vec<u8>,
}

impl Scene {
    pub(crate) fn set(length: usize) -> Result<Self, Failure> {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
        let files = Memory::from(clock);
        let held = Seeded::new(41).bytes(length);
        let mut packer = Packer::begin_in(files.create(Path::new(NAMED))?, "fine", Grain::Scattered)?;
        packer.write(&held)?;
        packer.section("coarse")?;
        packer.write(&held)?;
        packer.section_in("kept", Grain::Fine)?;
        packer.write(&held)?;
        packer.finish()?;
        Ok(Self { files, deadline, cache: Cache::new(64 << 20), held })
    }

    pub(crate) fn io(&self) -> Io<'_> {
        Io { files: &self.files, cache: &self.cache, deadline: self.deadline }
    }

    pub(crate) fn container(&self) -> Result<Container, Failure> {
        Container::open(self.io(), Path::new(NAMED))
    }

    pub(crate) fn at(&self, ranges: &[Range<u64>]) -> Vec<u8> {
        let place = |at: u64| usize::try_from(at).unwrap_or(usize::MAX);
        ranges
            .iter()
            .filter_map(|range| self.held.get(place(range.start)..place(range.end)))
            .flatten()
            .copied()
            .collect()
    }
}

fn drawn(random: &mut Seeded, length: u64) -> Vec<Range<u64>> {
    let mut from = random.below(length);
    let mut ranges = Vec::new();
    for _ in 0..random.below(12) {
        let end = from.saturating_add(random.below(3 * FINE)).min(length);
        ranges.push(from..end);
        from = match random.below(8) {
            0 => random.below(length),
            1 => from,
            _ => end.saturating_add(random.below(2 * BRIDGED)).min(length),
        };
    }
    ranges
}

fn joinable(before: &Swath, after: &Swath, most: u64) -> bool {
    let starts = |swath: &Swath| swath.pieces.last().map(|piece| piece.start);
    let gap = after.blocks.start.saturating_sub(before.blocks.end).saturating_mul(FINE);
    let first = after.pieces.first().map(|piece| piece.start);
    let end = after.pieces.first().map_or(0, |piece| piece.end.div_ceil(FINE)).max(before.blocks.end);
    let span = end.saturating_sub(before.blocks.start).saturating_mul(FINE);
    starts(before) <= first && gap <= BRIDGED && span <= most
}

fn runs(ranges: &[Range<u64>]) -> Vec<Range<u64>> {
    let mut runs: Vec<Range<u64>> = Vec::new();
    for range in ranges.iter().filter(|range| !range.is_empty()) {
        match runs.last_mut() {
            Some(last) if last.end == range.start => last.end = range.end,
            _ => runs.push(range.clone()),
        }
    }
    runs
}

#[test]
fn swaths_hold_every_asked_byte_in_order_and_are_as_few_as_their_bounds_allow() {
    let (mut random, length, most) = (Seeded::new(43), 1 << 20, 16 * FINE);
    for round in 0..2_000 {
        let ranges = drawn(&mut random, length);
        let planned = swaths(&ranges, FINE, most);
        let held: Vec<Range<u64>> = planned.iter().flat_map(|swath| swath.pieces.iter().cloned()).collect();
        assert!(runs(&ranges) == runs(&held), "round {round}: {ranges:?} became {planned:?}");
        for swath in &planned {
            let span = swath.blocks.start.saturating_mul(FINE)..swath.blocks.end.saturating_mul(FINE);
            assert!(span.end.saturating_sub(span.start) <= most, "round {round}: {swath:?} is too long");
            let within = swath.pieces.iter().all(|piece| span.start <= piece.start && piece.end <= span.end);
            assert!(within && swath.pieces.is_sorted_by_key(|piece| piece.start), "round {round}: {swath:?}");
        }
        for pair in planned.windows(2) {
            let [before, after] = pair else { continue };
            assert!(!joinable(before, after, most), "round {round}: {before:?} and {after:?} are one swath");
        }
    }
}

#[test]
fn a_gap_of_16_kibibytes_is_read_along_and_one_byte_beyond_a_block_more_is_not() {
    let near = [0..10, FINE + BRIDGED..FINE + BRIDGED + 10];
    let far = [0..10, 2 * FINE + BRIDGED..2 * FINE + BRIDGED + 10];
    assert_eq!((BRIDGED, swaths(&near, FINE, 1 << 20).len(), swaths(&far, FINE, 1 << 20).len()), (16 << 10, 1, 2));
}

#[test]
fn scattered_ranges_of_a_section_read_as_the_bytes_that_lie_there() -> Tested {
    let scene = Scene::set(LENGTH)?;
    let container = scene.container()?;
    let mut random = Seeded::new(47);
    for round in 0..300 {
        let ranges = drawn(&mut random, u64::try_from(LENGTH)?);
        for tag in ["fine", "coarse"] {
            let got = container.gathered(scene.io(), tag, &ranges)?;
            assert!(got == scene.at(&ranges), "round {round}: {tag} at {ranges:?}");
        }
    }
    assert_eq!(container.gathered(scene.io(), "fine", &[])?, b"");
    Ok(())
}

#[test]
fn ranges_that_lie_near_each_other_are_read_at_once() -> Tested {
    let scene = Scene::set(LENGTH)?;
    let container = scene.container()?;
    let near: Vec<Range<u64>> = (0..20).map(|place| place * 9_000..place * 9_000 + 100).collect();
    let apart: Vec<Range<u64>> = (0..8).map(|place| place * 50_000..place * 50_000 + 100).collect();
    let mut counts = Vec::new();
    for ranges in [&near, &apart, &near] {
        let (reads, bytes) = (scene.files.faults.reads(), bytes_read(&scene.files.faults));
        container.gathered(scene.io(), "fine", ranges)?;
        counts.push((scene.files.faults.reads() - reads, bytes_read(&scene.files.faults) - bytes));
    }
    let along = (19 * 9_000 / FINE + 1) * FINE;
    assert_eq!(counts, [(1, along), (8, 8 * FINE), (1, along)]);
    Ok(())
}

#[test]
fn a_scattered_section_never_enters_the_cache_and_one_of_large_blocks_does() -> Tested {
    let scene = Scene::set(LENGTH)?;
    let container = scene.container()?;
    let ranges = [5..50, 2 * BLOCK..2 * BLOCK + 9];
    let mut counts = Vec::new();
    for tag in ["fine", "fine", "coarse", "coarse"] {
        let reads = scene.files.faults.reads();
        container.gathered(scene.io(), tag, &ranges)?;
        counts.push(scene.files.faults.reads() - reads);
    }
    assert_eq!(counts, [2, 2, 2, 0]);
    Ok(())
}

#[test]
fn a_long_range_is_read_in_steps_of_8_mebibytes() -> Tested {
    let scene = Scene::set(9 << 20)?;
    let container = scene.container()?;
    let mut counts = Vec::new();
    for tag in ["fine", "coarse"] {
        let reads = scene.files.faults.reads();
        assert!(container.whole(scene.io(), tag)? == scene.held, "{tag}");
        counts.push(scene.files.faults.reads() - reads);
    }
    assert_eq!(counts, [2, 2]);
    Ok(())
}

#[test]
fn a_damaged_block_is_refused_where_it_is_asked_for_and_harms_nothing_where_it_is_read_along() -> Tested {
    let scene = Scene::set(LENGTH)?;
    let container = scene.container()?;
    let start = 8 + 2 * usize::try_from(FINE)?;
    scene.files.faults.damage(Path::new(NAMED), start + 7);
    let around = [0..100, 4 * FINE..4 * FINE + 100];
    assert_eq!(container.gathered(scene.io(), "fine", &around)?, scene.at(&around));
    let damaged = Err(Failure::Damaged(NAMED.into()));
    let [first, last] = around;
    for asked in [2 * FINE..2 * FINE + 1, 3 * FINE - 1..3 * FINE, FINE..4 * FINE] {
        let ranges = [first.clone(), asked.clone(), last.clone()];
        assert_eq!(container.gathered(scene.io(), "fine", &ranges), damaged, "{asked:?}");
        let backwards = [last.clone(), asked.clone(), first.clone()];
        assert_eq!(container.gathered(scene.io(), "fine", &backwards), damaged, "{asked:?} backwards");
    }
    Ok(())
}

#[test]
fn a_range_outside_its_section_is_refused_before_anything_is_read() -> Tested {
    let scene = Scene::set(LENGTH)?;
    let container = scene.container()?;
    let length = u64::try_from(LENGTH)?;
    let reads = scene.files.faults.reads();
    for bad in [length..length + 1, Range { start: 9, end: 3 }, u64::MAX - 1..u64::MAX] {
        for tag in ["fine", "coarse"] {
            let read = container.gathered(scene.io(), tag, &[0..10, bad.clone()]);
            assert_eq!(read, Err(Failure::Damaged(NAMED.into())), "{tag} at {bad:?}");
        }
    }
    assert_eq!(scene.files.faults.reads(), reads);
    assert_eq!(container.read(scene.io(), "fine", length..length)?, b"");
    Ok(())
}
