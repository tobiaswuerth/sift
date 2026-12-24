use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::container::{BLOCK, Container, FINE, Grain, MOST_FILE_SECTIONS, Packer, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::spool::Spool;
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, bytes_read, refuse_a_removal};
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const SPILL: usize = 17 << 20;

fn memory() -> (Memory, Deadline) {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
    (Memory::from(clock), deadline)
}

fn stored(files: &Memory, path: &Path) -> Result<Vec<u8>, Failure> {
    let (length, clock) = (files.length(path)?, Arc::new(Still::default()));
    files.read(path, 0, length, Deadline::within(clock.as_ref(), Duration::from_secs(5)))
}

#[test]
fn a_container_of_64_sections_opens_and_one_of_65_is_damaged() -> Tested {
    let (files, deadline) = memory();
    let cache = Cache::new(64 << 20);
    let io = Io { files: &files, cache: &cache, deadline };
    assert_eq!(MOST_FILE_SECTIONS, 64);
    let tags: Vec<String> = (0..=MOST_FILE_SECTIONS).map(|number| format!("s{number}")).collect();
    let all: Vec<Tagged<'_>> = tags.iter().map(|tag| Tagged { tag, bytes: tag.as_bytes() }).collect();
    let (_, most) = all.split_last().ok_or("sections")?;
    let (held, refused) = (Path::new("store/most"), Path::new("store/more"));
    files.write(held, &packed(most).bytes)?;
    files.write(refused, &packed(&all).bytes)?;
    assert_eq!(Container::open(io, held)?.whole(io, "s63")?, b"s63");
    assert_eq!(Container::open(io, refused).err(), Some(Failure::Damaged(refused.to_owned())));
    Ok(())
}

#[test]
fn a_packer_writes_the_file_that_packed_describes_across_block_boundaries() -> Tested {
    let (files, deadline) = memory();
    let path = Path::new("one");
    let mut random = Seeded::new(5);
    let first = random.bytes(usize::try_from(BLOCK)? * 2 + 17);
    let second = random.bytes(5);
    let mut packer = Packer::begin(files.create(path)?, "first")?;
    let (head, rest) = first.split_at(100);
    packer.write(head)?;
    assert_eq!(packer.written(), 100);
    packer.write(rest)?;
    assert_eq!(packer.written(), u64::try_from(first.len())?);
    packer.section("empty")?;
    assert_eq!(packer.written(), 0);
    packer.section("second")?;
    packer.write(&second)?;
    assert_eq!(packer.written(), 5);
    let imprint = packer.finish()?;
    let expected = packed(&[
        Tagged { tag: "first", bytes: &first },
        Tagged { tag: "empty", bytes: b"" },
        Tagged { tag: "second", bytes: &second },
    ]);
    assert_eq!(stored(&files, path)?, expected.bytes);
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    assert_eq!((imprint, imprint.length), (expected.imprint, files.length(path)?));
    assert_eq!(Container::open(io, path)?.imprint(), imprint);
    let container = Container::open(io, path)?;
    assert_eq!(container.whole(io, "first")?, first);
    assert_eq!(container.whole(io, "second")?, second);
    Ok(())
}

#[test]
fn a_spool_that_stays_small_is_poured_from_memory_and_leaves_no_file() -> Tested {
    let (files, deadline) = memory();
    let mut spool = Spool::new(&files, Path::new("tmp/section").to_owned());
    spool.append(b"hello ")?;
    spool.append(b"world")?;
    assert_eq!(spool.written(), 11);
    assert_eq!(files.faults.changes(), 0);
    let mut packer = Packer::begin(files.create(Path::new("one"))?, "text")?;
    spool.pour(&mut packer, deadline)?;
    packer.finish()?;
    assert_eq!(files.faults.paths(), [Path::new("one").to_owned()]);
    assert_eq!(stored(&files, Path::new("one"))?, packed(&[Tagged { tag: "text", bytes: b"hello world" }]).bytes);
    Ok(())
}

#[test]
fn a_spool_whose_file_another_program_holds_is_poured_whole_and_leaves_the_file_to_the_sweep() -> Tested {
    for failure in [Failure::Barred { path: "tmp/section".into(), tries: 12 }, Failure::Missing("tmp/section".into())] {
        let (files, deadline) = memory();
        let mut spool = Spool::new(&files, Path::new("tmp/section").to_owned());
        spool.append(b"hello world")?;
        spool.spill()?;
        refuse_a_removal(&files.faults, "section", failure);
        let mut packer = Packer::begin(files.create(Path::new("one"))?, "text")?;
        spool.pour(&mut packer, deadline)?;
        packer.finish()?;
        let whole = packed(&[Tagged { tag: "text", bytes: b"hello world" }]).bytes;
        assert_eq!((stored(&files, Path::new("one"))?, files.faults.paths().len()), (whole, 2));
    }
    Ok(())
}

