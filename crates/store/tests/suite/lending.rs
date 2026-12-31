use std::ops::Range;
use std::path::Path;
use std::slice::from_ref;

use sift_store::cache::{BlockKey, Cache};
use sift_store::container::{BLOCK, Container, FINE, Loan};
use sift_store::failure::Failure;
use sift_testkit::seeded::Seeded;

use crate::scattered::{LENGTH, NAMED, Scene};

type Tested = Result<(), Box<dyn std::error::Error>>;

const MAGIC_BYTES: u64 = 8;
const COARSE_START: u64 = MAGIC_BYTES + 400_000;
const KEPT_START: u64 = COARSE_START + 400_000;

const fn key(container: &Container, block: u64) -> BlockKey {
    BlockKey { file: container.imprint().identity, block }
}

fn lying(scene: &Scene, range: &Range<u64>) -> Vec<u8> {
    scene.at(from_ref(range))
}

fn shown(loan: &Loan, range: &Range<u64>) -> Option<Vec<u8>> {
    loan.get(range).map(<[u8]>::to_vec)
}

#[test]
fn a_range_inside_one_block_is_lent_as_the_block_the_cache_holds_and_copies_nothing() -> Tested {
    let scene = Scene::set(LENGTH)?;
    let container = scene.container()?;
    for (tag, start, block) in [("coarse", COARSE_START, BLOCK), ("kept", KEPT_START, FINE)] {
        let second = block..2 * block;
        for range in [block..block + 1, 2 * block - 1..2 * block, second.clone(), block + 5..block + 5] {
            let loan = container.lend(scene.io(), tag, range.clone())?;
            assert_eq!((shown(&loan, &range), loan.copied()), (Some(lying(&scene, &range)), 0), "{tag} {range:?}");
            let cached = scene.cache.get(key(&container, start + block)).ok_or("the block")?;
            assert_eq!(loan.get(&second).map(<[u8]>::as_ptr), Some(cached.as_ptr()), "{tag} {range:?}");
            assert_eq!((loan.get(&(block - 1..block + 1)), loan.get(&(block..2 * block + 1))), (None, None), "{tag}");
        }
    }
    Ok(())
}

#[test]
fn a_range_across_the_edge_of_a_block_is_joined_in_a_copy_of_its_own_length() -> Tested {
    let scene = Scene::set(LENGTH)?;
    let container = scene.container()?;
    for (tag, block) in [("coarse", BLOCK), ("kept", FINE)] {
        for range in [block - 1..block + 1, 0..block + 1, block - 1..2 * block, 3..4 * block + 2] {
            let loan = container.lend(scene.io(), tag, range.clone())?;
            let length = range.end - range.start;
            assert_eq!((shown(&loan, &range), loan.copied()), (Some(lying(&scene, &range)), length), "{tag}");
            assert_eq!(loan.get(&(range.start..range.end + 1)), None, "{tag} {range:?}");
        }
    }
    Ok(())
}

#[test]
fn any_range_is_lent_as_the_bytes_that_lie_there_whatever_the_grain_of_its_section() -> Tested {
    let scene = Scene::set(LENGTH)?;
    let container = scene.container()?;
    let (mut random, length) = (Seeded::new(764), u64::try_from(LENGTH)?);
    for (tag, block) in [("coarse", BLOCK), ("kept", FINE), ("fine", 1)] {
        for round in 0..400 {
            let start = random.below(length);
            let range = start..start.saturating_add(random.below(2 * FINE)).min(length);
            let loan = container.lend(scene.io(), tag, range.clone())?;
            let one = range.end.div_ceil(block) <= range.start / block + 1 && tag != "fine";
            let copied = if one { 0 } else { range.end - range.start };
            let expected = (Some(lying(&scene, &range)), copied);
            assert!((shown(&loan, &range), loan.copied()) == expected, "round {round}: {tag} at {range:?}");
        }
    }
    Ok(())
}

#[test]
fn a_block_that_leaves_the_cache_while_it_is_lent_stays_whole_for_its_borrower() -> Tested {
    let mut scene = Scene::set(LENGTH)?;
    scene.cache = Cache::new(BLOCK);
    let container = scene.container()?;
    let (first, second) = (0..BLOCK, BLOCK..2 * BLOCK);
    let reads = scene.files.faults.reads();
    let loan = container.lend(scene.io(), "coarse", first.clone())?;
    container.lend(scene.io(), "coarse", first.clone())?;
    assert_eq!(scene.files.faults.reads() - reads, 1);
    container.lend(scene.io(), "coarse", second)?;
    assert!(!scene.cache.holds(key(&container, COARSE_START)));
    assert_eq!(shown(&loan, &first), Some(lying(&scene, &first)));
    container.lend(scene.io(), "coarse", first)?;
    assert_eq!(scene.files.faults.reads() - reads, 3);
    Ok(())
}

#[test]
fn a_scattered_section_lends_a_copy_and_never_enters_the_cache() -> Tested {
    let scene = Scene::set(LENGTH)?;
    let container = scene.container()?;
    let reads = scene.files.faults.reads();
    for _ in 0..2 {
        assert_eq!(container.lend(scene.io(), "fine", 5..50)?.copied(), 45);
    }
    assert_eq!(scene.files.faults.reads() - reads, 2);
    assert!(!scene.cache.holds(key(&container, MAGIC_BYTES)));
    Ok(())
}

#[test]
fn a_range_outside_its_section_is_lent_to_nobody_and_reads_nothing() -> Tested {
    let scene = Scene::set(LENGTH)?;
    let container = scene.container()?;
    let (length, reads) = (u64::try_from(LENGTH)?, scene.files.faults.reads());
    for bad in [length..length + 1, length - 1..length + 1, Range { start: 9, end: 3 }, u64::MAX - 1..u64::MAX] {
        for tag in ["fine", "coarse", "kept", "absent"] {
            let refused = container.lend(scene.io(), tag, bad.clone());
            assert_eq!(refused.err(), Some(Failure::Damaged(NAMED.into())), "{tag} at {bad:?}");
        }
    }
    assert_eq!(scene.files.faults.reads(), reads);
    let nothing = container.lend(scene.io(), "coarse", length..length)?;
    assert_eq!((shown(&nothing, &(length..length)), nothing.copied()), (Some(Vec::new()), 0));
    Ok(())
}

#[test]
fn a_damaged_block_is_lent_to_nobody_and_harms_no_other() -> Tested {
    let scene = Scene::set(LENGTH)?;
    let container = scene.container()?;
    scene.files.faults.damage(Path::new(NAMED), usize::try_from(COARSE_START + 2 * BLOCK + 7)?);
    let damaged = Some(Failure::Damaged(NAMED.into()));
    for range in [2 * BLOCK + 100..2 * BLOCK + 300, 2 * BLOCK - 1..2 * BLOCK + 1, 3 * BLOCK - 1..3 * BLOCK + 1] {
        for _ in 0..2 {
            assert_eq!(container.lend(scene.io(), "coarse", range.clone()).err(), damaged, "{range:?}");
        }
    }
    for range in [0..2 * BLOCK, 3 * BLOCK..3 * BLOCK + 1] {
        let loan = container.lend(scene.io(), "coarse", range.clone())?;
        assert!(shown(&loan, &range) == Some(lying(&scene, &range)), "{range:?}");
    }
    Ok(())
}
