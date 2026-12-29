use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::catalog::{Catalog, Entry, State};
use sift_store::container::FINE;
use sift_store::files::Io;
use sift_store::manifest::{Layered, catalog_name};
use sift_store::publish::place;
use sift_testkit::catalogs::{encoded, sifted};
use sift_testkit::clock::Still;
use sift_testkit::imprints::layers;
use sift_testkit::memory::{Memory, bytes_read};

type Tested = Result<(), Box<dyn std::error::Error>>;

const FOLDER: &str = "store";
const OLD: u64 = 1_000;
const NEWER: u64 = 4;
const LOOKUPS: u64 = 200;
const LARGE: u64 = 10_000;

fn held(path: String, number: u64) -> Entry {
    let content = Some(ContentHash::of(&number.to_le_bytes()));
    Entry { path, state: State::Entered { size: 1, changed: 1, content } }
}

fn layered(files: &Memory, deadline: Deadline, cache: &Cache) -> Result<Catalog, Box<dyn std::error::Error>> {
    let folder = Path::new(FOLDER);
    let old: Vec<Entry> = (0..OLD).map(|number| held(format!("old/{number:04}"), number)).collect();
    place(files, folder, &catalog_name(1), &encoded(&old)?.bytes)?;
    for layer in 0..NEWER {
        let newer: Vec<Entry> = (0..50).map(|number| held(format!("new{layer}/{number:02}"), number)).collect();
        place(files, folder, &catalog_name(layer.saturating_add(2)), &encoded(&newer)?.bytes)?;
    }
    let ids: Vec<u64> = (1..=NEWER.saturating_add(1)).collect();
    let io = Io { files, cache, deadline };
    Ok(Catalog::open(io, folder, &layers(io, folder, &ids)?, &Catalog::default())?)
}

#[test]
fn a_lookup_reads_a_block_only_of_the_layer_that_holds_the_path() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
    let (files, cache) = (Memory::from(clock), Cache::new(0));
    let catalog = layered(&files, deadline, &cache)?;
    let io = Io { files: &files, cache: &cache, deadline };
    let before = files.faults.reads();
    for number in (0..OLD).step_by(usize::try_from(OLD / LOOKUPS)?) {
        let path = format!("old/{number:04}");
        assert_eq!(catalog.get(io, &path)?, Some(held(path.clone(), number)));
    }
    let read = files.faults.reads() - before;
    assert!((LOOKUPS..LOOKUPS + LOOKUPS / 10).contains(&read), "{read} reads for {LOOKUPS} lookups");
    Ok(())
}

#[test]
fn a_lookup_of_a_path_no_layer_holds_reads_almost_nothing() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
    let (files, cache) = (Memory::from(clock), Cache::new(0));
    let catalog = layered(&files, deadline, &cache)?;
    let io = Io { files: &files, cache: &cache, deadline };
    let before = files.faults.reads();
    for number in 0..LOOKUPS {
        assert_eq!(catalog.get(io, &format!("old/{number:04}x"))?, None);
    }
    let read = files.faults.reads() - before;
    assert!(read <= LOOKUPS / 10, "{read} reads for {LOOKUPS} lookups of absent paths");
    Ok(())
}

#[test]
fn a_sieve_says_maybe_for_every_path_it_holds_and_no_for_most_others() -> Tested {
    use sift_store::sieve::{Probe, Sieve};
    let held: Vec<String> = (0..1_000).map(|number| format!("notes/{number}.md")).collect();
    let sieve = Sieve::read(sifted(held.iter().map(String::as_str)))?;
    assert!(held.iter().all(|path| sieve.maybe(&Probe::of(path))));
    let wrong = (0..1_000).filter(|number| sieve.maybe(&Probe::of(&format!("other/{number}.md")))).count();
    assert!(wrong < 30, "{wrong} of 1000 other paths passed");
    let empty = Sieve::read(sifted(std::iter::empty()))?;
    assert!(!empty.maybe(&Probe::of("anything")));
    Ok(())
}

#[test]
fn sieve_bytes_that_are_none_or_no_whole_words_are_damaged() {
    use sift_core::wire::Damaged;
    use sift_store::sieve::Sieve;
    for bytes in [&[][..], &[0; 7], &[0; 9]] {
        assert_eq!(Sieve::read(bytes.to_vec()).err(), Some(Damaged), "{} bytes", bytes.len());
    }
}

#[test]
fn the_first_holders_of_a_content_held_by_thousands_cost_a_few_reads() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
    let (files, cache) = (Memory::from(clock), Cache::new(0));
    let folder = Path::new(FOLDER);
    let copies: Vec<Entry> = (0..2_000).map(|number| held(format!("copy/{number:05}"), 7)).collect();
    place(&files, folder, &catalog_name(1), &encoded(&copies)?.bytes)?;
    let io = Io { files: &files, cache: &cache, deadline };
    let catalog = Catalog::open(io, folder, &layers(io, folder, &[1])?, &Catalog::default())?;
    let before = files.faults.reads();
    let first = catalog.holders(io, &ContentHash::of(&7_u64.to_le_bytes()), 10)?;
    let read = files.faults.reads() - before;
    assert_eq!(first, (0..10).map(|number| format!("copy/{number:05}")).collect::<Vec<_>>());
    assert!(read <= 40, "{read} reads for the first ten of 2000 holders");
    Ok(())
}