#[test]
fn a_spool_past_sixteen_mebibytes_spills_to_its_file_and_is_removed_once_poured() -> Tested {
    let (files, deadline) = memory();
    let (spooled, one) = (Path::new("tmp/section").to_owned(), Path::new("one").to_owned());
    let bytes = Seeded::new(9).bytes(SPILL);
    let mut spool = Spool::new(&files, spooled.clone());
    for chunk in bytes.chunks(1 << 20) {
        spool.append(chunk)?;
    }
    assert_eq!(files.faults.paths(), std::slice::from_ref(&spooled));
    assert_eq!(spool.written(), u64::try_from(SPILL)?);
    let mut packer = Packer::begin(files.create(&one)?, "big")?;
    spool.pour(&mut packer, deadline)?;
    packer.finish()?;
    assert_eq!(files.faults.paths(), std::slice::from_ref(&one));
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    assert_eq!(Container::open(io, &one)?.whole(io, "big")?, bytes);
    Ok(())
}

#[test]
fn a_spool_dropped_before_it_is_poured_removes_its_file() -> Tested {
    let (files, _) = memory();
    let mut spool = Spool::new(&files, Path::new("tmp/section").to_owned());
    spool.append(&vec![1; SPILL])?;
    assert_eq!(files.faults.paths(), [Path::new("tmp/section").to_owned()]);
    drop(spool);
    assert_eq!(files.faults.paths(), Vec::<std::path::PathBuf>::new());
    Ok(())
}

#[test]
fn a_spool_that_cannot_create_its_file_says_so() {
    let (files, _) = memory();
    files.faults.crash_at(0);
    let mut spool = Spool::new(&files, Path::new("tmp/section").to_owned());
    let failed = spool.append(&vec![1; SPILL]).err().map(|failure| failure.to_string());
    assert_eq!(failed, Some("tmp/section: the process crashed".to_owned()));
}

const GIVEN_UP: &str = "an earlier write to this file failed";

fn spool_after_failed_spill(files: &Memory) -> Spool<'_> {
    files.faults.crash_at(1);
    let mut spool = Spool::new(files, Path::new("tmp/section").to_owned());
    let first = spool.append(&vec![1; SPILL]).err().map(|failure| failure.to_string());
    assert_eq!(first, Some("tmp/section: the process crashed".to_owned()));
    spool
}

#[test]
fn a_spool_whose_spill_failed_refuses_to_take_more() {
    let (files, _) = memory();
    let mut spool = spool_after_failed_spill(&files);
    let refused = spool.append(&vec![2; SPILL]).err();
    assert!(matches!(&refused, Some(Failure::Refused { reason, .. }) if reason.starts_with(GIVEN_UP)), "{refused:?}");
}

#[test]
fn a_spool_whose_spill_failed_refuses_to_be_poured() -> Tested {
    let (files, deadline) = memory();
    let (target, _) = memory();
    let mut packer = Packer::begin(target.create(Path::new("one"))?, "text")?;
    let spool = spool_after_failed_spill(&files);
    let refused = spool.pour(&mut packer, deadline).err();
    assert!(matches!(&refused, Some(Failure::Refused { reason, .. }) if reason.starts_with(GIVEN_UP)), "{refused:?}");
    Ok(())
}

#[test]
fn a_spool_that_stays_small_is_read_back_from_memory_and_closes_without_a_file() -> Tested {
    let (files, deadline) = memory();
    let mut spool = Spool::new(&files, Path::new("tmp/section").to_owned());
    spool.append(b"hello ")?;
    spool.append(b"world")?;
    let spooled = spool.spooled()?;
    assert_eq!(spooled.length(), 11);
    assert_eq!(spooled.read(0, 11, deadline)?, b"hello world");
    assert_eq!(spooled.read(6, 5, deadline)?, b"world");
    assert_eq!(spooled.read(11, 0, deadline)?, b"");
    let damaged = Err(Failure::Damaged(Path::new("tmp/section").to_owned()));
    assert_eq!(spooled.read(7, 5, deadline), damaged);
    assert_eq!(spooled.read(u64::MAX, 2, deadline), damaged);
    spooled.close()?;
    assert_eq!((files.faults.changes(), files.faults.reads()), (0, 0));
    Ok(())
}

