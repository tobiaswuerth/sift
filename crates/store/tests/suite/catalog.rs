use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::catalog::{Catalog, Entry, Stamp, State};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::manifest::{Layered, catalog_name};
use sift_store::publish::place;
use sift_testkit::catalogs::{encoded, trial};
use sift_testkit::clock::Still;
use sift_testkit::imprints::layers;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const FOLDER: &str = "store";
const PATHS: u64 = 400;
const CONTENTS: u64 = 40;

pub(crate) struct Rig {
    files: Memory,
    cache: Cache,
    deadline: Deadline,
}

impl Rig {
    pub(crate) fn new() -> Self {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
        Self { files: Memory::from(clock), cache: Cache::new(1 << 24), deadline }
    }

    pub(crate) fn io(&self) -> Io<'_> {
        Io { files: &self.files, cache: &self.cache, deadline: self.deadline }
    }

    pub(crate) fn put(&self, id: u64, entries: &[Entry]) -> Result<(), Failure> {
        place(&self.files, Path::new(FOLDER), &catalog_name(id), &encoded(entries)?.bytes)
    }

    pub(crate) fn open(&self, ids: &[u64]) -> Result<Catalog, Failure> {
        let named = layers(self.io(), Path::new(FOLDER), ids)?;
        Catalog::open(self.io(), Path::new(FOLDER), &named, &Catalog::default())
    }

    pub(crate) fn scanned(&self, catalog: &Catalog, from: &str, most: usize) -> Result<Vec<Entry>, Failure> {
        let mut rows = Vec::new();
        catalog.scan(self.io(), from, &mut |entry| {
            rows.push(entry);
            rows.len() < most
        })?;
        Ok(rows)
    }

    fn folded(&self, catalog: &Catalog, from: usize) -> Result<Vec<Entry>, Failure> {
        let mut rows = Vec::new();
        catalog.fold(self.io(), from, &mut |entry| {
            rows.push(entry);
            Ok(())
        })?;
        Ok(rows)
    }
}

fn content(number: u64) -> ContentHash {
    ContentHash::of(&number.to_le_bytes())
}

fn held(path: &str, number: u64) -> Entry {
    Entry { path: path.to_owned(), state: State::Entered { size: 3, changed: 9, content: Some(content(number)) } }
}

fn gone(path: &str) -> Entry {
    Entry { path: path.to_owned(), state: State::Gone }
}

fn paths(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.path.as_str()).collect()
}

fn entries() -> Vec<Entry> {
    let failed = State::Failed { size: 5, changed: 7, reason: "too large".to_owned(), trial: None };
    vec![
        held("a.md", 1),
        Entry { path: "b.jsonl".to_owned(), state: State::Entered { size: 4, changed: 8, content: None } },
        Entry { path: "c.md".to_owned(), state: failed },
        gone("d.md"),
    ]
}

#[test]
fn rows_survive_their_encoding_and_a_gone_row_is_not_a_document() -> Tested {
    let rig = Rig::new();
    rig.put(1, &entries())?;
    let catalog = rig.open(&[1])?;
    assert_eq!(catalog.layers().iter().map(|layer| (layer.id(), layer.rows())).collect::<Vec<_>>(), [(1, 4)]);
    for entry in entries().into_iter().filter(|entry| entry.state != State::Gone) {
        assert_eq!(catalog.get(rig.io(), &entry.path)?, Some(entry));
    }
    assert_eq!(catalog.get(rig.io(), "d.md")?, None);
    assert_eq!(catalog.get(rig.io(), "0.md")?, None);
    assert_eq!(catalog.get(rig.io(), "zzz")?, None);
    assert_eq!(paths(&rig.scanned(&catalog, "", 99)?), ["a.md", "b.jsonl", "c.md"]);
    assert_eq!(catalog.holders(rig.io(), &content(1), usize::MAX)?, ["a.md"]);
    assert_eq!(catalog.holders(rig.io(), &content(2), usize::MAX)?, Vec::<String>::new());
    let stamps: Vec<_> = entries().iter().map(|entry| entry.state.stamp()).collect();
    assert_eq!(
        stamps,
        [
            Some(Stamp { size: 3, changed: 9 }),
            Some(Stamp { size: 4, changed: 8 }),
            Some(Stamp { size: 5, changed: 7 }),
            None
        ]
    );
    let contents: Vec<_> = entries().iter().map(|entry| entry.state.content().copied()).collect();
    assert_eq!(contents, [Some(content(1)), None, None, None]);
    Ok(())
}