#[test]
fn a_content_sorting_first_among_several_hash_blocks_is_still_found() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
    let (files, cache) = (Memory::from(clock), Cache::new(0));
    let folder = Path::new(FOLDER);
    let rows: Vec<Entry> = (0..400).map(|number| held(format!("row/{number:04}"), number)).collect();
    place(&files, folder, &catalog_name(1), &encoded(&rows)?.bytes)?;
    let io = Io { files: &files, cache: &cache, deadline };
    let catalog = Catalog::open(io, folder, &layers(io, folder, &[1])?, &Catalog::default())?;
    let smallest = (0..400_u64).min_by_key(|number| ContentHash::of(&number.to_le_bytes())).unwrap_or_default();
    let found = catalog.holders(io, &ContentHash::of(&smallest.to_le_bytes()), 5)?;
    assert_eq!(found, [format!("row/{smallest:04}")]);
    Ok(())
}

#[test]
fn collecting_the_first_holder_of_a_layer_stops_the_layer_there() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
    let (files, cache) = (Memory::from(clock), Cache::new(0));
    let folder = Path::new(FOLDER);
    let copies: Vec<Entry> = (0..3).map(|number| held(format!("copy/{number}"), 7)).collect();
    place(&files, folder, &catalog_name(1), &encoded(&copies)?.bytes)?;
    let io = Io { files: &files, cache: &cache, deadline };
    let catalog = Catalog::open(io, folder, &layers(io, folder, &[1])?, &Catalog::default())?;
    let before = files.faults.reads();
    let first = catalog.holders(io, &ContentHash::of(&7_u64.to_le_bytes()), 1)?;
    assert_eq!((first, files.faults.reads() - before), (vec!["copy/0".to_owned()], 4));
    Ok(())
}

#[test]
fn a_probe_with_an_odd_high_half_steps_by_exactly_that_half() -> Tested {
    use sift_store::sieve::{Probe, Sieve, Sifting};
    let mut sifting = Sifting::new(1);
    sifting.add(&Probe::halves(0, 3));
    let bytes = sifting.finish();
    assert_eq!(bytes, 299_593_u64.to_le_bytes());
    assert!(Sieve::read(bytes)?.maybe(&Probe::halves(0, 3)));
    Ok(())
}

#[test]
fn a_probe_of_the_short_form_of_a_hash_is_the_probe_of_that_hash() {
    use sift_store::sieve::{Probe, Sifting};
    let sifted = |probe: &Probe| {
        let mut sifting = Sifting::new(40);
        sifting.add(probe);
        sifting.finish()
    };
    let hash = ContentHash::of(b"notes/a.md");
    assert_eq!(sifted(&Probe::short(hash.short())), sifted(&Probe::hashed(&hash)));
    assert_eq!(sifted(&Probe::short(hash.short())), sifted(&Probe::of("notes/a.md")));
    assert_eq!(sifted(&Probe::short(1 | (3 << 64))), sifted(&Probe::halves(1, 3)));
}

#[test]
fn a_lookup_in_a_large_layer_costs_the_small_blocks_it_lies_in_and_a_walk_reads_ahead() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
    let (files, folder) = (Memory::from(clock), Path::new("store"));
    let entries: Vec<Entry> = (0..LARGE).map(|number| held(format!("notes/{number:06}.md"), number)).collect();
    let layer = encoded(&entries)?;
    place(&files, folder, &catalog_name(1), &layer.bytes)?;
    let named = [Layered { id: 1, imprint: layer.imprint }];
    let opening = Cache::new(8 << 20);
    let catalog = Catalog::open(Io { files: &files, cache: &opening, deadline }, folder, &named, &Catalog::default())?;
    catalog.get(Io { files: &files, cache: &opening, deadline }, "notes/000000.md")?;
    let (looking, walking) = (Cache::new(8 << 20), Cache::reading_ahead(8 << 20));
    let before = bytes_read(&files.faults);
    let sought = Io { files: &files, cache: &looking, deadline };
    assert_eq!(catalog.get(sought, "notes/009000.md")?, Some(held("notes/009000.md".to_owned(), 9_000)));
    let read = bytes_read(&files.faults).saturating_sub(before);
    let (reads, mut seen) = (files.faults.reads(), Vec::new());
    catalog.scan(Io { files: &files, cache: &walking, deadline }, "", &mut |entry| {
        seen.push(entry);
        true
    })?;
    assert_eq!(seen, entries);
    assert_eq!((read, files.faults.reads().saturating_sub(reads)), (3 * FINE, 8));
    Ok(())
}
