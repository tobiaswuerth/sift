use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_convert::Converter;
use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_sync::folder::Folder;
use sift_sync::report::{LongFile, Skipped};
use sift_sync::source::{Extract, Listed, Listing, Source};
use sift_sync::{Report, sync};
use sift_testkit::converter::{ConverterFake, FileCall, FilingConverter, Readout, nest, turn_after};
use sift_testkit::kit::Kit;

use crate::nested::{inner, outer};
use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

const MIB: u64 = 1 << 20;
const FIRST_READ: u64 = 64 * MIB + 1;
const TOO_LARGE: &str = "is larger than 64 MiB: split the file";
const CHANGED: &str = "changed while it was read: sync again";

struct Lying {
    name: &'static str,
    listed: u64,
    length: u64,
    tail: u8,
}

struct Large {
    files: Vec<Lying>,
    local: bool,
}

impl Source for Large {
    fn list(&self, _folder: &str) -> Result<Listing, Failure> {
        let files = self
            .files
            .iter()
            .map(|file| Listed { name: file.name.to_owned(), size: file.listed, changed: 1 })
            .collect();
        Ok(Listing { files, ..Listing::default() })
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        let Some(file) = self.files.iter().find(|file| file.name == path) else {
            return Err(Failure::Missing(PathBuf::from(path)));
        };
        if file.name.starts_with("torn") && from > 0 {
            return Err(Failure::Refused { path: PathBuf::from(path), reason: "tore while it was read".to_owned() });
        }
        let end = file.length.min(from.saturating_add(most));
        let count = usize::try_from(end.saturating_sub(from)).unwrap_or(0);
        let mut bytes = vec![b'a'; count];
        if end == file.length
            && let Some(last) = bytes.last_mut()
        {
            *last = file.tail;
        }
        let moved = file.name.starts_with("moved") && from > 0;
        Ok(Extract { bytes, stamp: Stamp { size: file.length, changed: if moved { 2 } else { 1 } } })
    }

    fn local(&self, path: &str) -> Option<PathBuf> {
        self.local.then(|| Path::new("lying").join(path))
    }
}

#[derive(Clone, Copy)]
enum Reach {
    Local,
    Remote,
}

const fn lying(name: &'static str, listed: u64, length: u64, tail: u8) -> Lying {
    Lying { name, listed, length, tail }
}

fn run(files: Vec<Lying>, reach: Reach) -> Result<(Report, Arc<FilingConverter>, Kit), Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    let inner = Arc::new(ConverterFake::new());
    inner.supporting("aa", "alpha", 1);
    let fake = Arc::new(FilingConverter::new(inner));
    let report = synced(&kit, &fake, files, reach)?;
    Ok((report, fake, kit))
}

fn synced(kit: &Kit, fake: &Arc<FilingConverter>, files: Vec<Lying>, reach: Reach) -> Result<Report, Failure> {
    let held = Arc::clone(fake);
    let converter: Arc<dyn Converter> = held;
    let mut plan = plan(3, Duration::from_secs(60));
    plan.converter = Some(converter);
    sync(&kit.pool, &kit.collection, Arc::new(Large { files, local: matches!(reach, Reach::Local) }), plan)
}

#[test]
fn an_archive_over_64_mib_is_read_by_its_path_in_every_turn() -> Tested {
    let kit = Kit::new()?;
    let inner = Arc::new(ConverterFake::new());
    inner.supporting("aa", "alpha", 1);
    let held = ["", "a.md", "b.md", "c.md"].map(|name| Readout { name: name.to_owned(), ..Readout::of(Vec::new()) });
    nest(&inner, "big.aa", held.to_vec());
    turn_after(&inner, 1);
    let fake = Arc::new(FilingConverter::new(inner));
    let report = synced(&kit, &fake, vec![lying("big.aa", 70 * MIB, 70 * MIB, b'z')], Reach::Local)?;
    assert_eq!((report.added, report.failures), (4, 0));
    assert_eq!(report.long_files, [LongFile { path: "big.aa".to_owned(), turns: 3 }]);
    assert_eq!(fake.located(), [located("big.aa", 70 * MIB), located("big.aa", 70 * MIB), located("big.aa", 70 * MIB)]);
    Ok(())
}