#[test]
fn an_empty_layer_holds_nothing() -> Tested {
    let rig = Rig::new();
    rig.put(1, &[])?;
    let catalog = rig.open(&[1])?;
    assert_eq!(catalog.get(rig.io(), "a")?, None);
    assert_eq!(catalog.holders(rig.io(), &content(1), usize::MAX)?, Vec::<String>::new());
    assert_eq!(rig.scanned(&catalog, "", 9)?, Vec::<Entry>::new());
    assert_eq!(Catalog::default().due(), None);
    assert_eq!(rig.open(&[])?.layers().len(), 0);
    Ok(())
}

#[test]
fn the_newest_row_of_a_path_wins_and_hides_older_rows() -> Tested {
    let rig = Rig::new();
    let older = vec![
        Entry { path: "d.md".to_owned(), state: State::Entered { size: 1, changed: 1, content: None } },
        held("e.md", 5),
    ];
    let newer = vec![gone("0.md"), gone("a.md"), held("e.md", 6)];
    rig.put(1, &older)?;
    rig.put(2, &entries())?;
    rig.put(3, &newer)?;
    let catalog = rig.open(&[1, 2, 3])?;
    assert_eq!(paths(&rig.scanned(&catalog, "", 99)?), ["b.jsonl", "c.md", "e.md"]);
    assert_eq!(catalog.get(rig.io(), "a.md")?, None);
    assert_eq!(catalog.get(rig.io(), "d.md")?, None);
    assert_eq!(catalog.get(rig.io(), "e.md")?, Some(held("e.md", 6)));
    assert_eq!(catalog.holders(rig.io(), &content(5), usize::MAX)?, Vec::<String>::new());
    assert_eq!(catalog.holders(rig.io(), &content(6), usize::MAX)?, ["e.md"]);
    let named = layers(rig.io(), Path::new(FOLDER), &[1, 2, 3])?;
    let again = Catalog::open(rig.io(), Path::new(FOLDER), &named, &catalog)?;
    assert!(catalog.layers().iter().zip(again.layers()).all(|(one, two)| Arc::ptr_eq(one, two)));
    Ok(())
}

#[test]
fn a_scan_starts_at_the_given_path_and_stops_when_asked() -> Tested {
    let rig = Rig::new();
    rig.put(1, &entries())?;
    let catalog = rig.open(&[1])?;
    assert_eq!(paths(&rig.scanned(&catalog, "b", 99)?), ["b.jsonl", "c.md"]);
    assert_eq!(paths(&rig.scanned(&catalog, "b.jsonl", 99)?), ["b.jsonl", "c.md"]);
    assert_eq!(paths(&rig.scanned(&catalog, "c.mdx", 99)?), Vec::<&str>::new());
    assert_eq!(paths(&rig.scanned(&catalog, "", 2)?), ["a.md", "b.jsonl"]);
    Ok(())
}

fn rows_of(count: u64, prefix: &str) -> Vec<Entry> {
    (0..count).map(|number| held(&format!("{prefix}{number:04}"), number)).collect()
}

fn due(rig: &Rig, sizes: &[u64]) -> Result<Option<usize>, Box<dyn std::error::Error>> {
    let mut ids = Vec::new();
    for (number, size) in sizes.iter().enumerate() {
        let id = u64::try_from(number)?.saturating_add(1);
        rig.put(id, &rows_of(*size, &format!("l{id}/")))?;
        ids.push(id);
    }
    Ok(rig.open(&ids)?.due())
}

#[test]
fn four_layers_of_one_size_are_due_for_folding_and_unlike_ones_are_not() -> Tested {
    assert_eq!(due(&Rig::new(), &[2, 2, 2, 2])?, Some(0));
    assert_eq!(due(&Rig::new(), &[900, 40, 5, 5, 4, 5])?, Some(2));
    assert_eq!(due(&Rig::new(), &[2, 2, 2])?, None);
    assert_eq!(due(&Rig::new(), &[1, 8, 64, 512])?, None);
    assert_eq!(due(&Rig::new(), &[2, 2, 2, 700])?, None);
    assert_eq!(due(&Rig::new(), &[700, 2, 2, 2])?, None);
    assert_eq!(due(&Rig::new(), &[0, 1, 1, 0])?, Some(0));
    Ok(())
}

