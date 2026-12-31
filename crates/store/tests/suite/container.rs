use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::checksum;
use sift_core::time::{Clock, Deadline};
use sift_core::wire::Writer;
use sift_store::cache::{BlockKey, Cache};
use sift_store::container::{BLOCK, Container, Imprint, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Io, Space};
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn memory() -> (Memory, Deadline) {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
    (Memory::from(clock), deadline)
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
    files.write(
        path,
        &packed(&[
            Tagged { tag: "small", bytes: b"hello" },
            Tagged { tag: "empty", bytes: b"" },
            Tagged { tag: "big", bytes: &big },
        ])
        .bytes,
    )?;
    let before = files.faults.reads();
    let container = Container::open(io, path)?;
    assert_eq!(files.faults.reads() - before, 3);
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
    files.write(path, &packed(&[Tagged { tag: "big", bytes: &big() }]).bytes)?;
    let container = Container::open(io, path)?;
    let every = 0..container.length("big");
    container.read(io, "big", every.clone())?;
    let after_first = files.faults.reads();
    container.read(io, "big", every.clone())?;
    Container::open(io, path)?.read(io, "big", 5..BLOCK + 9)?;
    assert_eq!(files.faults.reads() - after_first, 3);
    let none = Cache::new(0);
    container.read(Io { files: &files, cache: &none, deadline }, "big", every)?;
    assert_eq!(files.faults.reads() - after_first, 4);
    Ok(())
}

const fn key(file: u64) -> BlockKey {
    BlockKey { file, block: 0 }
}

#[test]
fn a_cache_keeps_the_blocks_used_last_within_its_budget() {
    let cache = Cache::new(10);
    let block = |fill: u8, length: usize| -> Arc<[u8]> { vec![fill; length].into() };
    assert_eq!(cache.get(key(1)), None);
    cache.put(key(1), &block(1, 4));
    cache.put(key(2), &block(2, 4));
    cache.put(key(1), &block(9, 4));
    assert_eq!(cache.get(key(1)).as_deref(), Some(&[1_u8; 4][..]));
    cache.put(key(3), &block(3, 4));
    assert_eq!(cache.get(key(2)), None);
    assert_eq!(
        (cache.get(key(1)).as_deref(), cache.get(key(3)).as_deref()),
        (Some(&[1_u8; 4][..]), Some(&[3_u8; 4][..]))
    );
    cache.put(key(4), &block(4, 11));
    assert_eq!((cache.get(key(4)), cache.get(key(1)), cache.get(key(3))), (None, None, None));
    cache.put(key(5), &block(5, 10));
    assert_eq!(cache.get(key(5)).as_deref(), Some(&[5_u8; 10][..]));
}

#[test]
fn a_file_with_any_byte_changed_or_cut_is_damaged_not_misread() -> Tested {
    let (files, deadline) = memory();
    let path = Path::new("one");
    let bytes = packed(&[Tagged { tag: "a", bytes: b"alpha" }, Tagged { tag: "b", bytes: b"beta" }]).bytes;
    for place in 0..bytes.len() {
        let files = files.faults.restarted();
        files.write(path, &bytes)?;
        files.faults.damage(path, place);
        let cache = Cache::new(1 << 20);
        let io = Io { files: &files, cache: &cache, deadline };
        let read =
            Container::open(io, path).and_then(|container| Ok((container.whole(io, "a")?, container.whole(io, "b")?)));
        assert_eq!(read, Err(Failure::Damaged(path.to_owned())), "byte {place}");
    }
    for length in [0, 5, 23, bytes.len() - 1] {
        let files = files.faults.restarted();
        files.write(path, bytes.get(..length).unwrap_or_default())?;
        let cache = Cache::new(0);
        let opened = Container::open(Io { files: &files, cache: &cache, deadline }, path);
        assert_eq!(opened.err(), Some(Failure::Damaged(path.to_owned())), "length {length}");
    }
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    assert_eq!(Container::open(io, Path::new("absent")).err(), Some(Failure::Missing("absent".into())));
    Ok(())
}

struct Clipped<'a> {
    inner: &'a Memory,
    clip: usize,
}

impl Space for Clipped<'_> {}

impl Files for Clipped<'_> {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let mut bytes = self.inner.read(path, from, length, deadline)?;
        bytes.truncate(bytes.len().saturating_sub(self.clip));
        Ok(bytes)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.erase(folder)
    }
}

