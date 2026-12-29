use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_core::wire::Writer;
use sift_store::cache::Cache;
use sift_store::catalog::{Catalog, Entry, State, Trial};
use sift_store::container::{BLOCK, Grain, Packed, Packer};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::layer::{HELD_AT_ONCE, LayerWriter};
use sift_store::layer_writing::LayerWriting;
use sift_store::manifest::{Conversion, Layered, catalog_name};
use sift_store::publish::{drafted, place, promote};
use sift_store::spool::Spool;
use sift_testkit::catalogs::{encoded, sifted, trial};
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, bytes_read, largest_write};
use sift_testkit::seeded::Seeded;

pub(crate) type Tested = Result<(), Box<dyn std::error::Error>>;

const FOLDER: &str = "store";
const PATHS: u64 = 900;
pub(crate) const CONTENTS: u64 = 60;
const FOLDERS: [&str; 5] = ["akten/straße", "notes/über uns", "写真/東京", "données/été", "plain"];

pub(crate) struct Desk {
    files: Memory,
    cache: Cache,
    deadline: Deadline,
}

impl Desk {
    pub(crate) fn new() -> Self {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
        Self { files: Memory::from(clock), cache: Cache::new(1 << 24), deadline }
    }

    pub(crate) fn io(&self) -> Io<'_> {
        Io { files: &self.files, cache: &self.cache, deadline: self.deadline }
    }

    fn writer(&self, id: u64, most: usize) -> Result<LayerWriter<'_>, Failure> {
        let (folder, name) = (Path::new(FOLDER), catalog_name(id));
        let spools = LayerWriter::SPOOLS.map(|tag| Spool::new(&self.files, drafted(folder, &format!("{name}.{tag}"))));
        LayerWriter::sorting(self.files.create(&drafted(folder, &name))?, spools, most, self.deadline)
    }

    pub(crate) fn write(&self, id: u64, entries: &[Entry], most: usize) -> Result<Layered, Failure> {
        let mut writer = self.writer(id, most)?;
        for entry in entries {
            writer.add(entry.clone())?;
        }
        let imprint = writer.finish()?;
        promote(&self.files, Path::new(FOLDER), &catalog_name(id))?;
        Ok(Layered { id, imprint })
    }

    pub(crate) fn put(&self, id: u64, entries: &[Entry]) -> Result<Layered, Failure> {
        let layer = encoded(entries)?;
        place(&self.files, Path::new(FOLDER), &catalog_name(id), &layer.bytes)?;
        Ok(Layered { id, imprint: layer.imprint })
    }

    pub(crate) fn fold(&self, catalog: &Catalog, from: usize, id: u64, most: usize) -> Result<Layered, Failure> {
        let mut writer = self.writer(id, most)?;
        catalog.fold(self.io(), from, &mut |entry| writer.add(entry))?;
        let imprint = writer.finish()?;
        promote(&self.files, Path::new(FOLDER), &catalog_name(id))?;
        Ok(Layered { id, imprint })
    }

    pub(crate) fn stored(&self, id: u64) -> Result<Vec<u8>, Failure> {
        self.io().whole(&layer_path(id))
    }

    pub(crate) fn open(&self, named: &[Layered]) -> Result<Catalog, Failure> {
        Catalog::open(self.io(), Path::new(FOLDER), named, &Catalog::default())
    }

    pub(crate) fn scanned(&self, catalog: &Catalog, from: &str) -> Result<Vec<Entry>, Failure> {
        let mut rows = Vec::new();
        catalog.scan(self.io(), from, &mut |entry| {
            rows.push(entry);
            true
        })?;
        Ok(rows)
    }
}

pub(crate) fn layer_path(id: u64) -> PathBuf {
    Path::new(FOLDER).join(catalog_name(id))
}

pub(crate) fn content(number: u64) -> ContentHash {
    ContentHash::of(&number.to_le_bytes())
}

pub(crate) fn path_of(number: u64) -> String {
    let folder = FOLDERS.get(usize::try_from(number % 5).unwrap_or(0)).copied().unwrap_or("plain");
    format!("{folder}/datei-{number:05}.md")
}