fn located(name: &str, size: u64) -> FileCall {
    FileCall { name: name.to_owned(), path: Path::new("lying").join(name), size }
}

#[test]
fn a_converted_file_over_64_mib_is_converted_by_its_path_with_the_listed_size() -> Tested {
    let (report, fake, kit) = run(vec![lying("big.aa", 70 * MIB, 70 * MIB, b'z')], Reach::Local)?;
    assert_eq!((report.added, report.failures), (1, 0));
    assert_eq!(fake.located(), [located("big.aa", 70 * MIB)]);
    assert_eq!(kit.collection.snapshot().manifest().documents, 1);
    Ok(())
}

#[test]
fn two_large_files_with_the_same_bytes_are_each_read_by_their_own_converter() -> Tested {
    let kit = Kit::new()?;
    let inner = Arc::new(ConverterFake::new());
    inner.supporting("aa", "alpha", 1);
    inner.supporting("bb", "beta", 1);
    let fake = Arc::new(FilingConverter::new(inner));
    let same = vec![lying("one.aa", 70 * MIB, 70 * MIB, b'z'), lying("one.bb", 70 * MIB, 70 * MIB, b'z')];
    assert_eq!(synced(&kit, &fake, same, Reach::Local)?.added, 2);
    assert_eq!(fake.located().len(), 2);
    Ok(())
}

#[test]
fn two_large_files_with_the_same_bytes_are_converted_once() -> Tested {
    let same = vec![lying("one.aa", 70 * MIB, 70 * MIB, b'z'), lying("two.aa", 70 * MIB, 70 * MIB, b'z')];
    let (report, fake, _kit) = run(same, Reach::Local)?;
    assert_eq!((report.added, report.failures), (2, 0));
    assert_eq!(fake.located().len(), 1);
    Ok(())
}

#[test]
fn two_large_files_that_differ_in_their_last_byte_are_converted_twice() -> Tested {
    let apart = vec![lying("one.aa", 70 * MIB, 70 * MIB, b'y'), lying("two.aa", 70 * MIB, 70 * MIB, b'z')];
    let (report, fake, _kit) = run(apart, Reach::Local)?;
    assert_eq!((report.added, report.failures), (2, 0));
    assert_eq!(fake.located().len(), 2);
    Ok(())
}

#[test]
fn a_large_file_from_a_source_without_local_paths_is_refused() -> Tested {
    let (report, fake, kit) = run(vec![lying("big.aa", 70 * MIB, 70 * MIB, b'z')], Reach::Remote)?;
    assert_eq!(report.failed, [Skipped { path: "big.aa".to_owned(), reason: TOO_LARGE.to_owned() }]);
    assert_eq!((report.added, report.failures), (0, 1));
    assert_eq!(fake.located(), []);
    assert_eq!(kit.collection.snapshot().manifest().documents, 0);
    Ok(())
}

#[test]
fn a_text_file_over_64_mib_is_refused_even_when_the_source_has_local_paths() -> Tested {
    for name in ["big.txt", "big.md"] {
        let (report, fake, _kit) = run(vec![lying(name, 70 * MIB, 70 * MIB, b'z')], Reach::Local)?;
        assert_eq!(report.failed, [Skipped { path: name.to_owned(), reason: TOO_LARGE.to_owned() }], "{name}");
        assert_eq!((report.added, report.failures), (0, 1), "{name}");
        assert_eq!(fake.located(), [], "{name}");
    }
    Ok(())
}

#[test]
fn a_file_refused_for_its_size_is_not_read_again_while_its_listing_stays() -> Tested {
    for name in ["big.aa", "big.txt"] {
        let (report, fake, kit) = run(vec![lying(name, 70 * MIB, 70 * MIB, b'z')], Reach::Remote)?;
        let again = synced(&kit, &fake, vec![lying(name, 70 * MIB, 9, b'z')], Reach::Remote)?;
        assert_eq!((again.failed, again.added), (report.failed, 0), "{name}");
    }
    Ok(())
}

#[test]
fn a_file_that_yields_other_bytes_than_its_listing_said_is_refused_as_changed() -> Tested {
    for length in [90 * MIB, 70 * MIB + 1, 70 * MIB - 1] {
        let (report, fake, _kit) = run(vec![lying("grown.aa", 70 * MIB, length, b'z')], Reach::Local)?;
        assert_eq!(report.failed, [Skipped { path: "grown.aa".to_owned(), reason: CHANGED.to_owned() }], "{length}");
        assert_eq!((report.added, report.failures), (0, 1), "{length}");
        assert_eq!(fake.located(), [], "{length}");
    }
    Ok(())
}