#[test]
fn a_read_that_returns_fewer_bytes_than_asked_is_damaged_never_a_shorter_table() -> Tested {
    let (files, deadline) = memory();
    let (path, cache) = (Path::new("one"), Cache::new(0));
    files.write(path, &packed(&[Tagged { tag: "big", bytes: &big() }]).bytes)?;
    let whole = Io { files: &files, cache: &cache, deadline };
    let container = Container::open(whole, path)?;
    let damaged = Failure::Damaged(path.to_owned());
    for clip in [1, 8, 23, 24, usize::try_from(BLOCK / 2)?, usize::try_from(BLOCK)?] {
        let short = Clipped { inner: &files, clip };
        let io = Io { files: &short, cache: &cache, deadline };
        assert_eq!(Container::open(io, path).err(), Some(damaged.clone()), "open, clip {clip}");
        assert_eq!(container.whole(io, "big"), Err(damaged.clone()), "whole, clip {clip}");
        assert_eq!(container.read(io, "big", 3..BLOCK + 9), Err(damaged.clone()), "range, clip {clip}");
        assert_eq!(io.whole(path), Err(damaged.clone()), "file, clip {clip}");
    }
    Ok(())
}

struct Tail {
    size: usize,
    footer: usize,
}

fn tail(file: &[u8]) -> Result<Tail, Box<dyn std::error::Error>> {
    let (rest, tail) = file.split_last_chunk::<24>().ok_or("a tail")?;
    let (size, _) = tail.split_first_chunk::<8>().ok_or("a size")?;
    let size = usize::try_from(u64::from_le_bytes(*size))?;
    let footer = rest.len().checked_sub(size).ok_or("a footer")?;
    Ok(Tail { size, footer })
}

#[test]
fn a_footer_that_points_past_the_file_is_damaged() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    let path = Path::new("store/forged");
    let mut footer = Writer::default();
    footer.number(1);
    footer.text("a");
    footer.number(5);
    footer.byte(0);
    footer.long(7);
    let footer = footer.finish();
    let magic = b"SIFT4\0\0\x04";
    let mut bytes = magic.to_vec();
    bytes.push(9);
    bytes.extend_from_slice(&footer);
    let size = u64::try_from(footer.len())?;
    bytes.extend_from_slice(&size.to_le_bytes());
    bytes.extend_from_slice(&checksum(&footer).to_le_bytes());
    bytes.extend_from_slice(magic);
    files.write(path, &bytes)?;
    assert_eq!(Container::open(io, path).err(), Some(Failure::Damaged(path.to_owned())));
    Ok(())
}

#[test]
fn a_footer_that_does_not_read_as_sections_is_damaged_though_its_checksum_holds() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(64 << 20);
    let io = Io { files: &files, cache: &cache, deadline };
    let whole = packed(&[Tagged { tag: "small", bytes: b"hello" }]).bytes;
    let held = tail(&whole)?;
    let footer = [0xff_u8; 3];
    assert!(held.size > footer.len());
    let mut forged = whole.get(..held.footer).unwrap_or_default().to_vec();
    forged.extend_from_slice(&footer);
    forged.extend_from_slice(&3_u64.to_le_bytes());
    forged.extend_from_slice(&checksum(&footer).to_le_bytes());
    forged.extend_from_slice(whole.last_chunk::<8>().ok_or("a magic")?);
    let path = Path::new("store/forged");
    files.write(path, &forged)?;
    assert_eq!(Container::open(io, path).err(), Some(Failure::Damaged(path.to_owned())));
    Ok(())
}

#[test]
fn a_block_in_the_cache_that_is_shorter_than_its_section_says_is_refused_not_misread() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(64 << 20);
    let io = Io { files: &files, cache: &cache, deadline };
    let whole = packed(&[Tagged { tag: "small", bytes: b"hello" }]);
    let path = Path::new("store/short");
    files.write(path, &whole.bytes)?;
    let container = Container::open(io, path)?;
    assert_eq!(container.imprint(), whole.imprint);
    cache.put(BlockKey { file: whole.imprint.identity, block: 8 }, &Arc::from(&b"he"[..]));
    assert_eq!(container.read(io, "small", 0..5), Err(Failure::Damaged(path.to_owned())));
    Ok(())
}

#[test]
fn a_container_without_sections_opens_and_holds_nothing() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(64 << 20);
    let io = Io { files: &files, cache: &cache, deadline };
    let path = Path::new("store/empty");
    files.write(path, &packed(&[]).bytes)?;
    let container = Container::open(io, path)?;
    assert_eq!((container.length("any"), container.whole(io, "any")), (0, Err(Failure::Damaged(path.to_owned()))));
    Ok(())
}