pub(crate) fn held(number: u64, held: u64) -> Entry {
    Entry { path: path_of(number), state: State::Entered { size: number, changed: 9, content: Some(content(held)) } }
}

pub(crate) fn sorted(mut entries: Vec<Entry>) -> Vec<Entry> {
    entries.sort_by(|one, other| one.path.cmp(&other.path));
    entries
}

fn random_state(seeded: &mut Seeded) -> State {
    match seeded.below(10) {
        0..=1 => State::Gone,
        2 => {
            let reason = "zu groß: teile die Datei".to_owned();
            State::Failed { size: seeded.below(99), changed: 5, reason, trial: trial(seeded) }
        }
        3 => State::Entered { size: seeded.draw(), changed: 2, content: None },
        4 => {
            let converter = Conversion { name: seeded.word().to_owned(), version: seeded.draw() };
            State::Unfolded { size: 2, changed: seeded.draw(), content: content(seeded.below(CONTENTS)), converter }
        }
        _ => State::Entered { size: 1, changed: seeded.draw(), content: Some(content(seeded.below(CONTENTS))) },
    }
}

pub(crate) fn random_layer(seeded: &mut Seeded, paths: u64, share: u64) -> Vec<Entry> {
    let chosen = (0..paths).filter(|_| seeded.below(100) < share).collect::<Vec<u64>>();
    sorted(chosen.into_iter().map(|number| Entry { path: path_of(number), state: random_state(seeded) }).collect())
}

fn tried(writer: &mut Writer, trial: Option<&Trial>) {
    let Some(Trial { converter, memory, millis }) = trial else { return writer.byte(0) };
    writer.byte(1);
    writer.text(&converter.name);
    writer.number(converter.version);
    for limit in [memory, millis] {
        writer.byte(u8::from(limit.is_some()));
        if let Some(limit) = limit {
            writer.number(*limit);
        }
    }
}

fn row(writer: &mut Writer, entry: &Entry) {
    writer.text(&entry.path);
    match &entry.state {
        State::Gone => writer.byte(0),
        State::Entered { size, changed, content } => {
            writer.byte(if content.is_some() { 1 } else { 2 });
            writer.number(*size);
            writer.number(*changed);
            writer.raw(content.as_ref().map_or(&[][..], |content| content.bytes().as_slice()));
        }
        State::Unfolded { size, changed, content, converter } => {
            writer.byte(4);
            writer.number(*size);
            writer.number(*changed);
            writer.raw(content.bytes());
            writer.text(&converter.name);
            writer.number(converter.version);
        }
        State::Failed { size, changed, reason, trial } => {
            writer.byte(3);
            writer.number(*size);
            writer.number(*changed);
            writer.text(reason);
            tried(writer, trial.as_ref());
        }
    }
}

pub(crate) fn reference(entries: &[Entry]) -> Result<Packed, Failure> {
    let (mut rows, mut blocks, mut pairs) = (Writer::default(), Writer::default(), Vec::new());
    blocks.number(wide(entries.len().div_ceil(128)));
    for (number, group) in entries.chunks(128).enumerate() {
        let start = rows.written();
        for entry in group {
            row(&mut rows, entry);
        }
        blocks.text(group.first().map_or("", |entry| entry.path.as_str()));
        blocks.number(start);
        blocks.number(rows.written().saturating_sub(start));
        blocks.number(wide(number.saturating_mul(128)));
    }
    for (ordinal, entry) in entries.iter().enumerate() {
        pairs.extend(entry.state.content().map(|content| (*content, wide(ordinal))));
    }
    pairs.sort_unstable();
    let (mut contents, mut heads) = (Writer::default(), Writer::default());
    heads.number(wide(pairs.len().div_ceil(256)));
    for group in pairs.chunks(256) {
        let start = contents.written();
        for (content, ordinal) in group {
            contents.raw(content.bytes());
            contents.number(*ordinal);
        }
        heads.raw(group.first().map_or(&[0; 32], |(content, _)| content.bytes()));
        heads.number(start);
        heads.number(contents.written().saturating_sub(start));
    }
    let mut counts = Writer::default();
    counts.number(wide(entries.len()));
    let (desk, path) = (Desk::new(), Path::new("reference"));
    let mut packer = Packer::begin(desk.files.create(path)?, "counts")?;
    packer.write(&counts.finish())?;
    let sections = [
        ("rows", rows.finish(), Grain::Fine),
        ("blocks", blocks.finish(), Grain::Coarse),
        ("contents", contents.finish(), Grain::Fine),
        ("content-blocks", heads.finish(), Grain::Coarse),
        ("paths", sifted(entries.iter().map(|entry| entry.path.as_str())), Grain::Coarse),
    ];
    for (tag, bytes, grain) in sections {
        packer.section_in(tag, grain)?;
        packer.write(&bytes)?;
    }
    let imprint = packer.finish()?;
    Ok(Packed { bytes: desk.io().whole(path)?, imprint })
}

