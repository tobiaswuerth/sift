use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_store::cache::Cache;
use sift_store::container::{BLOCK, Container, packed};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn memory() -> (Memory, Deadline) {
    let clock = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
    (Memory::new(clock), deadline)
}

fn big() -> Vec<u8> {
    (0..BLOCK * 2 + BLOCK / 2).map(|place| u8::try_from(place % 251).unwrap_or(0)).collect()
}

#[test]
fn sections_are_read_back_whole_and_by_range_across_blocks() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(64 << 20);
    let io = Io { files: &files, cache: &cache, deadline };
    let path = Path::new("store/one");
    let big = big();
    files.write(path, &packed(&[("small", b"hello"), ("empty", b""), ("big", &big)]))?;
    let before = files.reads();
    let container = Container::open(io, path)?;
    assert_eq!(files.reads() - before, 2);
    assert_eq!(container.whole(io, "small")?, b"hello");
    assert_eq!(container.whole(io, "empty")?, b"");
    assert_eq!((container.length("big"), container.length("absent")), (BLOCK * 2 + BLOCK / 2, 0));
    assert_eq!(container.whole(io, "big")?, big);
    let range = BLOCK - 3..BLOCK * 2 + 5;
    let (from, to) = (usize::try_from(range.start)?, usize::try_from(range.end)?);
    assert_eq!(container.read(io, "big", range)?, big.get(from..to).unwrap_or_default());
    assert_eq!(container.read(io, "small", 1..3)?, b"el");
    assert_eq!(container.read(io, "small", 5..5)?, b"");
    let damaged = Err(Failure::Damaged(path.to_owned()));
    assert_eq!(container.read(io, "small", 1..6), damaged);
    assert_eq!(container.read(io, "small", Range { start: 4, end: 2 }), damaged);
    assert_eq!(container.read(io, "absent", 0..0), damaged);
    assert_eq!(container.damaged(), Failure::Damaged(path.to_owned()));
    Ok(())
}

#[test]
fn a_block_read_once_is_served_from_the_cache() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(64 << 20);
    let io = Io { files: &files, cache: &cache, deadline };
    let path = Path::new("one");
    files.write(path, &packed(&[("big", &big())]))?;
    let container = Container::open(io, path)?;
    container.whole(io, "big")?;
    let after_first = files.reads();
    container.whole(io, "big")?;
    Container::open(io, path)?.read(io, "big", 5..BLOCK + 9)?;
    assert_eq!(files.reads() - after_first, 2);
    let none = Cache::new(0);
    container.whole(Io { files: &files, cache: &none, deadline }, "big")?;
    assert_eq!(files.reads() - after_first, 5);
    Ok(())
}

#[test]
fn a_cache_keeps_the_blocks_used_last_within_its_budget() {
    let cache = Cache::new(10);
    let block = |fill: u8, length: usize| -> Arc<[u8]> { vec![fill; length].into() };
    assert!(cache.get((1, 0)).is_none());
    cache.put((1, 0), &block(1, 4));
    cache.put((2, 0), &block(2, 4));
    cache.put((1, 0), &block(9, 4));
    assert_eq!(cache.get((1, 0)).as_deref(), Some(&[1_u8; 4][..]));
    cache.put((3, 0), &block(3, 4));
    assert!(cache.get((2, 0)).is_none());
    assert!(cache.get((1, 0)).is_some() && cache.get((3, 0)).is_some());
    cache.put((4, 0), &block(4, 11));
    assert!(cache.get((4, 0)).is_none() && cache.get((1, 0)).is_none() && cache.get((3, 0)).is_none());
    cache.put((5, 0), &block(5, 10));
    assert!(cache.get((5, 0)).is_some());
}

#[test]
fn a_file_with_any_byte_changed_or_cut_is_damaged_not_misread() -> Tested {
    let (files, deadline) = memory();
    let path = Path::new("one");
    let bytes = packed(&[("a", b"alpha"), ("b", b"beta")]);
    let damaged = Err(Failure::Damaged(path.to_owned()));
    for place in 0..bytes.len() {
        let files = files.restarted();
        files.write(path, &bytes)?;
        files.damage(path, place);
        let cache = Cache::new(1 << 20);
        let io = Io { files: &files, cache: &cache, deadline };
        let read =
            Container::open(io, path).and_then(|container| Ok((container.whole(io, "a")?, container.whole(io, "b")?)));
        let head = place < 8;
        assert!(read == damaged.clone().map(|()| (Vec::new(), Vec::new())) || (head && read.is_ok()), "byte {place}");
    }
    for length in [0, 5, 23, bytes.len() - 1] {
        let files = files.restarted();
        files.write(path, bytes.get(..length).unwrap_or_default())?;
        let cache = Cache::new(0);
        assert!(Container::open(Io { files: &files, cache: &cache, deadline }, path).is_err(), "length {length}");
    }
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    assert_eq!(Container::open(io, Path::new("absent")).err(), Some(Failure::Missing("absent".into())));
    Ok(())
}