#[test]
fn a_file_is_sound_only_if_it_is_the_one_named_and_every_block_of_it_holds() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    let big = big();
    let whole = packed(&[Tagged { tag: "small", bytes: b"hello" }, Tagged { tag: "big", bytes: &big }]);
    let path = Path::new("store/one");
    files.write(path, &whole.bytes)?;
    assert_eq!(Container::sound(io, path, whole.imprint), Ok(()));
    let other = Imprint { identity: whole.imprint.identity ^ 1, ..whole.imprint };
    let damaged = Err(Failure::Damaged(path.to_owned()));
    assert_eq!(Container::sound(io, path, other), damaged);
    assert_eq!(Container::sound(io, Path::new("absent"), whole.imprint), Err(Failure::Missing("absent".into())));
    files.faults.damage(path, 70_000);
    assert_eq!(Container::open(io, path).map(|container| container.imprint()), Ok(whole.imprint));
    assert_eq!(Container::sound(io, path, whole.imprint), damaged);
    Ok(())
}

#[test]
fn a_file_is_checked_in_runs_so_that_only_one_run_of_it_is_held_at_once() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    let run: u64 = 8 << 20;
    let long = vec![7_u8; usize::try_from(run + BLOCK)?];
    let whole = packed(&[Tagged { tag: "long", bytes: &long }]);
    let path = Path::new("store/long");
    files.write(path, &whole.bytes)?;
    let before = files.faults.reads();
    Container::open(io, path)?;
    let opening = files.faults.reads().saturating_sub(before);
    let opened = files.faults.reads();
    Container::sound(io, path, whole.imprint)?;
    assert_eq!(files.faults.reads().saturating_sub(opened), opening.saturating_add(2));
    Ok(())
}

#[test]
fn blocks_not_cached_are_fetched_in_runs_that_stop_at_a_cached_block() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(64 << 20);
    let io = Io { files: &files, cache: &cache, deadline };
    let path = Path::new("store/one");
    let big = big();
    files.write(path, &packed(&[Tagged { tag: "big", bytes: &big }]).bytes)?;
    let container = Container::open(io, path)?;
    assert_eq!(
        container.read(io, "big", BLOCK..BLOCK.saturating_add(1))?,
        big.get(usize::try_from(BLOCK)?..=usize::try_from(BLOCK)?).unwrap_or_default()
    );
    let before = files.faults.reads();
    assert_eq!(container.read(io, "big", 0..container.length("big"))?, big);
    assert_eq!(files.faults.reads() - before, 2);
    Ok(())
}

#[test]
fn a_section_of_more_than_one_run_of_blocks_is_fetched_in_runs() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    let path = Path::new("store/one");
    let long: Vec<u8> = (0..=BLOCK * 128).map(|place| u8::try_from(place % 241).unwrap_or(0)).collect();
    files.write(path, &packed(&[Tagged { tag: "long", bytes: &long }]).bytes)?;
    let container = Container::open(io, path)?;
    let before = files.faults.reads();
    assert_eq!(container.whole(io, "long")?, long);
    assert_eq!(files.faults.reads() - before, 2);
    assert_eq!(container.read(io, "long", 0..container.length("long"))?, long);
    assert_eq!(files.faults.reads() - before, 4);
    Ok(())
}

#[test]
fn a_footer_that_names_an_unknown_grain_is_damaged() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    for (grain, opens) in [(0, true), (1, true), (2, true), (3, false), (u8::MAX, false)] {
        let name = format!("store/grained-{grain}");
        let path = Path::new(&name);
        let mut footer = Writer::default();
        footer.number(1);
        footer.text("a");
        footer.number(5);
        footer.byte(grain);
        footer.long(checksum(b"hello"));
        let footer = footer.finish();
        let magic = b"SIFT4\0\0\x04";
        let mut bytes = magic.to_vec();
        bytes.extend_from_slice(b"hello");
        bytes.extend_from_slice(&footer);
        bytes.extend_from_slice(&u64::try_from(footer.len())?.to_le_bytes());
        bytes.extend_from_slice(&checksum(&footer).to_le_bytes());
        bytes.extend_from_slice(magic);
        files.write(path, &bytes)?;
        let read = Container::open(io, path).and_then(|container| container.whole(io, "a"));
        let expected = if opens { Ok(b"hello".to_vec()) } else { Err(Failure::Damaged(path.to_owned())) };
        assert_eq!(read, expected, "grain {grain}");
    }
    Ok(())
}