#[test]
fn layers_whose_sizes_differ_but_share_a_tier_are_due_for_folding() -> Tested {
    assert_eq!(due(&Rig::new(), &[2, 4, 2, 4])?, Some(0));
    Ok(())
}

#[test]
fn an_opened_catalog_lists_its_layers_by_their_ids() -> Tested {
    let rig = Rig::new();
    rig.put(7, &rows_of(2, "a/"))?;
    rig.put(9, &rows_of(3, "b/"))?;
    let catalog = rig.open(&[7, 9])?;
    let layers: Vec<(u64, u64)> = catalog.layers().iter().map(|layer| (layer.id(), layer.rows())).collect();
    assert_eq!(layers, [(7, 2), (9, 3)]);
    Ok(())
}

#[test]
fn more_than_thirty_two_layers_are_due_for_folding_whatever_their_sizes() -> Tested {
    let unlike = [1, 8, 64, 512];
    let with = |count: usize| -> Vec<u64> { std::iter::repeat_n(1000, count).chain(unlike).collect() };
    assert_eq!(due(&Rig::new(), &with(28))?, None);
    assert_eq!(due(&Rig::new(), &with(29))?, Some(29));
    Ok(())
}

fn path_of(number: u64) -> String {
    format!("dir{}/file{number:04}.md", number % 7)
}

fn random_state(seeded: &mut Seeded) -> State {
    match seeded.below(10) {
        0..=2 => State::Gone,
        3 => State::Failed { size: seeded.below(99), changed: 5, reason: "damaged".to_owned(), trial: trial(seeded) },
        4 => State::Entered { size: 1, changed: 2, content: None },
        _ => State::Entered { size: 1, changed: 2, content: Some(content(seeded.below(CONTENTS))) },
    }
}

fn random_layer(seeded: &mut Seeded, share: u64) -> Vec<Entry> {
    let mut rows = Vec::new();
    for number in 0..PATHS {
        if seeded.below(100) < share {
            rows.push(Entry { path: path_of(number), state: random_state(seeded) });
        }
    }
    rows.sort_by(|one, other| one.path.cmp(&other.path));
    rows
}

fn newest_rows(layers: &[Vec<Entry>], from: usize) -> Vec<Entry> {
    let mut merged = BTreeMap::new();
    for entry in layers.get(from..).unwrap_or_default().iter().flatten() {
        merged.insert(entry.path.clone(), entry.clone());
    }
    merged.into_values().collect()
}

fn live_rows(layers: &[Vec<Entry>]) -> Vec<Entry> {
    newest_rows(layers, 0).into_iter().filter(|entry| entry.state != State::Gone).collect()
}

fn start(seeded: &mut Seeded) -> String {
    match seeded.below(6) {
        0 => String::new(),
        1 => "zzz".to_owned(),
        _ => format!("dir{}/file{:04}", seeded.below(8), seeded.below(PATHS + 10)),
    }
}

fn assert_agree_on_paths(rig: &Rig, catalog: &Catalog, layers: &[Vec<Entry>]) -> Tested {
    let live = live_rows(layers);
    for number in 0..PATHS {
        let path = path_of(number);
        let expected = live.iter().find(|entry| entry.path == path).cloned();
        assert_eq!(catalog.get(rig.io(), &path)?, expected, "get {path}");
    }
    for number in 0..CONTENTS + 2 {
        let held: Vec<String> = live
            .iter()
            .filter(|entry| entry.state.content() == Some(&content(number)))
            .map(|entry| entry.path.clone())
            .collect();
        assert_eq!(catalog.holders(rig.io(), &content(number), usize::MAX)?, held, "holders {number}");
    }
    Ok(())
}

fn assert_agree_on_scans(rig: &Rig, catalog: &Catalog, layers: &[Vec<Entry>], seeded: &mut Seeded) -> Tested {
    let live = live_rows(layers);
    for _ in 0..12 {
        let from = start(seeded);
        let expected: Vec<Entry> = live.iter().filter(|entry| entry.path >= from).cloned().collect();
        assert_eq!(rig.scanned(catalog, &from, usize::MAX)?, expected, "scan from {from:?}");
        let most = usize::try_from(seeded.below(9))?.saturating_add(1);
        let first: Vec<Entry> = expected.into_iter().take(most).collect();
        assert_eq!(rig.scanned(catalog, &from, most)?, first, "{most} from {from:?}");
    }
    for from in 0..=layers.len() {
        assert_eq!(
            rig.folded(catalog, from)?,
            if from > 0 { newest_rows(layers, from) } else { live_rows(layers) },
            "folded {from}"
        );
    }
    Ok(())
}