#[test]
fn a_large_file_rewritten_with_as_many_bytes_while_it_is_read_is_refused_and_read_again() -> Tested {
    let (report, fake, kit) = run(vec![lying("moved.aa", 70 * MIB, 70 * MIB, b'z')], Reach::Local)?;
    let refused = [Skipped { path: "moved.aa".to_owned(), reason: CHANGED.to_owned() }];
    assert_eq!((report.failed.as_slice(), fake.located().len()), (refused.as_slice(), 0));
    let again = synced(&kit, &fake, vec![lying("moved.aa", 9, 9, b'z')], Reach::Local)?;
    assert_eq!((again.added, again.failures), (1, 0));
    Ok(())
}

#[test]
fn a_file_of_an_exact_multiple_of_the_hash_step_is_hashed_to_its_last_byte() -> Tested {
    let size = FIRST_READ + 16 * MIB;
    let (report, fake, _kit) = run(vec![lying("exact.aa", size, size, b'z')], Reach::Local)?;
    assert_eq!((report.added, report.failures), (1, 0));
    assert_eq!(fake.located(), [located("exact.aa", size)]);
    Ok(())
}

#[test]
fn a_file_of_an_exact_multiple_of_the_hash_step_differing_in_its_last_byte_is_converted_twice() -> Tested {
    let size = FIRST_READ + 16 * MIB;
    let apart = vec![lying("one.aa", size, size, b'y'), lying("two.aa", size, size, b'z')];
    let (report, fake, _kit) = run(apart, Reach::Local)?;
    assert_eq!((report.added, report.failures), (2, 0));
    assert_eq!(fake.located().len(), 2);
    Ok(())
}

#[test]
fn a_folder_says_where_a_file_lies_and_a_source_by_default_does_not() -> Tested {
    let root = tempfile::tempdir()?;
    let folder = Folder::new(root.path().to_owned());
    assert_eq!(folder.local("sub/deck.pptx"), Some(root.path().join("sub/deck.pptx")));
    assert_eq!(Plain.local("deck.pptx"), None);
    Ok(())
}

struct Plain;

impl Source for Plain {
    fn list(&self, _folder: &str) -> Result<Listing, Failure> {
        Ok(Listing::default())
    }

    fn read(&self, _path: &str, _from: u64, _most: u64) -> Result<Extract, Failure> {
        Err(Failure::Missing(PathBuf::from("plain")))
    }
}

#[test]
fn the_documents_of_an_archive_that_grew_past_64_mib_stay_when_its_reading_fails_midway() -> Tested {
    let kit = Kit::new()?;
    let inner_fake = Arc::new(ConverterFake::new());
    inner_fake.supporting("aa", "alpha", 1);
    nest(&inner_fake, "torn.aa", vec![outer("granite outer"), inner("note.md", "basalt note")]);
    let fake = Arc::new(FilingConverter::new(inner_fake));
    assert_eq!(synced(&kit, &fake, vec![lying("torn.aa", 9, 9, b'z')], Reach::Local)?.added, 2);
    let report = synced(&kit, &fake, vec![lying("torn.aa", 70 * MIB, 70 * MIB, b'z')], Reach::Local)?;
    assert_eq!((report.removed, report.failures), (0, 1));
    assert_eq!(kit.found("granite")?, ["kit/torn.aa:1-1"]);
    assert_eq!(kit.found("basalt")?, ["kit/torn.aa#note.md:1-1"]);
    Ok(())
}

#[test]
fn a_large_file_whose_reading_fails_midway_is_reported_with_the_cause_and_not_converted() -> Tested {
    let (report, fake, _kit) = run(vec![lying("torn.aa", 70 * MIB, 70 * MIB, b'z')], Reach::Local)?;
    assert_eq!((report.added, report.failures), (0, 1));
    assert_eq!(report.failed.len(), 1);
    assert!(report.failed.first().is_some_and(|failed| failed.reason.contains("tore while it was read")));
    assert_eq!(fake.located(), []);
    Ok(())
}