fn assert_written_as_the_reference(entries: &[Entry], most: usize, case: &str) -> Tested {
    let desk = Desk::new();
    let expected = reference(entries)?;
    let layer = desk.write(1, entries, most)?;
    assert_eq!(layer.imprint, expected.imprint, "{case}: the imprint");
    assert!(desk.stored(1)? == expected.bytes, "{case}: the layer written entry by entry");
    assert_eq!(desk.files.faults.paths(), [layer_path(1)], "{case}: what is left");
    Ok(())
}

#[test]
fn a_layer_written_entry_by_entry_holds_the_bytes_of_the_layer_encoded_at_once() -> Tested {
    let mut seeded = Seeded::new(31);
    for round in 0..24 {
        let paths = [0, 1, 2, 130, 300, PATHS].iter().cycle().nth(round).copied().unwrap_or(PATHS);
        let share = 40 + seeded.below(61);
        let entries = random_layer(&mut seeded, paths, share);
        let most = usize::try_from(seeded.below(wide(entries.len()) + 3))?;
        assert_written_as_the_reference(&entries, most, &format!("round {round}, {most} held at once"))?;
        assert_written_as_the_reference(&entries, HELD_AT_ONCE, &format!("round {round}"))?;
    }
    Ok(())
}

#[test]
fn layers_of_no_entry_one_entry_one_block_and_one_more_are_written_and_read_back() -> Tested {
    for count in [0_u64, 1, 127, 128, 129, 255, 256, 257, 513] {
        let entries = sorted((0..count).map(|number| held(number, number % 200)).collect());
        for most in [0, 1, 128, 256, 257, HELD_AT_ONCE] {
            assert_written_as_the_reference(&entries, most, &format!("{count} entries, {most} held at once"))?;
        }
        let desk = Desk::new();
        let catalog = desk.open(&[desk.write(1, &entries, 100)?])?;
        let rows: Vec<u64> = catalog.layers().iter().map(|layer| layer.rows()).collect();
        assert_eq!(rows, [count]);
        assert_eq!(desk.scanned(&catalog, "")?, entries, "{count} entries");
        for entry in &entries {
            assert_eq!(catalog.get(desk.io(), &entry.path)?.as_ref(), Some(entry), "{count} entries");
        }
        let sharing = [7, 207, 407].iter().filter(|number| **number < count).map(|number| path_of(*number));
        assert_eq!(
            catalog.holders(desk.io(), &content(7), usize::MAX)?,
            sorted_paths(sharing.collect()),
            "{count} entries"
        );
    }
    Ok(())
}

#[test]
fn a_layer_writer_tells_how_many_entries_it_has_taken() -> Tested {
    let desk = Desk::new();
    let mut writer = desk.writer(1, HELD_AT_ONCE)?;
    let mut entered = vec![writer.entered()];
    for entry in sorted((0..3).map(|number| held(number, number)).collect()) {
        writer.add(entry)?;
        entered.push(writer.entered());
    }
    assert_eq!(entered, [0, 1, 2, 3]);
    Ok(())
}