#[test]
fn a_spool_spilled_before_it_is_full_is_read_back_from_its_file_and_removes_it_when_closed() -> Tested {
    let (files, deadline) = memory();
    let section = Path::new("tmp/section").to_owned();
    let mut spool = Spool::new(&files, section.clone());
    spool.append(b"hello ")?;
    spool.spill()?;
    assert_eq!(stored(&files, &section)?, b"hello ");
    spool.append(b"world")?;
    assert_eq!(spool.written(), 11);
    let spooled = spool.spooled()?;
    assert_eq!(stored(&files, &section)?, b"hello world");
    assert_eq!((spooled.length(), spooled.read(4, 4, deadline)?), (11, b"o wo".to_vec()));
    assert_eq!(spooled.read(7, 5, deadline), Err(Failure::Damaged(section)));
    spooled.close()?;
    assert_eq!(files.faults.paths(), Vec::<std::path::PathBuf>::new());
    Ok(())
}

#[test]
fn what_was_spooled_to_a_file_removes_it_when_dropped_and_says_so_when_closing_fails() -> Tested {
    let (files, _) = memory();
    let section = Path::new("tmp/section").to_owned();
    let mut spool = Spool::new(&files, section.clone());
    spool.append(b"hello")?;
    spool.spill()?;
    drop(spool.spooled()?);
    assert_eq!(files.faults.paths(), Vec::<std::path::PathBuf>::new());
    let mut again = Spool::new(&files, section.clone());
    again.append(b"hello")?;
    again.spill()?;
    let spooled = again.spooled()?;
    files.faults.refuse_at(files.faults.changes());
    let refused = spooled.close().err().map(|failure| failure.to_string());
    assert_eq!(refused, Some("tmp/section: the fake files refused this write".to_owned()));
    assert_eq!(files.faults.paths(), std::slice::from_ref(&section));
    files.remove(&section)?;
    let mut held = Spool::new(&files, section.clone());
    held.append(b"hello")?;
    held.spill()?;
    let kept = held.spooled()?;
    refuse_a_removal(&files.faults, "section", Failure::Barred { path: section.clone(), tries: 1 });
    assert_eq!(kept.close(), Ok(()));
    assert_eq!(files.faults.paths(), [section]);
    Ok(())
}

#[test]
fn a_spool_whose_spill_failed_refuses_to_be_read_back() {
    let (files, _) = memory();
    let refused = spool_after_failed_spill(&files).spooled().err();
    assert!(matches!(&refused, Some(Failure::Refused { reason, .. }) if reason.starts_with(GIVEN_UP)), "{refused:?}");
}

#[derive(Debug, PartialEq, Eq)]
struct Walked {
    bytes: Vec<u8>,
    reads: u64,
    read: u64,
}

struct Grained {
    files: Memory,
    deadline: Deadline,
    coarse: Vec<u8>,
    fine: Vec<u8>,
}

fn grained(path: &Path) -> Result<Grained, Failure> {
    let (files, deadline) = memory();
    let mut random = Seeded::new(23);
    let (coarse, fine) = (random.bytes(200_000), random.bytes(200_000));
    let mut packer = Packer::begin_in(files.create(path)?, "first", Grain::Fine)?;
    packer.write(&fine)?;
    packer.section("coarse")?;
    packer.write(&coarse)?;
    packer.section_in("last", Grain::Scattered)?;
    packer.write(&fine)?;
    packer.finish()?;
    Ok(Grained { files, deadline, coarse, fine })
}

#[test]
fn a_range_of_a_fine_section_reads_blocks_of_4_kibibytes_and_one_of_a_coarse_section_64() -> Tested {
    let path = Path::new("grained");
    let Grained { files, deadline, coarse, fine } = grained(path)?;
    let cache = Cache::new(0);
    let io = Io { files: &files, cache: &cache, deadline };
    let container = Container::open(io, path)?;
    let mut read = Vec::new();
    for (tag, held) in [("first", &fine), ("coarse", &coarse), ("last", &fine)] {
        let before = bytes_read(&files.faults);
        let got = container.read(io, tag, 10_000..10_100)?;
        assert_eq!(Some(got.as_slice()), held.get(10_000..10_100), "{tag}");
        read.push(bytes_read(&files.faults).saturating_sub(before));
    }
    assert_eq!([Grain::Fine, Grain::Coarse, Grain::Scattered].map(Grain::block), [FINE, BLOCK, FINE]);
    assert_eq!((FINE, BLOCK, read), (4 << 10, 64 << 10, vec![4_096, 65_536, 4_096]));
    Ok(())
}

