use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_store::cache::Cache;
use sift_store::catalog::{self, Catalog, Entry, State};
use sift_store::files::Io;
use sift_store::manifest::catalog_name;
use sift_store::publish::placed;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

const FOLDER: &str = "store";
const OLD: u64 = 1_000;
const NEWER: u64 = 4;
const LOOKUPS: u64 = 200;

fn held(path: String, number: u64) -> Entry {
    let content = Some(ContentHash::of(&number.to_le_bytes()));
    Entry { path, state: State::Held { size: 1, changed: 1, content } }
}

/// One large layer of `old/…` paths under four small layers of other paths, opened without a block cache.
fn layered(files: &Memory, deadline: Deadline, cache: &Cache) -> Result<Catalog, Box<dyn std::error::Error>> {
    let folder = Path::new(FOLDER);
    let old: Vec<Entry> = (0..OLD).map(|number| held(format!("old/{number:04}"), number)).collect();
    placed(files, folder, &catalog_name(1), &catalog::encode(&old))?;
    for layer in 0..NEWER {
        let newer: Vec<Entry> = (0..50).map(|number| held(format!("new{layer}/{number:02}"), number)).collect();
        placed(files, folder, &catalog_name(layer + 2), &catalog::encode(&newer))?;
    }
    let ids: Vec<u64> = (1..=NEWER + 1).collect();
    Ok(Catalog::open(Io { files, cache, deadline }, folder, &ids, &Catalog::default())?)
}

#[test]
fn a_lookup_reads_a_block_only_of_the_layer_that_holds_the_path() -> Tested {
    let clock = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
    let (files, cache) = (Memory::new(clock), Cache::new(0));
    let catalog = layered(&files, deadline, &cache)?;
    let io = Io { files: &files, cache: &cache, deadline };
    let before = files.reads();
    for number in (0..OLD).step_by(usize::try_from(OLD / LOOKUPS)?) {
        let path = format!("old/{number:04}");
        assert_eq!(catalog.get(io, &path)?, Some(held(path.clone(), number)));
    }
    let read = files.reads() - before;
    // One block of the old layer each, and a few more where a newer layer's filter answers maybe.
    assert!((LOOKUPS..LOOKUPS + LOOKUPS / 10).contains(&read), "{read} reads for {LOOKUPS} lookups");
    Ok(())
}

#[test]
fn a_lookup_of_a_path_no_layer_holds_reads_almost_nothing() -> Tested {
    let clock = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
    let (files, cache) = (Memory::new(clock), Cache::new(0));
    let catalog = layered(&files, deadline, &cache)?;
    let io = Io { files: &files, cache: &cache, deadline };
    let before = files.reads();
    for number in 0..LOOKUPS {
        assert_eq!(catalog.get(io, &format!("old/{number:04}x"))?, None);
    }
    let read = files.reads() - before;
    assert!(read <= LOOKUPS / 10, "{read} reads for {LOOKUPS} lookups of absent paths");
    Ok(())
}

#[test]
fn a_sieve_says_maybe_for_every_path_it_holds_and_no_for_most_others() -> Tested {
    use sift_store::sieve::{Probe, Sieve};
    let held: Vec<String> = (0..1_000).map(|number| format!("notes/{number}.md")).collect();
    let sieve = Sieve::read(&Sieve::built(held.iter().map(String::as_str)))?;
    assert!(held.iter().all(|path| sieve.maybe(&Probe::of(path))));
    let wrong = (0..1_000).filter(|number| sieve.maybe(&Probe::of(&format!("other/{number}.md")))).count();
    assert!(wrong < 30, "{wrong} of 1000 other paths passed");
    let empty = Sieve::read(&Sieve::built(std::iter::empty()))?;
    assert!(!empty.maybe(&Probe::of("anything")));
    Ok(())
}

#[test]
fn the_first_holders_of_a_content_held_by_thousands_cost_a_few_reads() -> Tested {
    let clock = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
    let (files, cache) = (Memory::new(clock), Cache::new(0));
    let folder = Path::new(FOLDER);
    let copies: Vec<Entry> = (0..2_000).map(|number| held(format!("copy/{number:05}"), 7)).collect();
    placed(&files, folder, &catalog_name(1), &catalog::encode(&copies))?;
    let io = Io { files: &files, cache: &cache, deadline };
    let catalog = Catalog::open(io, folder, &[1], &Catalog::default())?;
    let before = files.reads();
    let first = catalog.holders(io, &ContentHash::of(&7_u64.to_le_bytes()), 10)?;
    let read = files.reads() - before;
    assert_eq!(first, (0..10).map(|number| format!("copy/{number:05}")).collect::<Vec<_>>());
    assert!(read <= 40, "{read} reads for the first ten of 2000 holders");
    Ok(())
}