fn sorted_paths(mut paths: Vec<String>) -> Vec<String> {
    paths.sort_unstable();
    paths
}

fn long_rows(count: u64) -> Vec<Entry> {
    let long = "a-folder-with-a-long-name/".repeat(3);
    (0..count).map(|number| Entry { path: format!("{long}{number:07}.md"), state: State::Gone }).collect()
}

#[test]
fn a_layer_is_written_in_pieces_of_one_block_however_many_rows_it_holds() -> Tested {
    for count in [3_000, 12_000] {
        let desk = Desk::new();
        desk.write(1, &long_rows(count), HELD_AT_ONCE)?;
        assert_eq!((BLOCK, largest_write(&desk.files.faults)), (64 << 10, 64 << 10), "{count} rows");
    }
    Ok(())
}

struct Sorted {
    reads: u64,
    read: u64,
    changes: u64,
}

fn sorted_in_runs(count: u64, most: usize) -> Result<Sorted, Failure> {
    let desk = Desk::new();
    let entries = sorted((0..count).map(|number| held(number, number % 3)).collect());
    desk.write(1, &entries, most)?;
    let faults = &desk.files.faults;
    let sorted = Sorted { reads: faults.reads(), read: bytes_read(faults), changes: faults.changes() };
    assert!(desk.stored(1)? == reference(&entries)?.bytes, "{count} entries, {most} held at once");
    Ok(sorted)
}

#[test]
fn content_rows_are_sorted_in_runs_of_what_is_held_at_once_and_merged_in_pieces_that_share_it() -> Tested {
    let whole = sorted_in_runs(8, HELD_AT_ONCE)?;
    assert_eq!((whole.reads, whole.read), (0, 0));
    for (count, most, runs, reads) in
        [(8, 4, 2, 4), (10, 3, 3, 9), (5, 0, 5, 5), (3, 4, 0, 0), (9, 8, 1, 1), (4, 1, 4, 4)]
    {
        let sorted = sorted_in_runs(count, most)?;
        let case = format!("{count} content rows, {most} held at once");
        let spilled = wide(most.max(1)) * runs * 40;
        assert_eq!((sorted.reads, sorted.read), (reads, spilled), "{case}");
        let filed = if runs == 0 { 0 } else { runs + 3 };
        assert_eq!(sorted.changes - sorted_in_runs(count, HELD_AT_ONCE)?.changes, filed, "{case}");
    }
    Ok(())
}

struct Outcome {
    written: Result<u64, Failure>,
    changes: u64,
    files: Vec<PathBuf>,
}

fn refused(change: Option<u64>) -> Outcome {
    let desk = Desk::new();
    let entries = sorted((0..300).map(|number| held(number, number % 7)).collect());
    desk.files.faults.refuse_at(change.unwrap_or(u64::MAX));
    let written = desk.write(1, &entries, 64).map(|layer| layer.id);
    Outcome { written, changes: desk.files.faults.changes(), files: desk.files.faults.paths() }
}

#[test]
fn a_write_refused_at_any_step_of_a_layer_is_passed_on_and_leaves_no_spool_behind() {
    let whole = refused(None);
    assert_eq!((whole.written, whole.files, whole.changes), (Ok(1), vec![layer_path(1)], 19));
    let draft = drafted(Path::new(FOLDER), &catalog_name(1));
    let holdings = drafted(Path::new(FOLDER), &format!("{}.holdings", catalog_name(1)));
    let mut kept = Vec::new();
    for change in 0..whole.changes {
        let broken = refused(Some(change));
        assert!(matches!(broken.written, Err(Failure::Refused { .. })), "change {change}: {:?}", broken.written);
        let named = if let Err(Failure::Refused { path, .. }) = broken.written { path } else { PathBuf::new() };
        let spools: Vec<PathBuf> =
            broken.files.into_iter().filter(|path| *path != draft && *path != layer_path(1)).collect();
        if spools != Vec::<PathBuf>::new() {
            kept.push((change, spools, named));
        }
    }
    assert_eq!(kept, [(11, vec![holdings.clone()], holdings)], "only a refused removal leaves the spool it names");
}