#[test]
fn sections_of_both_block_sizes_read_back_every_range_and_whole() -> Tested {
    let path = Path::new("grained");
    let Grained { files, deadline, coarse, fine } = grained(path)?;
    let cache = Cache::new(8 << 20);
    let io = Io { files: &files, cache: &cache, deadline };
    let container = Container::open(io, path)?;
    let mut random = Seeded::new(29);
    for round in 0..200 {
        let from = usize::try_from(random.below(200_000))?;
        let until = from.saturating_add(usize::try_from(random.below(20_000))?).min(200_000);
        for (tag, held) in [("first", &fine), ("coarse", &coarse), ("last", &fine)] {
            let got = container.read(io, tag, u64::try_from(from)?..u64::try_from(until)?)?;
            assert_eq!(Some(got.as_slice()), held.get(from..until), "round {round} {tag}");
        }
    }
    assert_eq!((container.whole(io, "last")?, container.length("first")), (fine, 200_000));
    Container::sound(io, path, container.imprint())?;
    Ok(())
}

#[test]
fn a_small_block_is_kept_by_the_cache_unless_its_section_is_read_scattered() -> Tested {
    let path = Path::new("grained");
    let Grained { files, deadline, coarse: _, fine } = grained(path)?;
    let cache = Cache::new(8 << 20);
    let io = Io { files: &files, cache: &cache, deadline };
    let container = Container::open(io, path)?;
    let mut read = Vec::new();
    for tag in ["first", "coarse", "last"] {
        let before = files.faults.reads();
        for _ in 0..3 {
            container.read(io, tag, 10_000..10_100)?;
        }
        read.push(files.faults.reads().saturating_sub(before));
    }
    assert_eq!(read, [1, 1, 3]);
    assert_eq!(container.read(io, "first", 10_000..10_100)?, fine.get(10_000..10_100).unwrap_or_default());
    Ok(())
}

#[test]
fn a_cache_that_reads_ahead_walks_small_blocks_in_reads_of_64_kibibytes() -> Tested {
    let path = Path::new("grained");
    let Grained { files, deadline, coarse, fine } = grained(path)?;
    let walked = |cache: &Cache, tag: &str| -> Result<Walked, Failure> {
        let io = Io { files: &files, cache, deadline };
        let container = Container::open(io, path)?;
        let (reads, before) = (files.faults.reads(), bytes_read(&files.faults));
        let mut bytes = Vec::new();
        for from in (0..200_000).step_by(1_000) {
            bytes.extend(container.read(io, tag, from..from.saturating_add(1_000))?);
        }
        let read = bytes_read(&files.faults).saturating_sub(before);
        Ok(Walked { bytes, reads: files.faults.reads().saturating_sub(reads), read })
    };
    let (ahead, alone) = (Cache::reading_ahead(8 << 20), Cache::new(8 << 20));
    assert_eq!(walked(&alone, "first")?, Walked { bytes: fine.clone(), reads: 49, read: 200_000 });
    assert_eq!(walked(&ahead, "first")?, Walked { bytes: fine.clone(), reads: 4, read: 200_000 });
    assert_eq!(walked(&ahead, "coarse")?, Walked { bytes: coarse, reads: 4, read: 200_000 });
    assert_eq!(walked(&ahead, "last")?.bytes, fine);
    Ok(())
}

#[test]
fn reading_ahead_starts_at_the_block_asked_for_and_stops_at_a_kept_one() -> Tested {
    let path = Path::new("grained");
    let Grained { files, deadline, coarse: _, fine } = grained(path)?;
    let cache = Cache::reading_ahead(8 << 20);
    let io = Io { files: &files, cache: &cache, deadline };
    let container = Container::open(io, path)?;
    let mut read = Vec::new();
    for range in [40_960..40_970, 0..10, 65_530..65_540, 4_096..40_000] {
        let before = bytes_read(&files.faults);
        let place = usize::try_from(range.start)?..usize::try_from(range.end)?;
        assert_eq!(Some(container.read(io, "first", range)?.as_slice()), fine.get(place));
        read.push(bytes_read(&files.faults).saturating_sub(before));
    }
    assert_eq!(read, [24_576, 40_960, 65_536, 0]);
    Ok(())
}