#[test]
fn many_layers_agree_with_a_map_of_the_newest_rows() -> Tested {
    for seed in 0..4 {
        let (rig, mut seeded) = (Rig::new(), Seeded::new(seed));
        let mut layers = vec![random_layer(&mut seeded, 92)];
        for _ in 0..seeded.below(6) + 3 {
            let share = 5 + seeded.below(50);
            layers.push(random_layer(&mut seeded, share));
        }
        let mut ids = Vec::new();
        for (number, rows) in layers.iter().enumerate() {
            let id = u64::try_from(number)? + 1;
            rig.put(id, rows)?;
            ids.push(id);
        }
        let catalog = rig.open(&ids)?;
        assert_agree_on_paths(&rig, &catalog, &layers)?;
        assert_agree_on_scans(&rig, &catalog, &layers, &mut seeded)?;
    }
    Ok(())
}

#[test]
fn a_folded_layer_replaces_the_layers_it_folds() -> Tested {
    let (rig, mut seeded) = (Rig::new(), Seeded::new(11));
    let layers: Vec<Vec<Entry>> = (0..6).map(|_| random_layer(&mut seeded, 30)).collect();
    for (number, rows) in layers.iter().enumerate() {
        rig.put(u64::try_from(number)? + 1, rows)?;
    }
    let all = rig.open(&[1, 2, 3, 4, 5, 6])?;
    for from in [0_usize, 2, 4] {
        rig.put(9, &rig.folded(&all, from)?)?;
        let ids: Vec<u64> = (1..=u64::try_from(from)?).chain([9]).collect();
        let folded = rig.open(&ids)?;
        assert_eq!(rig.scanned(&folded, "", usize::MAX)?, live_rows(&layers), "from {from}");
        rig.files.remove(&Path::new(FOLDER).join(catalog_name(9)))?;
    }
    Ok(())
}

fn exercised(rig: &Rig) -> Result<(), Failure> {
    let catalog = rig.open(&[1])?;
    for entry in entries() {
        catalog.get(rig.io(), &entry.path)?;
    }
    catalog.holders(rig.io(), &content(1), usize::MAX)?;
    rig.scanned(&catalog, "", 99)?;
    Ok(())
}

#[test]
fn a_catalog_file_changed_at_any_byte_is_damaged_when_read() -> Tested {
    let rig = Rig::new();
    rig.put(1, &entries())?;
    let path = Path::new(FOLDER).join(catalog_name(1));
    let length = usize::try_from(rig.files.length(&path)?)?;
    exercised(&rig)?;
    for place in 0..length {
        let damaged = Rig { files: rig.files.faults.restarted(), cache: Cache::new(0), deadline: rig.deadline };
        damaged.files.faults.damage(&path, place);
        assert_eq!(exercised(&damaged), Err(Failure::Damaged(path.clone())), "byte {place}");
    }
    Ok(())
}

#[test]
fn a_layer_that_is_not_the_one_the_manifest_names_is_refused_as_damaged() -> Tested {
    let rig = Rig::new();
    rig.put(1, &[held("a.md", 1)])?;
    rig.put(2, &[held("b.md", 2)])?;
    let folder = Path::new(FOLDER);
    let named = layers(rig.io(), folder, &[1, 2])?;
    let opened = Catalog::open(rig.io(), folder, &named, &Catalog::default())?;
    let second = rig.io().whole(&folder.join(catalog_name(2)))?;
    rig.files.remove(&folder.join(catalog_name(1)))?;
    rig.files.write(&folder.join(catalog_name(1)), &second)?;
    let damaged = Err(Failure::Damaged(folder.join(catalog_name(1))));
    let count = |catalog: Catalog| catalog.layers().len();
    assert_eq!(Catalog::open(rig.io(), folder, &named, &Catalog::default()).map(count), damaged);
    let swapped: Vec<Layered> =
        named.iter().rev().zip(&named).map(|(theirs, own)| Layered { id: own.id, ..*theirs }).collect();
    assert_eq!(Catalog::open(rig.io(), folder, &swapped, &opened).map(count), damaged);
    Ok(())
}
