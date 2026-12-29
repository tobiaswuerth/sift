use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_core::wire::Writer;
use sift_store::cache::Cache;
use sift_store::catalog::{Catalog, Entry, State};
use sift_store::container::{Container, Imprint, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::manifest::{Conversion, FORMAT, Layered, Manifest, catalog_name};
use sift_store::publish::{newest, publish};
use sift_testkit::catalogs::{encoded, trial};
use sift_testkit::clock::Still;
use sift_testkit::imprints::layers;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const ROUNDS: u64 = 300;
const FOLDER: &str = "store";
const LIMITS: [u64; 8] = [0, 1, 127, 128, 65_536, 65_537, 4_294_967_296, u64::MAX];
const TAGS: [&str; 3] = ["alpha", "empty", "wide"];
const CATALOG_TAGS: [&str; 6] = ["counts", "rows", "blocks", "contents", "content-blocks", "paths"];
const PATHS: u64 = 300;
const CONTENTS: u64 = 7;

fn rig() -> (Memory, Cache, Deadline) {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
    (Memory::from(clock), Cache::new(1 << 20), deadline)
}

fn place(random: &mut Seeded, length: usize) -> usize {
    usize::try_from(random.below(wide(length))).unwrap_or(0)
}

fn flipped(random: &mut Seeded, bytes: &[u8]) -> Vec<u8> {
    let mut changed = bytes.to_vec();
    for _ in 0..=random.below(3) {
        let at = place(random, bytes.len());
        let bit = u8::try_from(random.below(8)).unwrap_or(0);
        changed.get_mut(at).into_iter().for_each(|byte| *byte ^= 1 << bit);
    }
    changed
}

fn truncated(random: &mut Seeded, bytes: &[u8]) -> Vec<u8> {
    let cut = place(random, bytes.len());
    bytes.get(..cut).unwrap_or_default().to_vec()
}

fn limited(random: &mut Seeded, bytes: &[u8]) -> Vec<u8> {
    let mut number = Writer::default();
    number.number(LIMITS.get(place(random, LIMITS.len())).copied().unwrap_or(0));
    let number = number.finish();
    let at = place(random, bytes.len());
    let mut changed = bytes.to_vec();
    let end = at.saturating_add(number.len()).min(bytes.len());
    changed.splice(at..end, number);
    changed
}

fn retailed(random: &mut Seeded, bytes: &[u8]) -> Vec<u8> {
    let mut changed = bytes.to_vec();
    let start = changed.len().saturating_sub(24);
    let size = LIMITS.get(place(random, LIMITS.len())).copied().unwrap_or(0);
    let sum = if random.below(2) == 0 { random.draw() } else { size };
    let tail = [size.to_le_bytes(), sum.to_le_bytes()].concat();
    changed.splice(start..start.saturating_add(16).min(bytes.len()), tail);
    changed
}

fn extended(random: &mut Seeded, bytes: &[u8]) -> Vec<u8> {
    let count = usize::try_from(random.below(40)).unwrap_or(0).saturating_add(1);
    [bytes, &random.bytes(count)].concat()
}

pub(crate) fn mutated(random: &mut Seeded, bytes: &[u8]) -> Vec<u8> {
    match random.below(6) {
        0 => truncated(random, bytes),
        1 => flipped(random, bytes),
        2 => limited(random, bytes),
        3 => retailed(random, bytes),
        4 => extended(random, bytes),
        _ => {
            let length = place(random, 64);
            random.bytes(length)
        }
    }
}

pub(crate) fn hostile(random: &mut Seeded, bytes: &[u8]) -> Vec<u8> {
    let changed = mutated(random, bytes);
    if changed == bytes { flipped(random, bytes) } else { changed }
}

fn pattern(length: u64) -> Vec<u8> {
    (0..length).map(|number| u8::try_from(number % 251).unwrap_or(0)).collect()
}

fn contents() -> Vec<Vec<u8>> {
    vec![b"alpha bytes".to_vec(), Vec::new(), pattern(2 * 65_536 + 100)]
}

fn container_bytes() -> Vec<u8> {
    let held = contents();
    let sections: Vec<Tagged<'_>> = TAGS.iter().zip(&held).map(|(tag, bytes)| Tagged { tag, bytes }).collect();
    packed(&sections).bytes
}

fn sections_of(bytes: &[u8]) -> Result<Vec<Vec<u8>>, Failure> {
    let (files, cache, deadline) = rig();
    let path = Path::new("one");
    files.write(path, bytes)?;
    let io = Io { files: &files, cache: &cache, deadline };
    let container = Container::open(io, path)?;
    TAGS.iter().map(|tag| container.whole(io, tag)).collect()
}

fn content(number: u64) -> ContentHash {
    ContentHash::of(&number.to_le_bytes())
}

fn path_of(number: u64) -> String {
    format!("dir/file{number:04}.md")
}

fn entries() -> Vec<Entry> {
    (0..PATHS)
        .map(|number| {
            let state = match number % 6 {
                0 => State::Gone,
                1 => State::Failed {
                    size: number,
                    changed: 3,
                    reason: "unreadable".to_owned(),
                    trial: trial(&mut Seeded::new(number)),
                },
                2 => State::Entered { size: number, changed: 4, content: None },
                3 => State::Unfolded {
                    size: number,
                    changed: 4,
                    content: content(number % CONTENTS),
                    converter: Conversion { name: "zip".to_owned(), version: number },
                },
                _ => State::Entered { size: number, changed: 4, content: Some(content(number % CONTENTS)) },
            };
            Entry { path: path_of(number), state }
        })
        .collect()
}

#[derive(Debug, PartialEq)]
struct Observed {
    found: Vec<Option<Entry>>,
    scanned: Vec<Entry>,
    holders: Vec<Vec<String>>,
}

fn observed(bytes: &[u8]) -> Result<Observed, Failure> {
    let (files, cache, deadline) = rig();
    files.write(&Path::new(FOLDER).join(catalog_name(1)), bytes)?;
    let io = Io { files: &files, cache: &cache, deadline };
    let catalog = Catalog::open(io, Path::new(FOLDER), &layers(io, Path::new(FOLDER), &[1])?, &Catalog::default())?;
    let found =
        (0..PATHS.saturating_add(2)).map(|number| catalog.get(io, &path_of(number))).collect::<Result<_, _>>()?;
    let mut scanned = Vec::new();
    catalog.scan(io, "", &mut |entry| {
        scanned.push(entry);
        true
    })?;
    let holders =
        (0..CONTENTS).map(|number| catalog.holders(io, &content(number), usize::MAX)).collect::<Result<_, _>>()?;
    Ok(Observed { found, scanned, holders })
}

pub(crate) fn damaged<T: PartialEq>(outcome: &Result<T, Failure>, pristine: &T) -> bool {
    match outcome {
        Ok(read) => read == pristine,
        Err(failure) => matches!(failure, Failure::Damaged(_)),
    }
}

fn catalog_sections() -> Result<Vec<Vec<u8>>, Failure> {
    let (files, cache, deadline) = rig();
    let path = Path::new("catalog");
    files.write(path, &encoded(&entries())?.bytes)?;
    let io = Io { files: &files, cache: &cache, deadline };
    let container = Container::open(io, path)?;
    CATALOG_TAGS.iter().map(|tag| container.whole(io, tag)).collect()
}

fn forged_catalog(random: &mut Seeded, sections: &[Vec<u8>]) -> Vec<u8> {
    let changed: Vec<Vec<u8>> = sections
        .iter()
        .map(|section| if random.below(3) == 0 { mutated(random, section) } else { section.clone() })
        .collect();
    let listed: Vec<Tagged<'_>> = CATALOG_TAGS.iter().zip(&changed).map(|(tag, bytes)| Tagged { tag, bytes }).collect();
    packed(&listed).bytes
}

fn manifest(number: u64, random: &mut Seeded) -> Manifest {
    let catalogs = (0..random.below(3))
        .map(|_| Layered { id: random.below(1_000).saturating_add(10), imprint: Imprint::default() })
        .collect();
    Manifest { number, source: random.words(2), next: random.draw(), catalogs, format: FORMAT, ..Manifest::default() }
}

fn stored(files: &Memory, folder: &Path, manifest: &Manifest) -> Tested {
    publish(files, folder, manifest)?.settle()?;
    Ok(())
}

#[test]
fn hostile_store_files_are_refused_as_damaged() -> Tested {
    let mut random = Seeded::new(0x5107_0001);
    let mut violations = Vec::new();
    let pristine = container_bytes();
    let held = contents();
    let catalog = encoded(&entries())?.bytes;
    let expected = observed(&catalog)?;
    for round in 0..ROUNDS {
        let cut = hostile(&mut random, &pristine);
        if !damaged(&sections_of(&cut), &held) {
            violations.push(format!("container, round {round}: {cut:?}"));
        }
        let broken = hostile(&mut random, &catalog);
        if !damaged(&observed(&broken), &expected) {
            violations.push(format!("catalog, round {round}: {} bytes", broken.len()));
        }
    }
    assert_eq!(violations, Vec::<String>::new());
    Ok(())
}

#[test]
fn catalogs_of_forged_sections_are_read_or_refused_as_damaged() -> Tested {
    let mut random = Seeded::new(0x5107_0004);
    let mut violations = Vec::new();
    let sections = catalog_sections()?;
    for round in 0..ROUNDS {
        let forged = forged_catalog(&mut random, &sections);
        if !matches!(observed(&forged), Ok(_) | Err(Failure::Damaged(_))) {
            violations.push(format!("forged catalog, round {round}: {} bytes", forged.len()));
        }
    }
    assert_eq!(violations, Vec::<String>::new());
    Ok(())
}

#[test]
fn hostile_manifests_are_refused_as_damaged_and_never_replace_a_whole_one() -> Tested {
    let mut random = Seeded::new(0x5107_0002);
    let mut violations = Vec::new();
    let folder = Path::new(FOLDER);
    for round in 0..ROUNDS {
        let (files, cache, deadline) = rig();
        let io = Io { files: &files, cache: &cache, deadline };
        let older = manifest(2, &mut random);
        stored(&files, folder, &older)?;
        let current = manifest(3, &mut random).encode();
        let bytes = hostile(&mut random, &current);
        files.write(&folder.join("MANIFEST-3"), &bytes)?;
        if newest(io, folder) != Ok(older) {
            violations.push(format!("manifest, round {round}: {bytes:?}"));
        }
    }
    assert_eq!(violations, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_manifest_that_names_catalog_files_which_are_missing_is_refused() -> Tested {
    let mut random = Seeded::new(0x5107_0003);
    let mut violations = Vec::new();
    let folder = Path::new(FOLDER);
    for round in 0..ROUNDS {
        let (files, cache, deadline) = rig();
        let io = Io { files: &files, cache: &cache, deadline };
        let named = manifest(1, &mut random);
        stored(&files, folder, &named)?;
        let opened =
            Catalog::open(io, folder, &named.catalogs, &Catalog::default()).map(|opened| opened.layers().len());
        let first = named.catalogs.first().map(|layer| Failure::Missing(folder.join(catalog_name(layer.id))));
        if opened.err() != first {
            violations.push(format!("manifest naming {:?}, round {round}", named.catalogs));
        }
    }
    assert_eq!(violations, Vec::<String>::new());
    Ok(())
}
