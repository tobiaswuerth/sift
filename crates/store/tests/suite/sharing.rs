use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::cache::{BlockKey, Cache};
use sift_store::container::{BLOCK, Container, Tagged, packed};
use sift_store::files::{Files, Io};
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const LARGE: usize = 1 << 20;

const fn key(block: u64) -> BlockKey {
    BlockKey { file: 7, block }
}

fn kept(cache: &Cache, blocks: u64) -> u64 {
    (0..blocks).map(|block| u64::from(cache.holds(key(block)))).sum()
}

#[test]
fn however_many_blocks_come_the_cache_holds_no_more_than_its_budget_and_most_of_it() {
    let block: Arc<[u8]> = vec![3; LARGE].into();
    for budget in [1_u64, 9, 64, 200] {
        let cache = Cache::new(budget << 20);
        for number in 0..1_000 {
            cache.put(key(number), &block);
            assert!(cache.holds(key(number)), "block {number} of a budget of {budget}");
        }
        let kept = kept(&cache, 1_000);
        assert!(kept <= budget && kept >= budget.div_ceil(2), "{kept} blocks of a budget of {budget}");
    }
}

#[test]
fn a_block_that_is_asked_for_again_and_again_outlives_the_ones_read_once() {
    let block: Arc<[u8]> = vec![3; LARGE].into();
    let cache = Cache::new(64 << 20);
    cache.put(key(0), &block);
    for number in 1..1_000 {
        cache.put(key(number), &block);
        assert_eq!(cache.get(key(0)).map(|held| held.len()), Some(LARGE), "after {number} others");
    }
}

fn strange(cache: &Cache, seed: u64) -> u64 {
    let mut random = Seeded::new(seed);
    let mut strange = 0_u64;
    for _ in 0..20_000 {
        let number = random.below(64);
        let fill = u8::try_from(number).unwrap_or(0);
        match cache.get(key(number)) {
            Some(held) => strange = strange.saturating_add(u64::from(held.iter().any(|byte| *byte != fill))),
            None => cache.put(key(number), &vec![fill; 1 << 10].into()),
        }
    }
    strange
}

#[test]
fn a_block_that_is_put_and_found_by_many_threads_at_once_is_never_another_one() {
    let (cache, found) = (Cache::new(24 << 10), AtomicU64::new(0));
    std::thread::scope(|scope| {
        for seed in 0..8 {
            let (cache, found) = (&cache, &found);
            scope.spawn(move || found.fetch_add(strange(cache, seed), Ordering::SeqCst));
        }
    });
    assert_eq!((found.load(Ordering::SeqCst), kept(&cache, 64)), (0, 24));
}

#[test]
fn a_section_taken_whole_is_held_by_its_reader_alone_and_not_by_the_cache_too() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
    let (files, cache) = (Memory::from(clock), Cache::new(64 << 20));
    let io = Io { files: &files, cache: &cache, deadline };
    let section = vec![3; usize::try_from(BLOCK * 2 + BLOCK / 2)?];
    let path = Path::new("store/one");
    files.write(path, &packed(&[Tagged { tag: "centres", bytes: &section }]).bytes)?;
    let container = Container::open(io, path)?;
    let (file, length) = (container.imprint().identity, container.length("centres"));
    let kept = || -> usize {
        let blocks = (8..length.saturating_add(8)).step_by(64 << 10).map(|block| BlockKey { file, block });
        blocks.filter_map(|key| cache.get(key)).map(|block| block.len()).sum()
    };
    assert_eq!((container.whole(io, "centres")?.len(), kept()), (163_840, 0));
    container.read(io, "centres", 0..length)?;
    assert_eq!(kept(), 163_840);
    Ok(())
}
