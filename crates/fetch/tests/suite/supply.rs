use std::io::{self, Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use aws_lc_rs::digest::{SHA256, digest};
use flate2::Compression;
use flate2::write::DeflateEncoder;
use sift_core::held::locked;
use sift_core::num::{far, wide};
use sift_core::time::Clock;
use sift_fetch::fetch::{Fetching, Places, STAGING};
use sift_fetch::libraries::RouteLibraries;
use sift_fetch::progress::Silent;
use sift_fetch::transport::{Arrival, Download, Served, Transport, Unreached};
use sift_fetch::unfetched::Unfetched;
use sift_model::libraries::{Library, ModelRoute, Needed, Packing, folder};
use sift_store::disk::Disk;
use sift_store::files::Files;
use sift_testkit::clock::Still;

use crate::support::{CHECKING, PATIENCE, Tried, fetched};

pub(crate) const ADDRESS: &str = "https://example.org/wheels/libraries.whl";
const JUNK: &[u8] = b"PK\x03\x04 what the archive holds beside its files ";
pub(crate) const ENGINE: &str = "engine.bin";
pub(crate) const LICENCE: &str = "licences/engine.txt";

pub(crate) fn listed_under(folder: &Path) -> Tried<Vec<String>> {
    let mut found = Vec::new();
    let mut waiting = vec![folder.to_owned()];
    while let Some(next) = waiting.pop() {
        for entry in std::fs::read_dir(&next)? {
            let path = entry?.path();
            if path.is_dir() {
                waiting.push(path);
            } else {
                found.push(path.strip_prefix(folder)?.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found.sort_unstable();
    Ok(found)
}

pub(crate) fn hexed(bytes: &[u8]) -> &'static str {
    use std::fmt::Write as _;
    let made = digest(&SHA256, bytes);
    let mut shown = String::new();
    made.as_ref().iter().for_each(|byte| write!(shown, "{byte:02x}").unwrap_or_default());
    Box::leak(shown.into_boxed_str())
}

pub(crate) fn deflated(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes)?;
    encoder.finish()
}

pub(crate) fn engine() -> Vec<u8> {
    (0..700_000_u32).flat_map(|number| (number % 1_000).to_le_bytes()).collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Manner {
    Honest,
    WholeArchive,
    CutAfter(usize),
    OtherFromTheStart(usize),
}

pub(crate) struct Wheelhouse {
    pub(crate) archive: Vec<u8>,
    manner: Mutex<Manner>,
    asked: Mutex<Vec<String>>,
}

impl Wheelhouse {
    pub(crate) fn asked(&self) -> Vec<String> {
        std::mem::take(&mut locked(&self.asked))
    }

    pub(crate) fn turn(&self, manner: Manner) {
        *locked(&self.manner) = manner;
    }
}

impl Transport for Wheelhouse {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        let first = asked.slice.map_or(0, |slice| slice.first);
        let from = first.saturating_add(asked.from);
        let until = first.saturating_add(asked.length);
        locked(&self.asked).push(format!("{}@{from}..{until}", asked.address));
        let part = self.archive.get(far(from)..far(until)).unwrap_or_default().to_vec();
        let part_from = Served::Part { from: asked.from };
        let arrived = |answered, bytes: Vec<u8>| Arrival { answered, body: Box::new(Cursor::new(bytes)) };
        let manner = *locked(&self.manner);
        Ok(match manner {
            Manner::Honest => arrived(part_from, part),
            Manner::WholeArchive => arrived(Served::Whole, self.archive.clone()),
            Manner::OtherFromTheStart(_count) if asked.from > 0 => arrived(Served::Refused(416), Vec::new()),
            Manner::OtherFromTheStart(count) => arrived(part_from, vec![0; count]),
            Manner::CutAfter(count) => arrived(part_from, part.into_iter().take(count).collect()),
        })
    }
}

pub(crate) struct Supplied {
    pub(crate) home: tempfile::TempDir,
    pub(crate) house: Arc<Wheelhouse>,
    pub(crate) needed: Vec<Needed>,
    pub(crate) files: Disk,
    pub(crate) clock: Arc<Still>,
}

pub(crate) fn supplied_as(change: impl Fn(&mut Library)) -> Tried<Supplied> {
    supplied_with(&engine(), change)
}

pub(crate) fn supplied_with(engine: &[u8], change: impl Fn(&mut Library)) -> Tried<Supplied> {
    let licence = b"You may use the engine.".to_vec();
    let packed = deflated(engine)?;
    let mut archive = JUNK.to_vec();
    let first = wide(archive.len());
    archive.extend_from_slice(&packed);
    archive.extend_from_slice(JUNK);
    let after = wide(archive.len());
    archive.extend_from_slice(&licence);
    archive.extend_from_slice(JUNK);
    let mut deflated = Library {
        name: ENGINE,
        first,
        packed: wide(packed.len()),
        packing: Packing::Deflated,
        length: wide(engine.len()),
        digest: hexed(engine),
        generation: None,
    };
    change(&mut deflated);
    let stored = Library {
        name: LICENCE,
        first: after,
        packed: wide(licence.len()),
        packing: Packing::Stored,
        length: wide(licence.len()),
        digest: hexed(&licence),
        generation: None,
    };
    let whole = wide(archive.len());
    let needed = [stored, deflated].map(|library| Needed { address: ADDRESS, whole, library }).to_vec();
    let clock = Arc::new(Still::default());
    let ticking: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
    let house = Arc::new(Wheelhouse { archive, manner: Mutex::new(Manner::Honest), asked: Mutex::default() });
    Ok(Supplied { home: tempfile::tempdir()?, house, needed, files: Disk::from(ticking), clock })
}

pub(crate) fn supplied() -> Tried<Supplied> {
    supplied_as(|_library| {})
}

impl Supplied {
    pub(crate) fn runtimes(&self) -> PathBuf {
        self.home.path().join("runtimes")
    }

    pub(crate) fn fetch_through(&self, files: &dyn Files) -> Result<PathBuf, Unfetched> {
        let runtimes = self.runtimes();
        let staging = runtimes.join(STAGING);
        let fetching = Fetching {
            files,
            transport: self.house.as_ref(),
            clock: self.clock.as_ref(),
            places: Places { shelf: &runtimes, staging: &staging },
            patience: PATIENCE,
            checking: CHECKING,
        };
        fetched(&fetching, &RouteLibraries::new(ModelRoute::Rtx, &self.needed), &mut Silent)
    }

    pub(crate) fn fetch(&self) -> Result<PathBuf, Unfetched> {
        self.fetch_through(&self.files)
    }

    pub(crate) fn span(&self, name: &str, held: u64) -> Tried<String> {
        let library = self.needed.iter().find(|needed| needed.library.name == name).ok_or("no such library")?.library;
        let [from, until] = [library.first.saturating_add(held), library.first.saturating_add(library.packed)];
        Ok(format!("{ADDRESS}@{from}..{until}"))
    }

    pub(crate) fn placed(&self) -> Tried<Vec<String>> {
        let names = listed_under(&self.runtimes())?;
        Ok(names.into_iter().filter(|name| !name.starts_with(STAGING)).collect())
    }

    pub(crate) fn stage(&self) -> PathBuf {
        self.runtimes().join(STAGING).join(folder(ModelRoute::Rtx, &self.needed))
    }

    pub(crate) fn staged(&self) -> Tried<Vec<String>> {
        let stage = self.stage();
        if stage.is_dir() { listed_under(&stage) } else { Ok(Vec::new()) }
    }
}
